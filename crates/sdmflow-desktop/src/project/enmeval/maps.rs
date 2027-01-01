//! One evaluation pass per scene. Spill f64 predictions only where map
//! rendering or a later overlap pass requires them.
use super::*;
use std::io::{BufReader, Read};
use tempfile::TempPath;

mod mass;
mod pairs;
mod variables;
use mass::Mass;
pub(super) use variables::Continuous;

const MAX_PREDICTIONS: u64 = 400_000_000;
const MAX_COMPARISONS: u64 = 1_000_000_000;
const MAX_TEMP_VALUES: u64 = 500_000_000;

struct Plan<'a> {
    models: &'a [(usize, Fit)],
    names: &'a [String],
    progress: &'a Progress,
    mess: similarity::Surfaces,
    na_rm: bool,
    labels: Vec<String>,
    hidden: usize,
    scores: bool,
    overlap: bool,
    output: &'a str,
}

impl<'a> Plan<'a> {
    fn mess_variables(&self) -> &[String] {
        self.mess.first().map_or(&[], |(_, m)| m.names.as_slice())
    }
    fn outputs(&self) -> &[String] {
        &self.labels[self.hidden..]
    }
    fn reserve(&self, budget: &mut Budget, rows: u64, cached: usize) -> Result<()> {
        let slots = rows.saturating_mul(cached as u64);
        budget.cache = budget.cache.saturating_add(slots);
        if budget.cache > MAX_TEMP_VALUES {
            return Err("SDMFLOW_ENM_CACHE_LIMIT: 环境图层临时文件超过 5 亿个双精度值，请缩小范围或减少候选数".into());
        }
        if self.overlap {
            let m = self.models.len() as u64;
            budget.pairs = budget
                .pairs
                .saturating_add(rows.saturating_mul(m * (m - 1) / 2));
            budget.check_pairs()?;
        }
        Ok(())
    }
}

#[derive(Default)]
struct Budget {
    valid: u64,
    cache: u64,
    pairs: u64,
}
impl Budget {
    fn check_pairs(&self) -> Result<()> {
        if self.pairs > MAX_COMPARISONS {
            return Err(
                "SDMFLOW_ENM_OVERLAP_LIMIT: 成对比较超过 10 亿个像元，请减少候选数或情景".into(),
            );
        }
        Ok(())
    }
}

struct Scene {
    name: String,
    paths: Vec<TempPath>,
    grid: Option<Grid>,
    rows: u64,
    valid: u64,
}

struct Writer {
    files: Vec<BufWriter<File>>,
    output: Option<csv::Writer<File>>,
    values: Vec<f64>,
    masses: Vec<Mass>,
}

impl Writer {
    fn open(plan: &Plan, stage: &Path, scene: &mut Scene, normalize: bool) -> Result<Self> {
        let dir = stage.join(&scene.name);
        if !plan.outputs().is_empty() {
            fs::create_dir(&dir)?;
        }
        let raster = scene.grid.is_some();
        let mut output = None;
        if !raster && !plan.outputs().is_empty() {
            let mut csv = csv::Writer::from_path(dir.join("predictions.csv"))?;
            csv.write_record(
                std::iter::once("source_row").chain(plan.outputs().iter().map(String::as_str)),
            )?;
            output = Some(csv);
        }
        let cached = if raster {
            plan.labels.len()
        } else if plan.overlap {
            plan.models.len()
        } else {
            0
        };
        let mut files = Vec::with_capacity(cached);
        for _ in 0..cached {
            let (file, path) = tempfile::NamedTempFile::new_in(stage)?.into_parts();
            files.push(BufWriter::new(file));
            scene.paths.push(path);
        }
        let masses = if normalize {
            vec![Mass::default(); plan.models.len()]
        } else {
            Vec::new()
        };
        Ok(Self {
            files,
            output,
            masses,
            values: vec![f64::NAN; plan.labels.len()],
        })
    }

    fn predict(&mut self, plan: &Plan, x: &[f64]) -> Result<()> {
        if plan.scores {
            for (j, (_, model)) in plan.models.iter().enumerate() {
                let y = model.predict(x)?;
                if !y.is_finite() || (plan.output != "link" && y < 0.) {
                    return Err(format!(
                        "SDMFLOW_ENM_PREDICTION: {} 给出无效预测值",
                        plan.labels[j]
                    )
                    .into());
                }
                self.values[j] = y;
            }
        }
        for (mass, (_, model)) in self.masses.iter_mut().zip(plan.models) {
            if let Some(log) = model.log_density(x)? {
                mass.add(log)?;
            }
        }
        let offset = self.values.len() - plan.mess.len();
        for ((_, m), value) in plan.mess.iter().zip(&mut self.values[offset..]) {
            *value = m.score(x)?;
        }
        Ok(())
    }

    fn emit(
        &mut self,
        plan: &Plan,
        scene: &mut Scene,
        budget: &mut Budget,
        point: Option<&[f64]>,
    ) -> Result<()> {
        if scene.rows.is_multiple_of(1024) {
            plan.progress.check()?;
        }
        if let Some(x) = point {
            budget.valid = budget
                .valid
                .saturating_add((plan.models.len() + plan.mess.len().saturating_sub(1)) as u64);
            if budget.valid > MAX_PREDICTIONS {
                return Err(
                    "SDMFLOW_ENM_PREDICTION_LIMIT: 有效像元或表格行与候选数的乘积合计超过 4 亿"
                        .into(),
                );
            }
            self.predict(plan, x)?;
            scene.valid += 1;
        } else {
            self.values.fill(f64::NAN);
        }
        for (file, value) in self.files.iter_mut().zip(&self.values) {
            file.write_all(&value.to_le_bytes())?;
        }
        if let Some(table) = &mut self.output {
            table.write_record(std::iter::once((scene.rows + 2).to_string()).chain(
                self.values[plan.hidden..].iter().map(|v| {
                    if v.is_finite() {
                        v.to_string()
                    } else {
                        String::new()
                    }
                }),
            ))?;
        }
        scene.rows += 1;
        Ok(())
    }

    fn finish(mut self, plan: &Plan, scene: &Scene) -> Result<Value> {
        for file in &mut self.files {
            file.flush()?;
        }
        if let Some(file) = self.output.as_mut() {
            file.flush()?;
        }
        if scene.valid == 0 {
            return Err(format!("SDMFLOW_ENM_EMPTY_SCENE: {} 没有有效预测记录", scene.name).into());
        }
        let mut values = serde_json::Map::new();
        for ((id, _), m) in plan.models.iter().zip(self.masses) {
            if m.cells == 0 {
                continue;
            } // BIOCLIM has no raw likelihood.
            if m.cells != scene.valid {
                return Err("SDMFLOW_ENM_PARTIAL_DENSITY: 部分有效像元缺少原始强度".into());
            }
            let log = m
                .log_total()
                .ok_or("SDMFLOW_ENM_DENSITY_ZERO: 整个有效区域的强度为零")?;
            values.insert(id.to_string(), json!({"log_sum_exp":log,"cells":m.cells}));
        }
        Ok(Value::Object(values))
    }
}

fn next_value(f: &mut BufReader<File>) -> std::io::Result<f64> {
    let mut bytes = [0; 8];
    f.read_exact(&mut bytes)?;
    Ok(f64::from_le_bytes(bytes))
}

fn write_map(src: &Path, dest: &Path, grid: &Grid, progress: &Progress) -> Result<()> {
    let mut reader = BufReader::new(File::open(src)?);
    projection::grid(dest, grid, progress, |_, pixels| {
        for (idx, pixel) in pixels.iter_mut().enumerate() {
            if idx % 8192 == 0 {
                progress.check()?;
            }
            let value = next_value(&mut reader)?;
            if value.is_nan() {
                continue;
            }
            let stored = value as f32;
            if !stored.is_finite() || stored == -9999. {
                return Err(
                    "SDMFLOW_ENM_TIFF_RANGE: 预测结果超出 Float32 范围或与 NoData 标记冲突".into(),
                );
            }
            *pixel = stored;
        }
        Ok(())
    })
}

fn grid_scene(
    plan: &Plan,
    p: &Project,
    stage: &Path,
    paths: &[PathBuf],
    name: &str,
    normalize: bool,
    budget: &mut Budget,
) -> Result<(Scene, Value)> {
    let ordered = projection::sorted(paths, plan.names, false)?;
    let mut data = Data::open(&ordered, p)?;
    if data.names != plan.names {
        return Err("SDMFLOW_ENM_GRID_COLUMNS".into());
    }
    let g = &data.grid;
    let mut mask = p.mask.as_deref().map(Layer::open).transpose()?;
    if let Some(layer) = mask.as_mut() {
        layer.align(g, &p.alignment, true)?;
    }
    let cells_total = g.width as u64 * g.height as u64;
    plan.reserve(budget, cells_total, plan.labels.len())?;
    let mut scene = Scene {
        name: name.into(),
        grid: Some(g.clone()),
        rows: 0,
        valid: 0,
        paths: Vec::new(),
    };
    let mut writer = Writer::open(plan, stage, &mut scene, normalize)?;
    cells(&mut data.layers, g, |id, x| {
        let included = if let Some(layer) = &mut mask {
            layer.row(id / g.width)?[(id % g.width) as usize] > 0.
        } else {
            true
        };
        let values = (included && x.iter().all(|v| v.is_finite())).then_some(x);
        writer.emit(plan, &mut scene, budget, values)
    })?;
    let normalizers = writer.finish(plan, &scene)?;
    let dir = stage.join(name);
    let meta = json!({"kind":"raster","outputs":plan.outputs(),"valid_pixels":scene.valid,
        "total_pixels":cells_total,"width":g.width,"height":g.height,"output_epsg":4326,
        "extent":[g.x,g.y-g.height as f64*g.dy,g.x+g.width as f64*g.dx,g.y],
        "input_layers":data.names,"mask_applied":mask.is_some(),"prediction_type":plan.output,"mess_variables":plan.mess_variables(),
        "physical_transforms":data.layers.iter().map(|l|json!({"scale":l.transform.scale,"offset":l.transform.offset})).collect::<Vec<_>>(),
        "normalizers":normalizers,"nodata":-9999});
    for (label, path) in plan.outputs().iter().zip(&scene.paths[plan.hidden..]) {
        write_map(path, &dir.join(format!("{label}.tif")), g, plan.progress)?;
    }
    if !plan.outputs().is_empty() {
        fs::write(dir.join("layers.json"), serde_json::to_vec_pretty(&meta)?)?;
    }
    Ok((scene, meta))
}

fn table_scene(
    plan: &Plan,
    file: &Path,
    stage: &Path,
    name: &str,
    budget: &mut Budget,
) -> Result<(Scene, Value)> {
    if file.metadata()?.len() > 128 * 1024 * 1024 {
        return Err("SDMFLOW_ENM_TABLE_SIZE: 情景预测表超过 128 MiB".into());
    }
    let mut input = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_path(file)?;
    let columns = table::columns(plan.names, input.headers()?)?;
    let mut scene = Scene {
        name: name.into(),
        grid: None,
        rows: 0,
        valid: 0,
        paths: Vec::new(),
    };
    let mut writer = Writer::open(plan, stage, &mut scene, false)?;
    for (i, line) in input.records().enumerate() {
        let row = line?;
        let x = table::complete(&row, &columns, plan.na_rm)
            .map_err(|e| format!("SDMFLOW_ENM_TABLE_VALUE: {name} 第 {} 行：{e}", i + 2))?;
        plan.reserve(budget, 1, scene.paths.len())?;
        writer.emit(plan, &mut scene, budget, x.as_deref())?;
    }
    writer.finish(plan, &scene)?;
    let meta = json!({"kind":"table","outputs":plan.outputs(),"rows":scene.rows,"prediction_type":plan.output,"mess_variables":plan.mess_variables(),
            "file":(!plan.outputs().is_empty()).then_some("predictions.csv"),
            "source":if name=="current"{"all_original_input_rows"}else{"all_scenario_rows"},
            "source_row":"one_based_record_including_header"});
    Ok((scene, meta))
}

pub(super) fn publish(
    p: &Project,
    names: &[String],
    stage: &Path,
    models: &[(usize, Fit)],
    mess: similarity::Surfaces,
    samples: Option<&[Record]>,
    progress: &Progress,
) -> Result<Value> {
    progress.check()?;
    let opt = p.enmeval.as_ref().ok_or("SDMFLOW_ENM_OPTIONS")?;
    let mut ids = HashSet::new();
    if names.is_empty()
        || models.is_empty()
        || models.len() > 64
        || models.iter().any(|(id, _)| *id == 0 || !ids.insert(*id))
    {
        return Err("SDMFLOW_ENM_MAP_MODELS: 需要环境变量和 1 到 64 个不重复的正数模型编号".into());
    }
    let raster = !p.layers.is_empty();
    if !raster && opt.aicc_domain == "raster" {
        return Err("SDMFLOW_ENM_AIC_RASTER: 当前环境必须是栅格".into());
    }
    let normalize = raster && matches!(opt.aicc_domain.as_str(), "auto" | "raster");
    let scores = opt.predictions || opt.overlap;
    let mut labels = if scores {
        models.iter().map(|(id, _)| format!("ENM{id:03}")).collect()
    } else {
        Vec::new()
    };
    let hidden = if opt.predictions { 0 } else { labels.len() };
    labels.extend(mess.iter().map(|(label, _)| label.clone()));
    let plan = Plan {
        models,
        names,
        progress,
        mess,
        na_rm: opt.na_rm,
        labels,
        hidden,
        scores,
        overlap: opt.overlap,
        output: if opt.algorithm == "bioclim" {
            "bioclim"
        } else {
            &opt.output
        },
    };
    let mut scenes = serde_json::Map::new();
    let mut retained = Vec::new();
    let mut budget = Budget::default();
    let mut scene_names = HashSet::new();
    if p.scenarios.len() > 64 {
        return Err("SDMFLOW_SCENARIO_LIMIT".into());
    }
    let has_primary = !p.observations.as_os_str().is_empty() || !p.layers.is_empty();
    let inputs = has_primary
        .then_some(("current", &p.layers))
        .into_iter()
        .chain(p.scenarios.iter().map(|(n, f)| (n.as_str(), f)));
    for (name, paths) in inputs {
        let current = has_primary && scenes.is_empty();
        if !current {
            validate_scenario_name(name)?;
        }
        if !scene_names.insert(name.to_uppercase()) {
            return Err("SDMFLOW_SCENARIO_NAME".into());
        }
        if plan.labels.is_empty() && !(current && normalize) {
            break;
        }
        progress.step(format!("ENMeval 投影与环境诊断 · {name}"))?;
        let (mut scene, mut meta) = if current && !raster {
            table_scene(&plan, &p.observations, stage, name, &mut budget)?
        } else if table::csv(paths) {
            table_scene(&plan, &paths[0], stage, name, &mut budget)?
        } else {
            grid_scene(
                &plan,
                p,
                stage,
                paths,
                name,
                current && normalize,
                &mut budget,
            )?
        };
        if current && !raster && opt.overlap {
            if let Some(rows) = samples {
                pairs::calibration_table(&plan, &mut scene, rows, &mut budget)?;
                meta["overlap_domain"] =
                    json!({"source":"effective_occurrences_and_background","rows":rows.len()});
            }
        }
        scenes.insert(name.to_owned(), meta);
        if opt.overlap {
            retained.push(scene);
        }
    }
    let normalizers = scenes
        .get("current")
        .and_then(|v| v.get("normalizers"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    let overlap = if opt.overlap {
        pairs::write(&plan, &retained, stage, &mut budget)?
    } else {
        Value::Null
    };
    Ok(
        json!({"scenes":scenes,"mess_variables":plan.mess_variables(),"normalizers":normalizers,"overlap":overlap,
              "model_cells":budget.valid,"overlap_cells":budget.pairs}),
    )
}
