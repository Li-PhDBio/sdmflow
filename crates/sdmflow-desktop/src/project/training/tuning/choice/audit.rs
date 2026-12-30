//! Candidate artifacts are research evidence, never projection members.
use super::*;
use std::fs::File;
use std::path::PathBuf;

#[derive(Default)]
pub(super) struct Values {
    pub training_presence: Vec<f64>,
    pub labels: Vec<f64>,
    pub scores: Vec<f64>,
    pub log_presence: Vec<f64>,
    pub log_background: Vec<f64>,
}

pub(super) struct Audit {
    pub folder: String,
    root: PathBuf,
    retain: bool,
    predictions: csv::Writer<File>,
    coefficients: csv::Writer<File>,
}

impl Audit {
    pub fn new(
        work: &Training<'_>,
        inner: &Inner,
        excluded: usize,
        policy: &Policy,
    ) -> Result<Self> {
        let folder = format!("folds/selection/MAXNET/RUN{excluded}");
        let root = work.stage.join(&folder);
        fs::create_dir_all(&root)?;
        let mut predictions = csv::Writer::from_path(root.join("predictions.csv"))?;
        predictions.write_record([
            "candidate",
            "inner_fold",
            "partition",
            "row",
            "source_row",
            "pixel_id",
            "response",
            "score",
            "log_raw",
        ])?;
        let mut coefficients = csv::Writer::from_path(root.join("coefficients.csv"))?;
        coefficients.write_record(["candidate", "term", "coefficient"])?;
        let mut inputs = csv::Writer::from_path(root.join("inputs.csv"))?;
        let mut head = vec![
            "row".to_owned(),
            "source_row".into(),
            "pixel_id".into(),
            "response".into(),
            "inner_fold".into(),
        ];
        head.extend(work.features.iter().map(|v| format!("var_{v}")));
        inputs.write_record(head)?;
        for (i, row) in inner.rows.iter().enumerate() {
            if i % 256 == 0 {
                work.progress.check()?;
            }
            let mut cells = vec![
                (i + 1).to_string(),
                row.source.map(|n| n.to_string()).unwrap_or_default(),
                row.id.to_string(),
                row.y.to_string(),
                row.fold.to_string(),
            ];
            cells.extend(row.x.iter().map(f64::to_string));
            inputs.write_record(cells)?;
        }
        inputs.flush()?;
        Ok(Self {
            folder,
            root,
            retain: policy.retain_candidates,
            predictions,
            coefficients,
        })
    }

    pub fn score(
        &mut self,
        work: &Training<'_>,
        inner: &Inner,
        id: usize,
        fold: usize,
        model: &Fitted,
        value: &Value,
    ) -> Result<Values> {
        let mut rows = Values::default();
        for (i, row) in inner.rows.iter().enumerate() {
            if i % 256 == 0 {
                work.progress.check()?;
            }
            let raw = model.maxnet_log_raw(&row.x)?;
            let pred = model.predict(&row.x);
            if !pred.is_finite() {
                return Err("SDMFLOW_CHOICE_SCORE: 非有限适生性".into());
            }
            let partition = if fold == 0 {
                if row.y == 1. {
                    rows.log_presence.push(raw)
                } else {
                    rows.log_background.push(raw)
                }
                "refit"
            } else if row.fold == fold {
                rows.labels.push(row.y);
                rows.scores.push(pred);
                "validation"
            } else {
                if row.y == 1. {
                    rows.training_presence.push(pred)
                }
                "training"
            };
            self.predictions.serialize((
                id,
                fold,
                partition,
                i + 1,
                row.source,
                row.id,
                row.y,
                pred,
                raw,
            ))?;
        }
        if fold == 0 {
            for (index, beta) in model.maxnet_coefficients()?.iter().enumerate() {
                self.coefficients.serialize((id, index + 1, *beta))?;
            }
        }
        if self.retain {
            let suffix = if fold == 0 {
                "refit".to_string()
            } else {
                format!("inner_{fold}")
            };
            let record = json!({"kind":"candidate_audit","formal_member":false,
                "candidate":id,"inner_fold":fold,"parameters":value,"model":model});
            let dest = self.root.join(format!("trial_{id:03}_{suffix}.json"));
            fs::write(dest, serde_json::to_vec(&record)?)?;
        }
        Ok(rows)
    }

    pub fn finish(mut self, candidates: &[Value], selection: &Value) -> Result<()> {
        self.predictions.flush()?;
        self.coefficients.flush()?;
        let fields = [
            "id",
            "rank",
            "selected",
            "eligible",
            "value",
            "auc",
            "auc_sd",
            "or10",
            "or10_sd",
            "or_mtp",
            "or_mtp_sd",
            "ncoef",
            "presence_n",
            "negative_n",
            "background_n",
            "feature_classes",
            "converged",
            "log_normalizer",
            "log_likelihood",
            "aic",
            "aicc",
            "aicc_status",
            "delta_aicc",
            "aic_weight",
            "exclusion",
            "failed_fold",
            "error",
        ];
        let mut table = csv::Writer::from_path(self.root.join("candidates.csv"))?;
        table.write_record(fields)?;
        for candidate in candidates {
            table.write_record(fields.iter().map(|&name| match &candidate[name] {
                Value::Null => String::new(),
                Value::String(text) if text.starts_with(['=', '+', '-', '@']) => format!("'{text}"),
                Value::String(text) => text.to_owned(),
                x => x.to_string(),
            }))?;
        }
        table.flush()?;
        fs::write(
            self.root.join("selection.json"),
            serde_json::to_vec_pretty(selection)?,
        )?;
        Ok(())
    }
}
