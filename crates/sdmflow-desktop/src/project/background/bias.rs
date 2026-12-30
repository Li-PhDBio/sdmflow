//! Survey-effort sampling with a bounded A-Res reservoir. For each eligible
//! cell keep the smallest log(-log(U)) - log(weight) scores, equivalent to
//! Efraimidis & Spirakis (2006), doi:10.1016/j.ipl.2005.11.003.
use super::*;
use std::{cmp::Ordering, collections::BinaryHeap};

pub(super) fn validate(p: &Project) -> Result<()> {
    let Some(path) = p.bias_layer.as_ref() else {
        return Ok(());
    };
    if p.response != "presence"
        || p.layers.is_empty()
        || !p.table_columns.is_empty()
        || p.reference_sampling
        || p.pseudo_absence != "random"
        || p.aggregation != 1
        || !p.priority_masks.is_empty()
        || !p.factor_priority.is_empty()
    {
        return Err("SDMFLOW_BIAS_STRATEGY: 调查强度仅支持出现点与栅格的原生随机背景抽样，请关闭参考抽样、聚合与优先条件".into());
    }
    if path.as_os_str().is_empty() || predictors(p).any(|v| v == path) {
        return Err("SDMFLOW_BIAS_PREDICTOR: 调查强度图层必须独立于环境预测变量".into());
    }
    Ok(())
}

fn predictors(p: &Project) -> impl Iterator<Item = &PathBuf> {
    p.layers.iter().chain(p.scenarios.values().flatten())
}

fn effort(p: &Project, g: &Grid) -> Result<Layer> {
    let source = p.bias_layer.as_deref().ok_or("SDMFLOW_BIAS_PATH")?;
    let mut weights = Layer::open(source)?;
    // Nearest-neighbor resampling preserves excluded zero/NoData cells.
    weights.align(g, &p.alignment, true)?;
    Ok(weights)
}

struct Entry {
    key: f64,
    record: Record,
}
impl PartialEq for Entry {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Entry {}
impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Entry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key
            .total_cmp(&other.key)
            .then(self.record.id.cmp(&other.record.id))
    }
}

fn log_arrival(seed: &mut u64, weight: f64) -> f64 {
    // SplitMix64, 52-bit midpoints strictly inside (0,1).
    *seed = seed.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = *seed;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    let u = (((z ^ (z >> 31)) >> 12) as f64 + 0.5) / 4503599627370496.;
    (-u.ln()).ln() - weight.ln()
}

pub(in crate::project) fn biased(
    p: &Project,
    data: &mut Data,
    mut rows: Vec<Record>,
    mut mask: Option<Layer>,
    unavailable: &HashSet<u32>,
    progress: &Progress,
) -> Result<Vec<Record>> {
    progress.step("根据调查强度进行无放回背景抽样")?;
    let path = p.bias_layer.as_deref().ok_or("SDMFLOW_BIAS_PATH")?;
    let canonical = path.canonicalize()?;
    let bytes = path.metadata()?.len();
    let digest = checksum(path)?;
    for predictor in predictors(p) {
        if predictor.canonicalize()? == canonical
            || (predictor.metadata()?.len() == bytes && checksum(predictor)? == digest)
        {
            return Err("SDMFLOW_BIAS_PREDICTOR: 调查强度图层不能作为环境变量或其副本".into());
        }
    }
    let g = &data.grid;
    let mut weights = effort(p, g)?;
    let mut seed = p.pa_seed.unwrap_or(p.seed);
    let mut heap: BinaryHeap<Entry> = BinaryHeap::with_capacity(p.background);
    cells(&mut data.layers, g, |id, x| {
        let row = id / g.width;
        let col = (id % g.width) as usize;
        if col == 0 {
            progress.check()?;
        }
        // Validate effort only on the same valid landscape used for sampling.
        // A known presence is still part of that landscape, even if unavailable.
        if x.iter().any(|v| !v.is_finite()) {
            return Ok(());
        }
        if let Some(m) = &mut mask {
            if m.row(row)?[col].partial_cmp(&0.) != Some(Ordering::Greater) {
                return Ok(());
            }
        }
        let weight = weights.row(row)?[col];
        if weight < 0. {
            return Err(format!(
                "SDMFLOW_BIAS_NEGATIVE: 像元 {id} 的调查强度为 {weight}，需要非负值"
            )
            .into());
        }
        if weight == 0. || !weight.is_finite() || unavailable.contains(&id) {
            return Ok(());
        }
        let key = log_arrival(&mut seed, weight);
        if heap.len() == p.background {
            if heap.peek().is_none_or(|worst| worst.key <= key) {
                return Ok(());
            }
            heap.pop();
        }
        let (lon, lat) = centre(g, id);
        heap.push(Entry {
            key,
            record: Record {
                id,
                source: None,
                x: x.to_vec(),
                y: 0.,
                weight: 1.,
                fold: 0,
                lon,
                lat,
            },
        });
        Ok(())
    })?;
    if heap.len() != p.background {
        return Err(format!(
            "SDMFLOW_BIAS_INSUFFICIENT: 仅有 {} 个有效正权重像元，已请求 {} 个背景点",
            heap.len(),
            p.background
        )
        .into());
    }
    rows.extend(heap.into_iter().map(|e| e.record));
    rows.sort_by_key(|r| (r.source.unwrap_or(usize::MAX), r.id));
    Ok(rows)
}

pub(super) fn audit(dir: &Path, p: &Project, rows: &[Record]) -> Result<()> {
    let Some(path) = &p.bias_layer else {
        return Ok(());
    };
    let grid = Layer::open(p.template.as_deref().unwrap_or(&p.layers[0]))?.grid;
    let mut weights = effort(p, &grid)?;
    let mut file = csv::Writer::from_path(dir.join("bias.csv"))?;
    file.write_record(["pixel_id", "longitude", "latitude", "survey_effort"])?;
    let mut count = 0;
    for row in rows.iter().filter(|r| r.y == 0.) {
        let intensity = weights.row(row.id / grid.width)?[(row.id % grid.width) as usize];
        if !intensity.is_finite() || intensity <= 0. {
            return Err("SDMFLOW_BIAS_CHANGED".into());
        }
        file.serialize((row.id, row.lon, row.lat, intensity))?;
        count += 1;
    }
    file.flush()?;
    let record = json!({
        "method":"weighted_reservoir_exponential_race","rng":"splitmix64_open52",
        "seed":p.pa_seed.unwrap_or(p.seed),"pa":p.pa_column,"replacement":false,
        "source_sha256":checksum(path)?,"resampling":"nearest",
        "requested_background":p.background,"retained_background":count,"selected":"bias.csv",
        "scope":"校准范围内逐像元按调查强度相对权重无放回抽样。排除零值、缺失、掩膜外、无有效环境值、出现点与外部评估点。记录缓冲排除后保留的背景。",
        "interpretation":"仅改变背景抽样分布，不作预测变量或样本权重，也不能证明已经消除调查偏差。"
    });
    fs::write(dir.join("bias.json"), serde_json::to_vec_pretty(&record)?)?;
    Ok(())
}
