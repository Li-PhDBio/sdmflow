use super::*;
use sdmflow_engine::background::{level_sample, plan, BackgroundRng, NearestPresence};
use std::collections::BTreeSet;
mod bias;
pub(super) use bias::biased;

pub(super) fn validate(p: &Project) -> Result<()> {
    bias::validate(p)?;
    if !p.background_sizes.is_empty()
        && (p.response != "presence"
            || p.pseudo_absence == "user"
            || p.background_sizes.len() > 50
            || p.background_sizes.iter().any(|n| !(1..=100000).contains(n))
            || (p.background_sizes.len() != p.pa_repetitions
                && !(p.pa_repetitions == 1 && p.cv_series_length.is_some()))
            || p.pa_column > p.background_sizes.len())
    {
        return Err("SDMFLOW_PA_SIZES: 背景数量须与重复组一一对应，每组 1 至 100000".into());
    }
    if p.aggregation == 0
        || p.aggregation > 1024
        || p.aggregation > 1
            && (!p.reference_sampling
                || p.response != "presence"
                || p.layers.is_empty()
                || !matches!(p.pseudo_absence.as_str(), "random" | "disk"))
    {
        return Err("SDMFLOW_PA_AGGREGATION: 聚合仅适用于参考栅格随机或距离采样".into());
    }
    if p.reference_sampling
        && p.response == "presence"
        && p.pa_seed.unwrap_or(p.seed) > i32::MAX as u64
    {
        return Err("SDMFLOW_PA_SEED".into());
    }
    if !p.priority_masks.is_empty()
        && (!p.factor_priority.is_empty()
            || p.priority_masks.len() > 32
            || !p.reference_sampling
            || p.response != "presence"
            || p.pseudo_absence == "user"
            || p.layers.is_empty()
            || !p.table_columns.is_empty()
            || p.categorical.is_empty()
            || p.priority_masks.iter().enumerate().any(|(i, path)| {
                path.as_os_str().is_empty()
                    || p.priority_masks[..i].contains(path)
                    || p.layers.contains(path)
            }))
    {
        return Err(
            "SDMFLOW_PA_PRIORITY_MASKS: 参考栅格采样需要分类变量及最多 32 张独立优先掩膜".into(),
        );
    }
    if !p.factor_priority.is_empty() {
        if p.factor_priority.len() > 32
            || p.categorical.is_empty()
            || !p.reference_sampling
            || p.response != "presence"
            || p.pseudo_absence == "user"
            || p.factor_priority.iter().enumerate().any(|(i, name)| {
                let field = name.to_ascii_lowercase();
                field.is_empty()
                    || p.factor_priority[..i]
                        .iter()
                        .chain(p.table_columns.iter())
                        .any(|v| v.eq_ignore_ascii_case(name))
                    || matches!(
                        field.as_str(),
                        "response"
                            | "presence"
                            | "pa"
                            | "presence_absence"
                            | "occurrencestatus"
                            | "出现"
                            | "有无"
                            | "fold"
                            | "折号"
                            | "weight"
                            | "权重"
                    )
                    || field.starts_with("_pa")
                    || field.starts_with("_alldata_")
                    || ["fold", "pa"].iter().any(|prefix| {
                        field
                            .strip_prefix(prefix)
                            .is_some_and(|v| v.parse::<usize>().is_ok())
                    })
            })
        {
            return Err("SDMFLOW_FACTOR_PRIORITY: 请指定独立的分类采样优先列".into());
        }
    }
    Ok(())
}
pub(super) fn resolve(p: &mut Project) {
    if p.response == "presence" && p.pseudo_absence != "user" {
        if p.background_sizes.is_empty() && p.reference_sampling {
            p.background_sizes = vec![p.background; p.pa_repetitions.max(p.pa_column)];
        }
        if let Some(&n) = p.background_sizes.get(p.pa_column - 1) {
            p.background = n;
        }
    }
}

fn factors(p: &Project, names: &[String]) -> Result<Vec<usize>> {
    p.categorical
        .iter()
        .map(|v| {
            names
                .iter()
                .position(|s| s == v)
                .ok_or_else(|| format!("SDMFLOW_UNKNOWN_FACTOR: {v}").into())
        })
        .collect()
}
pub(super) fn sampling_levels(
    p: &Project,
    names: &[String],
    rows: &[Record],
) -> Result<Vec<Vec<i64>>> {
    let mut columns = factors(p, names)?;
    columns.sort_unstable();
    columns.dedup();
    columns
        .into_iter()
        .map(|i| rows.iter().map(|row| code(row.x[i])).collect())
        .collect()
}
fn code(x: f64) -> Result<i64> {
    if !x.is_finite() || x.fract() != 0. || x.abs() > 9_007_199_254_740_991. {
        return Err("SDMFLOW_BAD_FACTOR: 分类变量需要整数编码".into());
    }
    Ok(x as i64)
}
struct Pools {
    priority_count: usize,
    ids: Vec<u32>,
    levels: Vec<Vec<i64>>,
    features: Vec<usize>,
}
impl Pools {
    fn new(p: &Project, names: &[String]) -> Result<Self> {
        let features = factors(p, names)?;
        Ok(Self {
            priority_count: p.priority_masks.len() + p.factor_priority.len(),
            ids: vec![],
            levels: vec![vec![]; features.len()],
            features,
        })
    }
    fn push(&mut self, id: u32, x: &[f64]) -> Result<()> {
        // Bound the peak allocation for ordering and per-level representatives.
        let stride = 12 + 8 * self.features.len() + self.priority_count;
        if (self.ids.len() + 1).saturating_mul(stride) > 256 * 1024 * 1024 {
            return Err("SDMFLOW_PA_POOL_LIMIT: 候选点内存预算不足，请缩小研究区、聚合栅格或使用流式随机采样".into());
        }
        self.ids.push(id);
        for (values, &col) in self.levels.iter_mut().zip(&self.features) {
            values.push(code(x[col])?);
        }
        Ok(())
    }
    fn draw(
        mut self,
        p: &Project,
        known: &[Record],
        grid: Option<&Grid>,
        mut priority: Vec<Vec<bool>>,
        progress: &Progress,
    ) -> Result<BTreeSet<u32>> {
        let n = self.ids.len();
        if n == 0 {
            return Err("SDMFLOW_PA_NO_CANDIDATE: 采样限制下没有可用背景点".into());
        }
        let mut covered = vec![];
        if !self.features.is_empty() {
            covered = vec![false; n];
            for m in &mut priority {
                m.resize(n + known.len(), false);
            }
            for row in known {
                covered.push(true);
                for (v, &col) in self.levels.iter_mut().zip(&self.features) {
                    v.push(code(row.x[col])?);
                }
            }
        }
        let mut stream = BackgroundRng::new(p.pa_seed.unwrap_or(p.seed))?;
        let sparse = |want: usize| {
            grid.is_some_and(|g| g.width as u64 * g.height as u64 > 250 * want as u64)
        };
        for run in plan(&p.background_sizes) {
            progress.check()?;
            let count = p.background_sizes[run].min(n);
            let current = run + 1 == p.pa_column;
            if grid.is_some() && !current && self.features.is_empty() && !sparse(count) {
                stream.skip_raster(n, count);
                continue;
            }
            let reserved = level_sample(&self.levels, &covered, &priority, &mut stream)?
                .into_iter()
                .map(|i| self.ids[i])
                .collect::<BTreeSet<_>>();
            if reserved.len() > count {
                return Err(format!(
                    "SDMFLOW_PA_FACTOR_BUDGET: 至少需要 {} 个背景点以覆盖分类水平",
                    reserved.len()
                )
                .into());
            }
            let need = count - reserved.len();
            let mut ids = if current {
                std::mem::take(&mut self.ids)
            } else {
                self.ids.clone()
            };
            if !reserved.is_empty() {
                ids.retain(|i| !reserved.contains(i));
            }
            let selected = if let Some(g) = grid {
                if need == 0 {
                    Vec::new()
                } else if sparse(need) {
                    stream.sparse(&ids, g.width, g.height, g.y, g.dy, need, || {
                        progress.cancelled()
                    })?
                } else {
                    if !current {
                        stream.skip_raster(ids.len(), need);
                        continue;
                    }
                    stream.raster(ids, g.width, g.y, g.dy, need)?
                }
            } else {
                stream.points(ids, need)?
            };
            if current {
                let combined = reserved
                    .into_iter()
                    .chain(selected)
                    .collect::<BTreeSet<_>>();
                if combined.len() != count {
                    return Err("SDMFLOW_PA_DUPLICATE".into());
                }
                return Ok(combined);
            }
        }
        Err("SDMFLOW_PA_INDEX".into())
    }
}
fn priority_columns(p: &Project, candidates: &[Record]) -> Result<Vec<Vec<bool>>> {
    if p.factor_priority.is_empty() {
        return Ok(vec![]);
    }
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_path(&p.observations)?;
    let columns = table::columns(&p.factor_priority, reader.headers()?)?;
    let mut output = vec![Vec::new(); columns.len()];
    let mut which = 0;
    for (pos, row) in reader.records().enumerate() {
        if which >= candidates.len() {
            break;
        }
        if candidates[which].source != Some(pos + 2) {
            continue;
        }
        let fields = row?;
        for (mask, &col) in output.iter_mut().zip(&columns) {
            mask.push(match fields[col].to_ascii_lowercase().as_str() {
                "true" | "1" => true,
                "false" | "0" | "" | "na" => false,
                _ => {
                    return Err(format!(
                        "SDMFLOW_FACTOR_MASK_VALUE: 第 {} 行优先列需要 0 或 1",
                        pos + 2
                    )
                    .into())
                }
            });
        }
        which += 1;
    }
    if which != candidates.len() {
        return Err("SDMFLOW_FACTOR_MASK_SIZE".into());
    }
    Ok(output)
}
fn envelope(p: &Project, obs: &[Record]) -> Result<Option<Envelope>> {
    if p.pseudo_absence != "sre" {
        return Ok(None);
    }
    Ok(Some(Envelope::new(
        &obs.iter().map(|r| r.x.as_slice()).collect::<Vec<_>>(),
        p.sre_quantile,
    )?))
}
fn in_band(p: &Project, tree: Option<&NearestPresence>, lon: f64, lat: f64) -> bool {
    tree.is_none_or(|tree| {
        let distance = tree.km(lon, lat);
        distance > p.min_km && p.max_km.is_none_or(|max| distance <= max)
    })
}
pub(super) fn points(
    p: &Project,
    names: &[String],
    rows: Vec<Record>,
    progress: &Progress,
) -> Result<Vec<Record>> {
    let (mut obs, mut candidates): (Vec<_>, Vec<_>) = rows.into_iter().partition(|r| r.y == 1.);
    if obs.is_empty() {
        return Err("SDMFLOW_PA_NO_PRESENCE".into());
    }
    let env = envelope(p, &obs)?;
    let tree = if p.pseudo_absence == "disk" {
        Some(NearestPresence::new(
            &obs.iter().map(|r| (r.lon, r.lat)).collect::<Vec<_>>(),
        )?)
    } else {
        None
    };
    candidates.retain(|r| {
        env.as_ref().is_none_or(|e| e.predict(&r.x) == 0.)
            && in_band(p, tree.as_ref(), r.lon, r.lat)
    });
    candidates.sort_by_key(|r| r.source);
    let priority = priority_columns(p, &candidates)?;
    let mut pool = Pools::new(p, names)?;
    for c in &candidates {
        pool.push(c.id, &c.x)?;
    }
    let selected = pool.draw(p, &obs, None, priority, progress)?;
    obs.extend(candidates.into_iter().filter(|c| selected.contains(&c.id)));
    obs.sort_by_key(|r| r.source);
    Ok(obs)
}

pub(super) fn raster(
    p: &Project,
    data: &mut Data,
    rows: &mut Vec<Record>,
    mut mask: Option<Layer>,
    occupied: &HashSet<u32>,
    dropped: &mut Vec<(usize, &'static str)>,
    progress: &Progress,
) -> Result<()> {
    if !p.factor_priority.is_empty() {
        return Err("SDMFLOW_PA_PRIORITY_COLUMNS: 优先列需要表格候选点".into());
    }
    let g = &data.grid;
    let mut masks = Vec::new();
    for path in &p.priority_masks {
        let mut layer = Layer::open(path)?;
        layer.align(g, &p.alignment, true)?;
        masks.push(layer);
    }
    let mut priority = vec![Vec::new(); masks.len()];
    let factor = p.aggregation as u32;
    let coarse = Grid {
        width: g.width.div_ceil(factor),
        height: g.height.div_ceil(factor),
        x: g.x,
        y: g.y,
        dx: g.dx * factor as f64,
        dy: g.dy * factor as f64,
    };
    let block = |id: u32| id / g.width / factor * coarse.width + id % g.width / factor;
    let original = |id: u32| {
        ((id / coarse.width) * factor + factor / 2) * g.width
            + (id % coarse.width) * factor
            + factor / 2
    };
    let unavailable = occupied.iter().copied().map(block).collect::<HashSet<_>>();
    let known = rows.iter().map(|r| block(r.id)).collect::<HashSet<_>>();
    let centers = known
        .iter()
        .copied()
        .map(|id| centre(&coarse, id))
        .collect::<Vec<_>>();
    let tree = if p.pseudo_absence == "disk" {
        Some(NearestPresence::new(&centers)?)
    } else {
        None
    };
    let env = envelope(p, rows)?;
    let mut complete = vec![true; coarse.width as usize];
    let mut invalid_known = HashSet::new();
    let mut pool = Pools::new(p, &data.names)?;
    let mut center_values = if p.categorical.is_empty() {
        vec![]
    } else {
        vec![vec![0.; data.names.len()]; coarse.width as usize]
    };
    cells(&mut data.layers, g, |id, x| {
        let y = id / g.width;
        let col = id % g.width;
        if col == 0 {
            progress.check()?;
            if y % factor == 0 {
                complete.fill(true);
            }
        }
        let coarse_col = (col / factor) as usize;
        if x.iter().any(|v| !v.is_finite())
            || mask
                .as_mut()
                .map(|m| m.row(y).map(|r| r[col as usize]))
                .transpose()?
                .is_some_and(|v| !v.is_finite() || v <= 0.)
        {
            complete[coarse_col] = false;
        }
        if !center_values.is_empty() && col % factor == factor / 2 && y % factor == factor / 2 {
            center_values[coarse_col].copy_from_slice(x);
        }
        if col % factor == factor - 1 && y % factor == factor - 1 {
            let group = block(id);
            if !complete[coarse_col] {
                if known.contains(&group) {
                    invalid_known.insert(group);
                }
                return Ok(());
            }
            if unavailable.contains(&group) || env.as_ref().is_some_and(|e| e.predict(x) > 0.) {
                return Ok(());
            }
            let (lon, lat) = centre(&coarse, group);
            if in_band(p, tree.as_ref(), lon, lat) {
                // Use the same representative cell as the categorical predictors.
                let center = original(group);
                for (layer, flags) in masks.iter_mut().zip(&mut priority) {
                    let value = layer.row(center / g.width)?[(center % g.width) as usize];
                    if value.is_finite() && value != 0. && value != 1. {
                        return Err(format!("SDMFLOW_PA_PRIORITY_VALUE: 优先掩膜像元 {center} 仅接受 0、1 或 NoData").into());
                    }
                    flags.push(value == 1.);
                }
                pool.push(
                    group,
                    if center_values.is_empty() {
                        x
                    } else {
                        &center_values[coarse_col]
                    },
                )?;
            }
        }
        Ok(())
    })?;
    rows.retain(|r| {
        let id = block(r.id);
        let valid = !invalid_known.contains(&id)
            && id % coarse.width < g.width / factor
            && id / coarse.width < g.height / factor;
        if !valid {
            dropped.push((r.source.unwrap_or(0), "aggregate_nodata"))
        }
        valid
    });
    if rows.is_empty() {
        return Err("SDMFLOW_PA_NO_PRESENCE".into());
    }
    let selected = pool.draw(p, rows, Some(&coarse), priority, progress)?;
    for group in selected {
        let id = original(group);
        let mut x = Vec::new();
        for layer in &mut data.layers {
            x.push(layer.row(id / g.width)?[(id % g.width) as usize]);
        }
        let (lon, lat) = centre(&coarse, group);
        rows.push(Record {
            id,
            source: None,
            x,
            y: 0.,
            weight: 1.,
            fold: 0,
            lon,
            lat,
        });
    }
    rows.sort_by_key(|r| r.source.unwrap_or(usize::MAX));
    Ok(())
}

pub(super) fn protect_levels(
    p: &Project,
    names: &[String],
    rows: &mut [Record],
) -> Result<Vec<u32>> {
    let mut protected = Vec::new();
    if p.categorical.is_empty() || !p.reference_sampling || p.response != "presence" {
        return Ok(protected);
    }
    for col in factors(p, names)? {
        let mut groups = BTreeMap::<i64, Vec<usize>>::new();
        for (i, r) in rows.iter().enumerate() {
            groups.entry(code(r.x[col])?).or_default().push(i);
        }
        for group in groups.values() {
            let first = group[0];
            let f = rows[first].fold;
            if f > 0 && group.iter().all(|&i| rows[i].fold == f) {
                if !matches!(
                    p.cv.as_str(),
                    "kfold" | "random" | "biomod_kfold" | "biomod_random" | "biomod_sample"
                ) {
                    continue;
                }
                rows[first].fold = 0;
                protected.push(rows[first].id);
            }
        }
    }
    Ok(protected)
}

pub(super) fn write_rows(
    dir: &Path,
    rows: &[Record],
    p: &Project,
    protected: &[u32],
) -> Result<()> {
    if p.response != "presence" {
        return Ok(());
    }
    bias::audit(dir, p, rows)?;
    let mut report = csv::Writer::from_path(dir.join("background.csv"))?;
    report.write_record([
        "pixel_id",
        "source_row",
        "longitude",
        "latitude",
        "response",
        "pa",
        "origin",
        "training_only_for_level",
    ])?;
    for row in rows {
        report.serialize((
            row.id,
            row.source,
            row.lon.is_finite().then_some(row.lon),
            row.lat.is_finite().then_some(row.lat),
            row.y as u8,
            p.pa_column,
            if row.y == 1. {
                "presence"
            } else if p.pseudo_absence == "user" {
                "user"
            } else if row.source.is_some() {
                "candidate"
            } else if p.bias_layer.is_some() {
                "biased_grid"
            } else {
                "grid"
            },
            protected.contains(&row.id),
        ))?;
    }
    report.flush()?;
    Ok(())
}
pub(super) fn join(dir: &Path, p: &Project) -> Result<()> {
    if p.response != "presence" {
        return Ok(());
    }
    let mut members = BTreeMap::<u32, (Vec<String>, u64)>::new();
    for pa in 1..=p.pa_repetitions {
        for cv in 1..=p.cv_repetitions {
            let sub = dir.join(format!("PA{pa}_RUN{cv}"));
            let mut reader = csv::Reader::from_path(sub.join("samples.csv"))?;
            let mut seen = HashSet::new();
            for row in reader.records() {
                let row = row?;
                let id = row[0].parse::<u32>()?;
                if !seen.insert(id) {
                    return Err("SDMFLOW_PA_DUPLICATE".into());
                }
                let values = row
                    .iter()
                    .take(5)
                    .chain(row.iter().skip(6).take(p.table_columns.len()))
                    .map(str::to_owned)
                    .collect::<Vec<_>>();
                let item = members.entry(id).or_insert_with(|| (values.clone(), 0));
                if item.0 != values || (cv > 1 && item.1 & (1u64 << (pa - 1)) == 0) {
                    return Err("SDMFLOW_PA_INCONSISTENT".into());
                }
                item.1 |= 1u64 << (pa - 1);
            }
            if cv > 1
                && members
                    .values()
                    .filter(|(_, mask)| mask & (1u64 << (pa - 1)) != 0)
                    .count()
                    != seen.len()
            {
                return Err("SDMFLOW_PA_INCONSISTENT".into());
            }
        }
    }
    let mut writer = csv::Writer::from_path(dir.join("pa_table.csv"))?;
    let coords = members.values().any(|(row, _)| !row[2].is_empty());
    let mut header = vec!["pixel_id".to_owned(), "source_row".into()];
    if coords {
        header.extend(["longitude".into(), "latitude".into()]);
    }
    header.push("response".into());
    header.extend((1..=p.pa_repetitions).map(|pa| format!("pa{pa}")));
    header.push("species".into());
    header.extend_from_slice(&p.table_columns);
    writer.write_record(&header)?;
    let species = splits::check_input(p)?;
    let safe = if species.trim_start().starts_with(['=', '+', '-', '@']) {
        format!("'{species}")
    } else {
        species
    };
    for (_, (vals, mask)) in members {
        let mut row = vals[..2].to_vec();
        if coords {
            row.extend_from_slice(&vals[2..4]);
        }
        row.push(vals[4].clone());
        row.extend((0..p.pa_repetitions).map(|i| ((mask >> i) & 1).to_string()));
        row.push(safe.clone());
        row.extend_from_slice(&vals[5..]);
        writer.write_record(row)?;
    }
    writer.flush()?;
    Ok(())
}

pub(super) fn previous_sizes(p: &Project) -> Vec<usize> {
    if !p.reference_sampling
        || p.response != "presence"
        || p.pseudo_absence == "user"
        || p.background_sizes.is_empty()
    {
        return Vec::new();
    }
    plan(&p.background_sizes)
        .into_iter()
        .take_while(|&i| i + 1 != p.pa_column)
        .flat_map(|i| {
            std::iter::repeat_n(
                p.background_sizes[i],
                p.cv_series_length.unwrap_or(p.cv_repetitions),
            )
        })
        .collect()
}

pub(super) fn check_levels(
    p: &Project,
    names: &[String],
    rows: &[Record],
    external: &[Record],
) -> Result<()> {
    for col in factors(p, names)? {
        let mut levels = BTreeMap::new();
        for r in rows {
            let f = levels.entry(code(r.x[col])?).or_insert(r.fold);
            if *f != r.fold {
                *f = 0;
            }
        }
        if !(2..=32).contains(&levels.len()) {
            return Err(
                format!("SDMFLOW_BAD_FACTOR: {} 需有 2 至 32 个有效类别", names[col]).into(),
            );
        }
        for r in external {
            if !levels.contains_key(&code(r.x[col])?) {
                return Err(format!(
                    "SDMFLOW_UNKNOWN_FACTOR_LEVEL: 独立评估中的 {} 有未参与训练的类别",
                    names[col]
                )
                .into());
            }
        }
        if let Some((value, fold)) = levels.iter().find(|(_, f)| **f != 0) {
            return Err(format!(
                "SDMFLOW_CV_FACTOR_LEVEL: 第 {fold} 折训练集缺少 {} 的类别 {value}",
                names[col]
            )
            .into());
        }
    }
    Ok(())
}
