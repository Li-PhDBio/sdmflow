//! One deterministic screening decision per training subset. Reused by preflight, training and exports.
use super::*;
use sdmflow_engine::screen::Selection;

pub(super) fn select(
    p: &Project,
    names: &[String],
    rows: &[Record],
    holdout: usize,
) -> Result<Option<Selection>> {
    let Some(rule) = &p.screen else {
        return Ok(None);
    };
    let training = rows
        .iter()
        .filter(|r| holdout == 0 || r.fold != holdout)
        .map(|r| r.x.as_slice());
    let selection = rule
        .select(names, &p.categorical, training)
        .map_err(|e| format!("{} (fold={holdout})", e))?;
    Ok(Some(selection))
}

pub(super) fn export(
    root: &Path,
    p: &Project,
    names: &[String],
    rows: &[Record],
    k: usize,
    full: bool,
    design: &spatial_cv::Design,
) -> Result<()> {
    let Some(rule) = &p.screen else { return Ok(()) };
    let mut ledger = serde_json::Map::new();
    let mut out = csv::Writer::from_path(root.join("variable_selection.csv"))?;
    out.write_record([
        "run", "n_train", "step", "variable", "decision", "reason", "against", "value",
    ])?;
    for holdout in usize::from(!full)..=k {
        let tag = if holdout == 0 {
            "allRun".into()
        } else {
            format!("RUN{holdout}")
        };
        let training = design.training(rows, holdout).map(|r| r.x.as_slice());
        let s = rule
            .select(names, &p.categorical, training)
            .map_err(|e| format!("{} (fold={holdout})", e))?;
        for (i, d) in s.removed.iter().enumerate() {
            out.serialize((
                &tag,
                s.n_train,
                i + 1,
                &d.variable,
                "removed",
                &d.reason,
                &d.against,
                d.value,
            ))?;
        }
        for name in &s.retained {
            let reason = if p.categorical.contains(name) {
                "categorical"
            } else if rule.protect.contains(name) {
                "protected"
            } else {
                "retained"
            };
            out.serialize((&tag, s.n_train, "", name, "retained", reason, "", ""))?;
        }
        ledger.insert(tag, json!(s));
    }
    out.flush()?;
    ledger.insert("policy".into(), json!(rule));
    ledger.insert(
        "scope".into(),
        json!("unweighted training rows; categorical retained; exact order preserved"),
    );
    fs::write(
        root.join("variable_selection.json"),
        serde_json::to_vec_pretty(&ledger)?,
    )?;
    Ok(())
}
