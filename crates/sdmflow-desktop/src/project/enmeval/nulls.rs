//! Refit selected settings under the ENMnulls sampling design. The empirical
//! validation occurrences stay fixed while only the training occurrences change.
use super::*;
use sdmflow_engine::enm_partition::NullSampler;

struct Draws {
    rng: NullSampler,
    pools: Vec<Vec<usize>>,
    counts: Vec<usize>,
    method: &'static str,
}
impl Draws {
    fn new(study: &Study, seed: u64) -> Self {
        let method = match study.options.partitions.as_str() {
            "none" | "testing" => "unpartitioned",
            "randomkfold" | "jackknife" => "nonspatial",
            "user" if study.background.iter().all(|r| r.fold == 0) => "nonspatial",
            _ => "spatial",
        };
        let k = if method == "unpartitioned" {
            0
        } else {
            study.folds.len()
        };
        let mut pools = vec![Vec::new(); k + 1];
        let mut counts = vec![0; k + 1];
        for r in &study.occurrences {
            counts[r.fold] += 1
        }
        for (i, r) in study
            .occurrences
            .iter()
            .chain(&study.background)
            .enumerate()
        {
            pools[if method == "spatial" { r.fold } else { 0 }].push(i);
        }
        Self {
            rng: NullSampler::new(seed),
            pools,
            counts,
            method,
        }
    }
    fn draw(&mut self, study: &Study) -> Result<Vec<Record>> {
        let mut out = Vec::with_capacity(study.occurrences.len());
        for (group, &n) in self.counts.iter().enumerate() {
            if n == 0 {
                continue;
            }
            let pool = &self.pools[if self.method == "spatial" { group } else { 0 }];
            for index in self.rng.select(pool, n)? {
                let row = if index < study.occurrences.len() {
                    study.occurrences[index]
                } else {
                    study.background[index - study.occurrences.len()]
                };
                let mut r = row.clone();
                r.y = 1.;
                r.fold = group;
                out.push(r);
            }
        }
        if study.options.partitions == "randomkfold" {
            let new = self.rng.random_groups(out.len(), study.options.kfolds)?;
            for (r, g) in out.iter_mut().zip(new) {
                r.fold = g
            }
        }
        Ok(out)
    }
}

fn empty(n: usize) -> stats::Summary {
    stats::Summary {
        n,
        valid: 0,
        avg: None,
        sd: None,
    }
}

pub(super) fn run(
    study: &Study,
    models: &[Candidate],
    best: Option<usize>,
    seed: u64,
) -> Result<Value> {
    let o = study.options;
    if o.null_iterations == 0 {
        return Ok(Value::Null);
    }
    let Some(id) = o.null_candidate.or(best) else {
        return Ok(
            json!({"status":"no_valid_candidate","completed":0,"iterations":o.null_iterations}),
        );
    };
    let candidate = models.get(id - 1).ok_or("SDMFLOW_ENM_NULL_CANDIDATE")?;
    if candidate.status != "ok" {
        return Ok(
            json!({"status":"incomplete_candidate","candidate":id,"completed":0,"iterations":o.null_iterations}),
        );
    }
    let mut sampler = Draws::new(study, seed);
    let mut rows = csv::Writer::from_path(study.stage.join("null_iterations.csv"))?;
    rows.write_record([
        "iteration",
        "id",
        "auc.train",
        "cbi.train",
        "auc.val.avg",
        "auc.val.sd",
        "auc.diff.avg",
        "auc.diff.sd",
        "or.mtp.avg",
        "or.mtp.sd",
        "or.10p.avg",
        "or.10p.sd",
        "cbi.val.avg",
        "cbi.val.sd",
        "status",
        "error",
    ])?;
    let mut parts = csv::Writer::from_path(study.stage.join("null_partitions.csv"))?;
    parts.write_record([
        "iter", "id", "fold", "auc.val", "auc.diff", "cbi.val", "or.mtp", "or.10p", "status",
        "error",
    ])?;
    let mut targets = BTreeMap::new();
    let mut auc = Vec::new();
    let mut cbi = Vec::new();
    let mut complete = 0;
    let mut by_fold: BTreeMap<&str, Vec<stats::Summary>> = BTreeMap::new();
    for i in 1..=o.null_iterations {
        study.progress.check()?;
        let simulated = sampler.draw(study)?;
        let refs = simulated.iter().collect::<Vec<_>>();
        let label = format!("零模型 {i}/{}", o.null_iterations);
        let mut line = vec![i.to_string(), id.to_string()];
        let (train, metrics, note) = match study.evaluate(&candidate.setting, &refs, &label) {
            Ok(value) => {
                for fold in &value.folds {
                    let m = fold.score.as_ref();
                    parts.serialize((
                        i,
                        id,
                        fold.fold,
                        m.map(|v| v.auc_val),
                        m.map(|v| v.auc_diff),
                        m.and_then(|v| v.cbi_val),
                        m.map(|v| v.or_mtp),
                        m.and_then(|v| v.or_10p),
                        if m.is_some() { "ok" } else { "failed" },
                        &fold.error,
                    ))?;
                }
                let e = value.folds.iter().find_map(|v| v.error.clone());
                (Some(value.train), Some(value.metrics), e)
            }
            Err(e) => {
                study.progress.check()?;
                (None, None, Some(e.to_string()))
            }
        };
        if note.is_none() {
            complete += 1
        }
        let a = train.as_ref().map(|v| v.auc_train);
        let b = train.as_ref().and_then(|v| v.cbi_train);
        auc.push(a);
        cbi.push(b);
        line.extend([export::cell(a), export::cell(b)]);
        for (j, (name, _)) in candidate.metrics.items().into_iter().enumerate() {
            let v = metrics
                .as_ref()
                .map(|m| *m.items()[j].1)
                .unwrap_or_else(|| empty(study.folds.len()));
            line.extend([export::cell(v.avg), export::cell(v.sd)]);
            by_fold.entry(name).or_default().push(v);
        }
        line.push(if note.is_some() { "failed" } else { "ok" }.into());
        line.push(note.unwrap_or_default());
        rows.write_record(line)?;
    }
    rows.flush()?;
    parts.flush()?;
    for (key, observed, simulated) in [
        ("auc.train", candidate.auc_train, auc),
        ("cbi.train", candidate.cbi_train, cbi),
    ] {
        if let Some(v) = observed {
            targets.insert(key, stats::null_test(key, v, &simulated)?);
        }
    }
    for (key, metric) in candidate.metrics.items() {
        let Some(v) = metric.avg else { continue };
        let null = if study.folds.len() > 1 {
            stats::null_folds(key, v, &by_fold[key])?
        } else {
            stats::null_test(
                key,
                v,
                &by_fold[key].iter().map(|s| s.avg).collect::<Vec<_>>(),
            )?
        };
        targets.insert(key, null);
    }
    let report = json!({"candidate":id,"iterations":o.null_iterations,"completed":complete,
        "status":if complete==o.null_iterations{"ok"}else{"partial"},"seed":seed,
        "sampling":sampler.method,"validation":"empirical","metrics":targets});
    write_json(study.stage, "nulls.json", &report)?;
    Ok(report)
}
