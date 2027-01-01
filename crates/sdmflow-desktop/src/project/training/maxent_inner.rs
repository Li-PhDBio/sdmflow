//! MAXENT candidate selection is never cached: the inner assignments and
//! per-candidate fold scores belong to this specific outer calibration set.
use super::*;
use sdmflow_engine::options::MaxentTuning;

const NAME: &str = "MAXENT";

fn assign_user(p: &Project, rows: &mut [Record], key: &str, progress: &Progress) -> Result<()> {
    let mut csv = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_path(&p.observations)?;
    let mut columns = csv
        .headers()?
        .iter()
        .enumerate()
        .filter(|(_, v)| v.eq_ignore_ascii_case(key));
    let index = columns
        .next()
        .ok_or("SDMFLOW_MAXENT_INNER_GROUP: 未找到内层组号列")?
        .0;
    if columns.next().is_some() {
        return Err("SDMFLOW_MAXENT_INNER_GROUP: 内层组号列重复".into());
    }
    let mut targets = BTreeMap::new();
    for (i, row) in rows.iter_mut().enumerate() {
        row.fold = 0;
        if let Some(source) = row.source {
            if targets.insert(source, i).is_some() {
                return Err("SDMFLOW_MAXENT_INNER_IDENTITY".into());
            }
        } else if row.y == 1. {
            return Err("SDMFLOW_MAXENT_INNER_GROUP: 存在记录缺少原始行号".into());
        }
    }
    for (i, line) in csv.records().enumerate() {
        if i % 512 == 0 {
            progress.check()?;
        }
        let Some(j) = targets.remove(&(i + 2)) else {
            continue;
        };
        let group = line?[index]
            .parse::<usize>()
            .map_err(|_| format!("SDMFLOW_MAXENT_INNER_GROUP: 第 {} 行组号无效", i + 2))?;
        if group > 100 || group == 0 && rows[j].y == 1. {
            return Err(format!(
                "SDMFLOW_MAXENT_INNER_GROUP: 第 {} 行组号须为 1..100，仅共享背景可为 0",
                i + 2
            )
            .into());
        }
        rows[j].fold = group;
    }
    if !targets.is_empty() {
        return Err("SDMFLOW_MAXENT_INNER_IDENTITY".into());
    }
    Ok(())
}

pub(super) fn choose(
    work: &Training<'_>,
    p: &Project,
    fold: usize,
    rule: &MaxentTuning,
) -> Result<archive::Fold> {
    work.progress.check()?;
    // Project validation owns the option and column checks. Verify the pinned
    // Java installation before an expensive grid, including maxnet search.
    crate::maxent_runner::component().map_err(|e| format!("SDMFLOW_MAXENT_INNER_RUNTIME: {e}"))?;
    // The caller has already excluded this fold's buffer. Discard the outer
    // validation rows before creating inner groups or computing any statistics.
    let mut inner: Vec<_> = work
        .rows
        .iter()
        .filter(|r| fold == 0 || r.fold != fold)
        .cloned()
        .collect();
    if let Some(name) = rule.group_column.as_deref() {
        assign_user(p, &mut inner, name, work.progress)?;
    }
    let dir_name = format!("maxent_tuning/RUN{fold}");
    let dir = work.stage.join(&dir_name);
    fs::create_dir_all(&dir)?;
    let seed = p.seed.wrapping_add(fold as u64);
    let winner = enmeval::inner::compare(p, rule, work.features, inner, seed, &dir, work.progress)?;
    let mut config = p.clone();
    config.parameters.maxent_penalty = winner.rm;
    config.parameters.maxent_tuning = None;
    let data = train(&config, work.features, work.rows, fold)?;
    let xy = work
        .rows
        .iter()
        .filter(|r| fold == 0 || r.fold != fold)
        .map(|r| (r.lon, r.lat))
        .collect::<Vec<_>>();
    let fitted = crate::maxent_runner::train_selected(
        &data,
        &xy,
        &dir,
        work.progress,
        &winner.fc,
        &config.parameters,
    )?;
    let model = config.postfit(NAME, Fitted::Maxent(fitted), &data)?;
    let flags = json!({"linear":winner.fc.contains('L'),"quadratic":winner.fc.contains('Q'),
        "hinge":winner.fc.contains('H'),"product":winner.fc.contains('P'),"threshold":winner.fc.contains('T'),
        "autofeature":false,"betamultiplier":winner.rm,"fc":winner.fc,"addsamplestobackground":true,"maximumiterations":config.parameters.maxent_iterations});
    let mut actual = settings::snapshot(&config, NAME);
    actual["strategy"] = json!("maxent_inner_enmeval");
    actual["maxent_features"] = flags.clone();
    let selection = json!({
        "holdout":fold,"pa":p.pa_column,"cv_repetition":p.cv_column,"scope":"outer_training_only",
        "n_train":data.n_samples(),"predictors":work.features,"partitions":rule.partitions,"inner_folds":winner.folds,
        "seed":seed,"algorithm":rule.algorithm,"refit":"maxent.jar","validation_bg":"full","do_clamp":true,
        "abs_auc_diff":true,"aicc_domain":if p.bias_layer.is_none(){"background"}else{"none"},
        "metric":rule.metric_eval,"direction":if rule.metric_eval=="auc.val.avg"{"maximize"}else{"minimize"},
        "winner_id":winner.id,"fc":winner.fc,"rm":winner.rm,"score":winner.score,
        "candidate_order":"ascending_rm_within_fc","ties":"first","refit_options":flags,
        "fit_budget":winner.planned,"cache":"recompute_for_audit","directory":dir_name,
        "candidate_budget_seconds":1800,"predictor_scope":"environment_only", "output":"cloglog",
        "files":["inner_groups.csv","candidates.csv","folds.csv"],
        "scope_note":"按本外折训练集在内层选模。仅环境变量进入预测器。外折验证、缓冲排除与独立评估均不参与。"
    });
    fs::write(
        dir.join("selection.json"),
        serde_json::to_vec_pretty(&selection)?,
    )?;
    let record = json!({"holdout":fold,"n_train":data.n_samples(),"folds":winner.folds,"metric":rule.metric_eval,
        "chosen":winner.rm,"chosen_fc":winner.fc,"effective_settings":actual,"selection":selection,
        "candidates":winner.candidates});
    work.progress.check()?;
    Ok(archive::Fold {
        model,
        tuning: Some(record),
    })
}
