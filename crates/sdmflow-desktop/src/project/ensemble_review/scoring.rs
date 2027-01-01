//! Separate reference evaluation. A fitted score threshold is learned from
//! common calibration rows only and cannot be inferred from mixed OOF rows.
use super::*;

#[derive(Default)]
pub(super) struct Reference {
    counts: [usize; 3],
    samples: [Pairs; 3],
}
const PARTITIONS: [&str; 3] = ["calibration", "validation", "evaluation"];
const METRICS: [&str; 5] = ["AUCroc", "TSS", "KAPPA", "BOYCE", "MPA"];

impl Reference {
    pub(super) fn append(&mut self, part: &str, y: f64, prediction: Option<f64>) -> Result<()> {
        let i = PARTITIONS
            .iter()
            .position(|&s| s == part)
            .ok_or("SDMFLOW_ENSEMBLE_PARTITION")?;
        self.counts[i] += 1;
        if let Some(v) = prediction {
            self.samples[i].add(y, v);
        }
        Ok(())
    }
    fn reason(&self, index: usize) -> Option<&'static str> {
        let y = &self.samples[index].observed;
        if y.len() != self.counts[index] {
            return Some("invalid_reference_prediction");
        }
        if y.is_empty() {
            return Some(if index == 0 {
                "no_common_calibration"
            } else {
                "empty_partition"
            });
        }
        if !y.contains(&0.) || !y.contains(&1.) {
            return Some("single_class");
        }
        None
    }

    pub(super) fn write(self, dir: &Path, method: &str, progress: &Progress) -> Result<Value> {
        let mut w = csv::Writer::from_path(dir.join("reference_scores.csv"))?;
        w.write_record([
            "partition",
            "n",
            "metric",
            "calibration_cutoff",
            "score",
            "status",
        ])?;
        let problem = self.reason(0);
        let training = &self.samples[0];
        let opt = if problem.is_none() {
            let mut o = evaluation::optimized(&training.observed, &training.predicted, 100)?;
            if let Some(roc) = o.get_mut("AUCroc") {
                roc.cutoff = criterion::roc_cutoff(&training.observed, &training.predicted)?;
            }
            // Package predictions used to estimate MPA are in thousandths.
            // Preserve the subsequent three digits on that original scale.
            let mut pos: Vec<_> = training
                .observed
                .iter()
                .zip(&training.predicted)
                .filter_map(|(&y, &v)| (y == 1.).then_some(v))
                .collect();
            pos.sort_by(f64::total_cmp);
            o.insert(
                "BOYCE".to_string(),
                criterion::boyce(&training.observed, &training.predicted),
            );
            if let Some(m) = o.get_mut("MPA") {
                m.cutoff = Some((evaluation::quantile(&pos, 0.1) * 1e6).round_ties_even() / 1e6);
            }
            o
        } else {
            BTreeMap::new()
        };
        for (i, name) in PARTITIONS.iter().enumerate() {
            let cause = problem.or_else(|| self.reason(i));
            let test = &self.samples[i];
            for key in METRICS {
                progress.check()?;
                let cut = opt.get(key).and_then(|o| o.cutoff);
                let value = match (cause, key, i) {
                    (Some(_), _, _) | (_, "MPA", _) => None,
                    (_, _, 0) => opt.get(key).and_then(|o| o.score),
                    (_, "BOYCE", _) => criterion::boyce(&test.observed, &test.predicted).score,
                    _ if cut.is_none() && !matches!(key, "AUCroc" | "BOYCE") => None,
                    _ => evaluation::binary(&test.observed, &test.predicted, cut.unwrap_or(0.5))?
                        .raw
                        .get(key)
                        .copied()
                        .flatten(),
                };
                let status = cause.unwrap_or(if key == "MPA" {
                    "threshold_only"
                } else if value.is_some() {
                    "ok"
                } else {
                    "undefined_metric"
                });
                let score = value.map(|v| (v * 1000.).round_ties_even() / 1000.);
                w.serialize((name, self.counts[i], key, cut, score, status))?;
            }
        }
        w.flush()?;
        Ok(
            json!({"file":"reference_scores.csv","method":method,"metrics":METRICS,
            "status":if problem.is_some(){"unavailable"}else{"complete"},"reason":problem,
            "calibration_n":self.counts[0],"validation_n":self.counts[1],"evaluation_n":self.counts[2],
            "cutoff_scale":"0_to_1","internal_predictions":"member_then_ensemble_0_to_1000",
            "external_predictions":"unrounded_probability","calibration_source":"common_training_only"}),
        )
    }
}
