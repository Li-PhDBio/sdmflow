//! Grouped folds and spherical exclusion around validation points.
use super::*;
use sdmflow_engine::background::NearestPresence;
use std::cmp::Reverse;
mod archive_roles;
pub(super) use archive_roles::ArchiveRoles;

pub(super) fn zero(km: &f64) -> bool {
    *km == 0.
}

pub(super) fn per_fold(p: &Project) -> bool {
    p.cv_buffer_km > 0. && matches!(p.cv.as_str(), "grid" | "group" | "user" | "kfold")
}

pub(super) fn validate(p: &Project) -> Result<()> {
    let group = p.cv_group.as_deref().map(str::trim);
    if (p.cv == "group") != group.is_some() || group == Some("") {
        return Err("SDMFLOW_CV_GROUP_COLUMN: 分组验证需要一个非空分组列名".into());
    }
    if let Some(name) = group {
        let field = name.to_ascii_lowercase();
        if matches!(
            field.as_str(),
            "response"
                | "presence"
                | "presence_absence"
                | "occurrencestatus"
                | "出现"
                | "有无"
                | "pa"
                | "fold"
                | "折号"
                | "weight"
                | "权重"
        ) || field.starts_with("_alldata_run")
            || field.starts_with("_pa")
            || p.table_columns.iter().any(|v| v.eq_ignore_ascii_case(name))
        {
            return Err("SDMFLOW_PREDICTOR_LEAK: 分组列须独立于响应、权重、掩码和预测变量".into());
        }
        if p.response == "presence" && !p.layers.is_empty() && p.pseudo_absence != "user" {
            return Err("SDMFLOW_CV_GROUP_BACKGROUND: 自动栅格背景无分组列，请提供逐行分组与 PA 掩码或选用网格分块".into());
        }
    }
    if !(0. ..=20040.).contains(&p.cv_block_km) || (p.cv == "grid") != (p.cv_block_km > 0.) {
        return Err(
            "SDMFLOW_CV_BLOCK_KM: 仅网格分块可设置边长，单位 km，取值须大于 0 且不超过 20040"
                .into(),
        );
    }
    if !(0. ..=20040.).contains(&p.cv_buffer_km) {
        return Err("SDMFLOW_CV_BUFFER_KM: 缓冲距离须为 0 至 20040 km".into());
    }
    if p.cv_buffer_km == 0. {
        return Ok(());
    }
    if per_fold(p) {
        if p.aoa {
            return Err("SDMFLOW_CV_BUFFER_AOA: AOA 尚不能识别逐折排除，请关闭 AOA 或缓冲".into());
        }
        return Ok(());
    }
    if !matches!(
        p.cv.as_str(),
        "random" | "calibration" | "biomod_random" | "biomod_sample"
    ) {
        return Err(
            "SDMFLOW_CV_BUFFER_MODE: 缓冲支持 grid、group、user、kfold 以及单次或重复留出".into(),
        );
    }
    if p.response == "presence" && p.cv_repetitions > 1 {
        return Err(
            "SDMFLOW_CV_BUFFER_PA: 缓冲后背景组在不同验证重复间无法保证一致，请分开建模".into(),
        );
    }
    Ok(())
}

// Temporary marker between CSV parsing and design construction. It never
// leaves this phase as a fold number or a training role.
pub(super) const MASKED: usize = usize::MAX;

#[derive(Default)]
pub(super) struct Design {
    pub(super) masked: usize,
    groups: Vec<String>,
    grid: Option<GridLayout>,
    excluded: Vec<(u32, Option<usize>, f64, f64)>,
    // One bit per validation fold (1..=30). Row order is fixed after collection.
    omitted: Vec<u32>,
}

// Distances use the same equatorial sphere as the engine's spatial index.
#[derive(Serialize)]
struct GridLayout {
    west: f64,
    south: f64,
    standard_parallel: f64,
    km_per_degree_x: f64,
    km_per_degree_y: f64,
}

fn grid_cells(rows: &[Record], km: f64) -> Result<(GridLayout, Vec<String>)> {
    let x = partitions::axis(rows);
    let mut west = f64::INFINITY;
    let mut south = f64::INFINITY;
    let mut north = f64::NEG_INFINITY;
    for row in rows {
        west = west.min(x(row.lon));
        south = south.min(row.lat);
        north = north.max(row.lat);
    }
    let standard_parallel = (north + south) / 2.;
    let km_per_degree_y = 6378.137 * std::f64::consts::PI / 180.;
    let km_per_degree_x = km_per_degree_y * standard_parallel.to_radians().cos();
    if km_per_degree_x < 1e-8 || (40076. / km) > (1u64 << 52) as f64 {
        return Err("SDMFLOW_CV_BLOCK_KM: 请检查极区坐标和网格边长".into());
    }
    let grid = GridLayout {
        west,
        south,
        standard_parallel,
        km_per_degree_x,
        km_per_degree_y,
    };
    let cells = rows
        .iter()
        .map(|r| {
            let col = ((x(r.lon) - west) * km_per_degree_x / km).floor() as i64;
            let row = ((r.lat - south) * km_per_degree_y / km).floor() as i64;
            format!("{col}:{row}")
        })
        .collect();
    Ok((grid, cells))
}

fn group_labels(path: &Path, name: &str, rows: &[Record]) -> Result<Vec<String>> {
    let mut file = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_path(path)?;
    let mut matches = file
        .headers()?
        .iter()
        .enumerate()
        .filter(|(_, h)| h.eq_ignore_ascii_case(name));
    let column = matches
        .next()
        .ok_or_else(|| format!("SDMFLOW_CV_GROUP_COLUMN: 找不到分组列 {name}"))?
        .0;
    if matches.next().is_some() {
        return Err(format!("SDMFLOW_CV_GROUP_COLUMN: 分组列 {name} 重复").into());
    }
    let mut labels = Vec::new();
    for (i, row) in file.records().enumerate() {
        let record = row?;
        let label = &record[column];
        if label.is_empty() || label.eq_ignore_ascii_case("NA") {
            return Err(format!("SDMFLOW_CV_GROUP_MISSING: 第 {} 行 {name} 缺失", i + 2).into());
        }
        labels.push(label.to_owned());
    }
    rows.iter()
        .map(|r| {
            r.source
                .and_then(|n| n.checked_sub(2))
                .and_then(|n| labels.get(n))
                .cloned()
                .ok_or_else(|| "SDMFLOW_CV_GROUP_MISSING: 有效样本没有原始分组记录".into())
        })
        .collect()
}

// Larger groups first, seed breaks size ties. Labels never determine the assignment.
fn assign_units<K: Ord>(p: &Project, rows: &mut [Record], labels: &[K]) -> Result<()> {
    if labels.len() != rows.len() {
        return Err("SDMFLOW_CV_UNIT_LENGTH".into());
    }
    let mut units = BTreeMap::<&K, Vec<usize>>::new();
    for (i, key) in labels.iter().enumerate() {
        units.entry(key).or_default().push(i);
    }
    if units.len() < p.folds {
        return Err(format!(
            "SDMFLOW_CV_GROUP_COUNT: 仅 {} 个有效组，少于 {} 折",
            units.len(),
            p.folds
        )
        .into());
    }
    let mut seed = p.seed;
    let mut order: Vec<_> = units
        .into_values()
        .map(|v| (Reverse(v.len()), random(&mut seed), v))
        .collect();
    order.sort_by_key(|(size, tie, _)| (*size, *tie));
    let mut load = vec![0; p.folds];
    for (_, _, members) in order {
        let fold = (0..p.folds)
            .min_by_key(|&i| load[i])
            .ok_or("SDMFLOW_CV_GROUP_COUNT")?;
        load[fold] += members.len();
        for i in members {
            rows[i].fold = fold + 1;
        }
    }
    Ok(())
}

fn units(p: &Project, rows: &[Record]) -> Result<Design> {
    let mut design = Design::default();
    if let Some(name) = p.cv_group.as_deref() {
        design.groups = group_labels(&p.observations, name.trim(), rows)?;
    } else if p.cv_block_km > 0. {
        let (grid, cells) = grid_cells(rows, p.cv_block_km)?;
        design.groups = cells;
        design.grid = Some(grid);
    }
    Ok(design)
}

pub(super) fn split(p: &Project, names: &[String], rows: &mut [Record]) -> Result<(usize, Design)> {
    let design = units(p, rows)?;
    if design.groups.is_empty() {
        return Ok((assign_folds(p, names, rows)?, design));
    }
    assign_units(p, rows, &design.groups)?;
    Ok((p.folds, design))
}

// Freeze the units before subsetting. In particular, dropping the westernmost
// fold must not shift the spatial grid or change its standard parallel.
pub(super) fn tuning_units(p: &Project, rows: &[Record]) -> Result<Option<Vec<usize>>> {
    if !p.tune {
        return Ok(None);
    }
    let design = units(p, rows)?;
    let mut codes: BTreeMap<_, _> = design.groups.iter().map(|s| (s.as_str(), 0usize)).collect();
    for (i, code) in codes.values_mut().enumerate() {
        *code = i + 1;
    }
    let ids: Vec<_> = design.groups.iter().map(|s| codes[s.as_str()]).collect();
    if p.layers.is_empty() {
        check_tuning_sites(rows, &ids)?;
    }
    Ok((!ids.is_empty()).then_some(ids))
}

fn check_tuning_sites(rows: &[Record], units: &[usize]) -> Result<()> {
    let mut locations = std::collections::HashMap::new();
    let bits = |v: f64| if v == 0. { 0 } else { v.to_bits() };
    for (index, r) in rows.iter().enumerate() {
        if !r.lon.is_finite() || !r.lat.is_finite() {
            continue;
        }
        let key = (bits(crate::longitude(r.lon)), bits(r.lat));
        let unit = units.get(index).copied().unwrap_or(index + 1);
        if locations.insert(key, unit).is_some_and(|old| old != unit) {
            return Err(format!("SDMFLOW_TUNING_SITE_CONFLICT: 第 {} 行与同一地点记录属于不同单元，请统一分组或先按坐标去重", r.source.unwrap_or(index+2)).into());
        }
    }
    Ok(())
}

pub(super) fn inner_folds(p: &Project, rows: &mut [Record], ids: &[usize]) -> Result<usize> {
    assign_units(p, rows, ids)?;
    validation_check(p, rows, p.folds)?;
    Ok(p.folds)
}

impl Design {
    pub(super) fn check_external(&self, p: &Project, external: &[Record]) -> Result<()> {
        let (Some(name), Some(path)) = (&p.cv_group, &p.evaluation) else {
            return Ok(());
        };
        let training: HashSet<_> = self.groups.iter().collect();
        let labels = group_labels(path, name.trim(), external)?;
        if let Some(label) = labels.iter().find(|group| training.contains(group)) {
            return Err(format!(
                "SDMFLOW_EVALUATION_GROUP_OVERLAP: 分组列 {name} 的组 {label} 同时出现在训练与外部评估中"
            ).into());
        }
        Ok(())
    }

    pub(super) fn buffered(&self) -> bool {
        !self.omitted.is_empty()
    }

    pub(super) fn omitted(&self, row: usize, fold: usize) -> bool {
        fold != 0 && self.buffered() && self.omitted[row] & (1 << fold) != 0
    }

    /// Each validation point contributes a closed disc. No pairwise matrix.
    fn buffers(
        &mut self,
        p: &Project,
        rows: &[Record],
        folds: usize,
        progress: &Progress,
    ) -> Result<()> {
        if folds > 30 || rows.len().saturating_mul(folds) > 20_000_000 {
            return Err("SDMFLOW_CV_BUFFER_SIZE: 逐折缓冲最多 30 折和 2000 万条样本角色".into());
        }
        if rows
            .iter()
            .any(|r| !(-180. ..=180.).contains(&r.lon) || !(-90. ..=90.).contains(&r.lat))
        {
            return Err("SDMFLOW_CV_BUFFER_COORDINATES: 逐折缓冲需要经纬度有效的全部样本".into());
        }
        self.omitted = vec![0; rows.len()];
        for fold in 1..=folds {
            progress.check()?;
            let held: Vec<_> = rows
                .iter()
                .filter(|r| r.fold == fold)
                .map(|r| (r.lon, r.lat))
                .collect();
            if held.is_empty() {
                continue;
            }
            let index = NearestPresence::new(&held)?;
            for (i, row) in rows.iter().enumerate() {
                if i % 512 == 0 {
                    progress.check()?;
                }
                if row.fold != fold && index.km(row.lon, row.lat) <= p.cv_buffer_km {
                    self.omitted[i] |= 1 << fold;
                }
            }
        }
        Ok(())
    }

    pub(super) fn training<'a>(
        &'a self,
        rows: &'a [Record],
        fold: usize,
    ) -> impl Iterator<Item = &'a Record> {
        rows.iter()
            .enumerate()
            .filter(move |(i, r)| fold == 0 || (r.fold != fold && !self.omitted(*i, fold)))
            .map(|(_, r)| r)
    }

    pub(super) fn check(
        &self,
        p: &Project,
        names: &[String],
        rows: &[Record],
        folds: usize,
    ) -> Result<()> {
        if !self.buffered() {
            return validation_check(p, rows, folds);
        }
        validate_roles(p, rows, folds)?;
        let classes = if p.binary() {
            2
        } else if p.factor() {
            rows.iter().map(|r| r.y as usize).max().unwrap_or(0) + 1
        } else {
            1
        };
        for fold in 1..=folds {
            let mut seen = vec![false; classes];
            for row in self.training(rows, fold) {
                seen[if classes == 1 { 0 } else { row.y as usize }] = true;
            }
            if self.masked > 0 && seen.contains(&false) {
                return Err(format!(
                    "SDMFLOW_CV_MASK_EMPTY: 第 {fold} 折排除 NA 后缺少必要的训练类别"
                )
                .into());
            }
            if seen.contains(&false) {
                return Err(format!("SDMFLOW_CV_BUFFER_EMPTY: 第 {fold} 折缓冲后训练集为空或缺少必要类别，请减小距离或更改分折").into());
            }
            self.check_predictor_levels(p, names, rows, fold)?;
        }
        Ok(())
    }

    fn check_predictor_levels(
        &self,
        p: &Project,
        names: &[String],
        rows: &[Record],
        fold: usize,
    ) -> Result<()> {
        for (j, name) in names
            .iter()
            .enumerate()
            .filter(|(_, n)| p.categorical.contains(n))
        {
            let seen: HashSet<_> = self.training(rows, fold).map(|r| r.x[j] as i64).collect();
            if rows.iter().any(|r| !seen.contains(&(r.x[j] as i64))) {
                return Err(format!(
                    "SDMFLOW_CV_FACTOR_LEVEL: 第 {fold} 折缓冲后训练集缺少 {name} 的类别"
                )
                .into());
            }
        }
        Ok(())
    }

    /// Keep the existing single-holdout policy: remove exclusions even from the full fit.
    pub(super) fn exclude(
        &mut self,
        p: &Project,
        rows: &mut Vec<Record>,
        dropped: &mut Vec<(usize, &'static str)>,
        protected: &mut Vec<u32>,
        folds: usize,
        progress: &Progress,
    ) -> Result<()> {
        self.distance_exclusions(p, rows, dropped, protected, folds, progress)?;
        if p.cv != "calibration" || !rows.iter().any(|r| r.fold == MASKED) {
            return Ok(());
        }
        if p.aoa {
            return Err("SDMFLOW_CV_MASK_AOA: 适用范围计算暂不接受分折排除项".into());
        }
        self.omitted.resize(rows.len(), 0);
        for (i, row) in rows.iter_mut().enumerate() {
            if row.fold == MASKED {
                self.omitted[i] |= 1 << 1;
                self.masked += 1;
                row.fold = 0;
            }
        }
        Ok(())
    }
    fn distance_exclusions(
        &mut self,
        p: &Project,
        rows: &mut Vec<Record>,
        dropped: &mut Vec<(usize, &'static str)>,
        protected: &mut Vec<u32>,
        folds: usize,
        progress: &Progress,
    ) -> Result<()> {
        if p.cv_buffer_km == 0. {
            return Ok(());
        }
        if per_fold(p) {
            return self.buffers(p, rows, folds, progress);
        }
        let held: Vec<_> = rows
            .iter()
            .filter(|r| r.fold == 1)
            .map(|r| (r.lon, r.lat))
            .collect();
        if held.is_empty() {
            return Ok(());
        }
        let index = NearestPresence::new(&held)?;
        let mut kept = Vec::with_capacity(rows.len());
        for (i, row) in rows.drain(..).enumerate() {
            if i % 512 == 0 {
                progress.check()?;
            }
            if row.fold == 1 || index.km(row.lon, row.lat) > p.cv_buffer_km {
                kept.push(row);
                continue;
            }
            dropped.push((row.source.unwrap_or(0), "within_buffer"));
            self.excluded.push((row.id, row.source, row.lon, row.lat));
        }
        *rows = kept;
        if !protected.is_empty() {
            let ids: HashSet<_> = rows.iter().map(|r| r.id).collect();
            protected.retain(|id| ids.contains(id));
        }
        Ok(())
    }

    pub(super) fn write(
        &self,
        dir: &Path,
        p: &Project,
        rows: &[Record],
        folds: usize,
        progress: &Progress,
    ) -> Result<()> {
        self.write_roles(dir, p, rows, folds, progress, true)
    }

    pub(super) fn write_validation(
        &self,
        dir: &Path,
        p: &Project,
        rows: &[Record],
        folds: usize,
        progress: &Progress,
    ) -> Result<()> {
        self.write_roles(dir, p, rows, folds, progress, false)
    }

    fn write_roles(
        &self,
        dir: &Path,
        p: &Project,
        rows: &[Record],
        folds: usize,
        progress: &Progress,
        full_fit: bool,
    ) -> Result<()> {
        if self.groups.is_empty() && p.cv_buffer_km == 0. && self.masked == 0 {
            return Ok(());
        }
        let mut writer = csv::Writer::from_path(dir.join("cv_roles.csv"))?;
        writer.write_record([
            "pixel_id",
            "source_row",
            "fold",
            "role",
            "reason",
            "group",
            "lon",
            "lat",
            "full_fit",
        ])?;
        let mut counts = vec![[0usize; 3]; folds];
        for (i, r) in rows.iter().enumerate() {
            if i % 128 == 0 {
                progress.check()?;
            }
            let group = self.groups.get(i).map_or("", String::as_str);
            let lon = r.lon.is_finite().then_some(r.lon);
            let lat = r.lat.is_finite().then_some(r.lat);
            for fold in 1..=folds {
                let (column, role, reason) = if r.fold == fold {
                    (1, "validation", "")
                } else if self.omitted(i, fold) {
                    (
                        2,
                        "excluded",
                        if self.masked > 0 {
                            "user_mask"
                        } else {
                            "within_buffer"
                        },
                    )
                } else {
                    (0, "training", "")
                };
                counts[fold - 1][column] += 1;
                writer.serialize((
                    r.id, r.source, fold, role, reason, group, lon, lat, full_fit,
                ))?;
            }
        }
        for &(id, source, lon, lat) in &self.excluded {
            writer.serialize((
                id,
                source,
                1,
                "excluded",
                "within_buffer",
                "",
                lon,
                lat,
                false,
            ))?;
        }
        writer.flush()?;
        counts[0][2] += self.excluded.len();
        let excluded: usize = counts.iter().map(|c| c[2]).sum();
        let fold_counts:Vec<_>=counts.iter().enumerate().map(|(i,[training,validation,excluded])|{
            json!({"fold":i+1,"training":training,"validation":validation,"excluded":excluded})
        }).collect();
        let scope = if !full_fit {
            "none"
        } else if self.buffered() {
            "all_eligible"
        } else {
            "retained_only"
        };
        let note = match scope {
            _ if self.masked>0 && full_fit=>"用户掩码中的 NA 行不进入本轮训练、调参或验证，仅参加全量模型。距离缓冲和独立评估行不参加全量模型。",
            _ if self.masked>0=>"仅进行分折验证。用户掩码中的 NA 行不参加本轮训练、调参或验证。",
            "all_eligible" => "缓冲按外折独立生效。排除行不参加该折训练、内层调参或验证，不改变其在其他折的角色。全量拟合使用全部有效样本，不含外部评估行。",
            "none" => "仅进行分折验证，没有全量拟合。每折缓冲排除行和外部评估行不参加该折训练。",
            _ => "全量拟合包括本次保留的训练行与验证行，不包括缓冲排除行和外部评估行。",
        };
        let data = json!({
            "strategy":p.cv, "seed":p.seed, "folds":folds, "cv_repetition":p.cv_column,
            "pa":p.pa_column, "group_column":p.cv_group, "block_km":p.cv_block_km,
            "grid":self.grid, "buffer_km":p.cv_buffer_km, "sphere_radius_km":6378.137,
            "roles":"cv_roles.csv", "fold_counts":fold_counts, "excluded_roles":excluded,
            "excluded_rows":self.excluded.len()+self.omitted.iter().filter(|&&m| m!=0).count(),
            "user_exclusions":self.masked,"buffer_scope":if per_fold(p) {"per_outer_fold"} else if p.cv_buffer_km>0. {"holdout"} else {"none"},
            "full_fit_rows":if full_fit { rows.len() } else { 0 },
            "full_fit_scope":scope, "scope_note":note
        });
        fs::write(
            dir.join("cv_design.json"),
            serde_json::to_vec_pretty(&data)?,
        )?;
        Ok(())
    }
}
