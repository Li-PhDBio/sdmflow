//! Compare ENMeval settings inside a single PA and outer calibration set.
//! The caller removes the outer validation rows before passing owned records.
use super::*;
use sdmflow_engine::options::MaxentTuning;
use std::time::{Duration, Instant};

const TIME_LIMIT: Duration = Duration::from_secs(1800);

pub(in crate::project) struct Winner {
    pub id: usize,
    pub fc: String,
    pub rm: f64,
    pub score: f64,
    pub folds: usize,
    pub planned: usize,
    pub candidates: Vec<Value>,
}

fn options(rule: &MaxentTuning, allow_likelihood: bool) -> Options {
    let rank = match rule.metric_eval.as_str() {
        "AICc" => "aicc",
        "auc.diff.avg" => "auc_diff",
        "or.mtp.avg" => "or_mtp",
        "or.10p.avg" => "or_10p",
        _ => "auc_val",
    };
    let mut rm = rule.rm.clone();
    rm.sort_by(f64::total_cmp);
    Options {
        algorithm: rule.algorithm.clone(),
        fc: rule.fc.clone(),
        rm,
        partitions: rule.partitions.clone(),
        kfolds: rule.kfolds,
        orientation: rule.orientation.clone(),
        aggregation: rule.aggregation.clone(),
        rank_by: rank.into(),
        predictions: false,
        mess: false,
        aicc_domain: if allow_likelihood {
            "background"
        } else {
            "none"
        }
        .into(),
        ..Default::default()
    }
}

fn score(c: &Candidate, metric: &str) -> Option<f64> {
    match metric {
        "aicc" => c.aicc,
        "auc_diff" => c.metrics.auc_diff.avg,
        "or_mtp" => c.metrics.or_mtp.avg,
        "or_10p" => c.metrics.or_10p.avg,
        _ => c.metrics.auc_val.avg,
    }
}

fn grid(o: &Options, names: &[String]) -> Result<Vec<Setting>> {
    let mut out = o.candidates(names, &[])?;
    // bm_Tuning's default list is (rm, fc), so R varies rm fastest.
    out.sort_by_key(|s| o.fc.iter().position(|f| Some(f) == s.fc.as_ref()));
    for (i, s) in out.iter_mut().enumerate() {
        s.id = i + 1;
    }
    Ok(out)
}

fn assignment(dir: &Path, rows: &[Record], progress: &Progress) -> Result<()> {
    let mut w = csv::Writer::from_path(dir.join("inner_groups.csv"))?;
    w.write_record([
        "pixel_id",
        "source_row",
        "presence",
        "inner_fold",
        "lon",
        "lat",
    ])?;
    for (i, row) in rows.iter().enumerate() {
        if i % 1024 == 0 {
            progress.check()?;
        }
        w.serialize((row.id, row.source, row.y, row.fold, row.lon, row.lat))?;
    }
    w.flush()?;
    Ok(())
}

fn write_candidates(dir: &Path, candidates: &[Candidate], metric: &str) -> Result<()> {
    let mut w = csv::Writer::from_path(dir.join("candidates.csv"))?;
    w.write_record([
        "id",
        "fc",
        "rm",
        "rank",
        "status",
        "score",
        "auc.train",
        "auc.val.avg",
        "auc.diff.avg",
        "or.mtp.avg",
        "or.10p.avg",
        "AICc",
        "ncoef",
        "error",
        "aicc_note",
    ])?;
    for c in candidates {
        w.serialize((
            c.setting.id,
            &c.setting.fc,
            c.setting.rm,
            c.rank,
            c.status,
            score(c, metric),
            c.auc_train,
            c.metrics.auc_val.avg,
            c.metrics.auc_diff.avg,
            c.metrics.or_mtp.avg,
            c.metrics.or_10p.avg,
            c.aicc,
            c.ncoef,
            c.error.as_deref().map(diagnostics::csv_text),
            &c.aicc_note,
        ))?;
    }
    w.flush()?;
    Ok(())
}

fn write_folds(w: &mut csv::Writer<File>, s: &Setting, result: &Evaluated) -> Result<()> {
    for f in &result.folds {
        let m = f.score.as_ref();
        w.serialize((
            s.id,
            &s.fc,
            s.rm,
            f.fold,
            f.train_n,
            f.test_n,
            f.train_bg,
            f.test_bg,
            m.map(|v| v.auc_train),
            m.map(|v| v.auc_val),
            m.map(|v| v.auc_diff),
            m.map(|v| v.or_mtp),
            m.and_then(|v| v.or_10p),
            f.error.as_deref().map(diagnostics::csv_text),
        ))?;
    }
    Ok(())
}

fn assess(study: &Study<'_>, settings: &[Setting]) -> Result<Vec<Candidate>> {
    let mut ledger = csv::Writer::from_path(study.stage.join("folds.csv"))?;
    ledger.write_record([
        "id",
        "fc",
        "rm",
        "fold",
        "train_presence",
        "test_presence",
        "train_bg",
        "test_bg",
        "auc.train",
        "auc.val",
        "auc.diff",
        "or.mtp",
        "or.10p",
        "error",
    ])?;
    let mut records = Vec::with_capacity(settings.len());
    let started = Instant::now();
    for s in settings {
        study.progress.check()?;
        let label = format!(
            "MAXENT 内层候选 {}/{} · {}",
            s.id,
            settings.len(),
            s.label()
        );
        let evaluated = study.evaluate(s, &study.occurrences, &label);
        study.progress.check()?;
        if started.elapsed() > TIME_LIMIT {
            return Err(
                "SDMFLOW_MAXENT_INNER_TIMEOUT: 该外折候选评估超过 30 分钟，未采用部分结果".into(),
            );
        }
        let result = match evaluated {
            Ok(r) => r,
            Err(e) => {
                records.push(Candidate::failed(s, e.to_string())?);
                continue;
            }
        };
        write_folds(&mut ledger, s, &result)?;
        let mut scored = Candidate::measured(s, &result)?;
        if let Err(e) = scored.likelihood(
            &result.fit,
            &study.occurrences,
            &Value::Null,
            &study.options.aicc_domain,
        ) {
            scored.aicc_note = Some(e.to_string());
        }
        if scored.status == "ok" && score(&scored, &study.options.rank_by).is_none() {
            scored.status = "ineligible";
            scored.error = Some("所选内层指标不可计算".into());
        }
        records.push(scored);
    }
    ledger.flush()?;
    Ok(records)
}

fn budget(o: &Options, rows: usize, folds: usize, candidates: usize) -> Result<usize> {
    let n = candidates * (folds + 1) + 1;
    let limit = if o.algorithm == "maxent.jar" {
        128
    } else {
        512
    };
    if folds > 100 || n > limit || n.saturating_mul(rows) > 50_000_000 {
        return Err(format!("SDMFLOW_MAXENT_INNER_BUDGET: 本外折计划 {n} 次拟合，最多 100 个内折、{limit} 次拟合和 5000 万条累计样本").into());
    }
    Ok(n)
}

pub(in crate::project) fn compare(
    p: &Project,
    rule: &MaxentTuning,
    names: &[String],
    rows: Vec<Record>,
    seed: u64,
    dir: &Path,
    progress: &Progress,
) -> Result<Winner> {
    let o = options(rule, p.bias_layer.is_none());
    let settings = grid(&o, names)?;
    let width = if rule.partitions.starts_with("checkerboard") {
        if p.layers.is_empty() {
            return Err("SDMFLOW_MAXENT_INNER_GRID: 棋盘分区需要真实的栅格像元".into());
        }
        let (grid, _, _) = geography_layers(p)?;
        if rows.iter().any(|r| r.id / grid.width >= grid.height) {
            return Err("SDMFLOW_MAXENT_INNER_CELL".into());
        }
        Some(grid.width)
    } else {
        None
    };
    let mut samples = Samples {
        rows,
        width,
        names: names.to_vec(),
        env_audit: Default::default(),
        external: vec![],
        dropped: vec![],
        excluded_tests: vec![],
    };
    let folds = groups(&mut samples, &o, seed)?;
    let planned = budget(&o, samples.rows.len(), folds.len(), settings.len())?;
    let (occurrences, background): (Vec<_>, Vec<_>) = samples.rows.iter().partition(|r| r.y == 1.);
    let study = Study {
        names,
        options: &o,
        categorical: vec![],
        validation: occurrences.clone(),
        occurrences,
        background,
        folds,
        stage: dir,
        progress,
    };
    study.budget(settings.len())?;
    assignment(dir, &samples.rows, progress)?;
    let mut candidates = assess(&study, &settings)?;
    let (_, id) = scores::rank(&mut candidates, &o);
    write_candidates(dir, &candidates, &o.rank_by)?;
    let chosen = id.and_then(|id| candidates.get(id - 1)).ok_or_else(|| {
        let cause = candidates
            .iter()
            .filter_map(|c| c.error.as_deref())
            .take(3)
            .collect::<Vec<_>>()
            .join(" / ");
        format!("SDMFLOW_MAXENT_INNER_FAILED: 没有完整可用的候选。{cause}")
    })?;
    Ok(Winner {
        id: chosen.setting.id,
        fc: chosen.setting.fc.clone().ok_or("SDMFLOW_ENM_FC")?,
        rm: chosen.setting.rm.ok_or("SDMFLOW_ENM_RM")?,
        score: score(chosen, &o.rank_by).ok_or("SDMFLOW_ENM_SCORE")?,
        folds: study.folds.len(),
        planned,
        candidates: candidates
            .iter()
            .map(serde_json::to_value)
            .collect::<std::result::Result<_, _>>()?,
    })
}
