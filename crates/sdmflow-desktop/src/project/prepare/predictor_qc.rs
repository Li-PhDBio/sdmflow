//! Serialize training-only statistics in original predictor order.
use super::*;
use sdmflow_engine::predictors::FoldPredictors;

pub(super) fn write(
    folder: &Path,
    name: &str,
    p: &Project,
    data: &PreparedData,
    progress: &Progress,
) -> Result<()> {
    let categorical: Vec<_> = data
        .names
        .iter()
        .map(|v| p.categorical.contains(v))
        .collect();
    let mut qc = FoldPredictors::new(&categorical, data.k)?;
    if !data.design.buffered() {
        for (i, row) in data.rows.iter().enumerate() {
            if i % 256 == 0 {
                progress.check()?
            }
            qc.observe(row.fold, &row.x)?;
        }
    }

    let mut summary = csv::Writer::from_path(folder.join("predictor_summary.csv"))?;
    summary.write_record([
        "job", "pa", "cv", "fold", "n_train", "variable", "type", "mean", "sd", "min", "max",
        "vif", "status",
    ])?;
    let mut pairs = csv::Writer::from_path(folder.join("predictor_correlations.csv"))?;
    pairs.write_record([
        "job",
        "pa",
        "cv",
        "fold",
        "n_train",
        "variable_x",
        "variable_y",
        "pearson",
        "status",
    ])?;

    let names: Vec<_> = data
        .names
        .iter()
        .map(|s| diagnostics::csv_text(s))
        .collect();
    for fold in 1..=data.k {
        progress.check()?;
        let d = if data.design.buffered() {
            let mut local = FoldPredictors::new(&categorical, 1)?;
            for (i, row) in data.design.training(&data.rows, fold).enumerate() {
                if i % 256 == 0 {
                    progress.check()?;
                }
                local.observe(0, &row.x)?;
            }
            local.training(1)?
        } else {
            qc.training(fold)?
        };
        for (i, v) in d.variables.iter().enumerate() {
            let kind = if categorical[i] {
                "categorical"
            } else {
                "continuous"
            };
            summary.serialize((
                name,
                p.pa_column,
                p.cv_column,
                fold,
                d.n_train,
                &names[i],
                kind,
                v.mean,
                v.sd,
                v.min,
                v.max,
                v.vif,
                v.status,
            ))?;
        }
        for pair in d.pairs {
            pairs.serialize((
                name,
                p.pa_column,
                p.cv_column,
                fold,
                d.n_train,
                &names[pair.x],
                &names[pair.y],
                pair.pearson,
                pair.status,
            ))?;
        }
    }
    summary.flush()?;
    pairs.flush()?;
    Ok(())
}
