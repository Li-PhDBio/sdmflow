//! Companion predictions share one member subset, with units and estimands
//! explicit. The coefficients used by the published model are never rounded.
use super::*;

pub(super) struct Members {
    pub(super) ids: Vec<usize>,
    pub(super) weights: Vec<f64>,
    pub(super) cuts: Vec<f64>,
    calibration: Vec<f64>,
    rounded: Vec<f64>,
    critical: Option<f64>,
    weighted: bool,
}

impl Members {
    pub(super) fn projected(p: &Project, b: &Bundle) -> Result<Self> {
        let weights = b.reference.as_ref().unwrap_or(&b.weights);
        let weighted = !p.factor() && !weights.is_empty();
        let weights = if weighted {
            weights.clone()
        } else {
            vec![1.; b.selected.len()]
        };
        let (calibration, rounded) = b
            .comparison
            .as_ref()
            .map(|v| (v.cuts.clone(), v.rounded.clone()))
            .unwrap_or_default();
        Ok(Self {
            ids: b.selected.clone(),
            weights,
            cuts: b.cuts(p.cutoff),
            calibration,
            rounded,
            weighted,
            critical: ensemble::biomod_critical(b.selected.len(), p.alpha)?,
        })
    }

    pub(super) fn new(p: &Project, b: &Bundle, ids: Vec<usize>, policy: &Value) -> Result<Self> {
        if ids.is_empty() {
            return Err("SDMFLOW_NO_EFFECTIVE_MEMBER".into());
        }
        let coefficients = b.reference.as_ref().unwrap_or(&b.weights);
        let mut weights: Vec<_> = ids
            .iter()
            .map(|&i| coefficients.get(i).copied().unwrap_or(0.))
            .collect();
        let total = weights.iter().sum::<f64>();
        let weighted = policy["weighted_available"]
            .as_bool()
            .unwrap_or(!p.factor())
            && total > 0.;
        if !weighted {
            weights.fill(1.);
        }
        let cuts = ids.iter().map(|&i| b.cutoffs[i]).collect();
        let critical = ensemble::biomod_critical(ids.len(), p.alpha)?;
        let mut calibration = vec![];
        let mut rounded = vec![];
        if let Some(ref comparison) = b.comparison {
            calibration = ids.iter().map(|&i| comparison.cuts[i]).collect();
        }
        if b.comparison.is_some() || policy["reference_vote_status"] == "missing_training_cutoff" {
            // A partially held-out set has a different denominator. Rank only
            // those members when constructing its independent reference column.
            if let Some(comparison) = b.comparison.as_ref().filter(|_| ids.len() == b.fits.len()) {
                rounded = comparison.rounded.clone();
            } else {
                let included: Vec<_> = policy["selection"]
                    .as_array()
                    .ok_or("SDMFLOW_ENSEMBLE_SELECTION")?
                    .iter()
                    .filter(|m| m["included"] == true)
                    .collect();
                if included.len() != b.fits.len() {
                    return Err("SDMFLOW_ENSEMBLE_SELECTION".into());
                }
                let scores: Vec<_> = ids
                    .iter()
                    .map(|&i| included[i]["score"].as_f64().unwrap_or(0.))
                    .collect();
                let eligible: Vec<_> = ids
                    .iter()
                    .map(|&i| included[i]["weight_exclusion"] != "sre_auc")
                    .collect();
                rounded = sdmflow_engine::selection::reference_weights(
                    &scores,
                    &eligible,
                    p.weight_decay,
                )?;
            }
        }
        Ok(Self {
            ids,
            weights,
            cuts,
            calibration,
            rounded,
            critical,
            weighted,
        })
    }
    pub(super) fn coefficient(&self, p: &Project, j: usize) -> Option<f64> {
        match p.ensemble.as_str() {
            "EMwmean" => Some(self.weights[j] / self.weights.iter().sum::<f64>()),
            "EMmean" | "EMca" => Some(1. / self.ids.len() as f64),
            _ => None,
        }
    }
    pub(super) fn score(&self, p: &Project, values: &[f64]) -> Result<f64> {
        archive::verify_values(p, values)?;
        let pred = if p.ensemble == "EMwmean" {
            ensemble::weighted_prediction(values, &self.weights, p.binary())?
        } else {
            p.aggregate(values, &self.weights, &self.cuts)?
        };
        archive::verify_values(p, &[pred])?;
        Ok(pred)
    }
    // The archived raw forecasts and the package's integer-scale internal
    // predictions are distinct. External rows remain at their original scale.
    pub(super) fn reference(&self, p: &Project, values: &[f64], external: bool) -> Option<f64> {
        let mut v = values.to_vec();
        let scale = if external { 1. } else { 1000. };
        if !external {
            for x in &mut v {
                *x = (*x * scale).round_ties_even();
            }
        }
        let n = v.len() as f64;
        let score = match p.ensemble.as_str() {
            "EMmean" => v.iter().sum::<f64>() / n,
            "EMmedian" => {
                v.sort_by(f64::total_cmp);
                evaluation::quantile(&v, 0.5)
            }
            "EMca" if self.calibration.len() == v.len() => {
                let hits = v
                    .iter()
                    .zip(&self.calibration)
                    .filter(|(x, t)| **x / scale >= **t)
                    .count();
                hits as f64 / n * scale
            }
            "EMwmean" if self.rounded.len() == v.len() => {
                v.iter().zip(&self.rounded).map(|(x, w)| x * w).sum::<f64>()
            }
            _ => return None,
        };
        let score = if external {
            score
        } else {
            score.round_ties_even() / scale
        };
        (0.0..=1.0).contains(&score).then_some(score)
    }
    fn diagnostics(&self, p: &Project, values: &[f64]) -> Result<[Option<f64>; 13]> {
        let mut row = [None; 13];
        if p.factor() {
            let classes = values.iter().map(|&v| v as usize).collect::<Vec<_>>();
            let (mode, freq) = ensemble::vote(&classes)?;
            row[7] = Some(mode as f64);
            row[8] = Some(freq);
            return Ok(row);
        }
        let e = ensemble::statistics(values, &self.weights, &self.cuts, self.critical)?;
        let interval = |v: f64| if p.binary() { v.clamp(0., 1.) } else { v };
        row[0] = Some(e.mean);
        row[1] = Some(e.median);
        row[2] = self.weighted.then_some(e.weighted);
        row[3] = p.binary().then_some(e.committee);
        row[4] = e.cv.map(|value| value * 100.);
        row[5] = e.lower.map(interval);
        row[6] = e.upper.map(interval);
        row[9] = e.cv;
        if !self.calibration.is_empty() {
            let hits = values
                .iter()
                .zip(&self.calibration)
                .filter(|(v, t)| v >= t)
                .count();
            row[10] = Some(hits as f64 / values.len() as f64);
        }
        if !self.rounded.is_empty() {
            let estimate = values
                .iter()
                .zip(&self.rounded)
                .map(|(v, w)| v * w)
                .sum::<f64>();
            row[11] = (!p.binary() || (0.0..=1.0).contains(&estimate)).then_some(estimate);
            row[12] = Some(self.rounded.iter().sum());
        }
        Ok(row)
    }
}

pub(super) struct Outputs {
    table: Output,
    rows: usize,
}
impl Outputs {
    pub(super) fn open(dir: &Path) -> Result<Self> {
        let mut table = csv::Writer::from_path(dir.join("ensemble_outputs.csv"))?;
        table.write_record([
            "partition",
            "source_row",
            "pixel_id",
            "response",
            "prediction",
            "n_members",
            "cohort",
            "EMmean",
            "EMmedian",
            "EMwmean",
            "EMca",
            "EMcv",
            "EMciInf",
            "EMciSup",
            "EMmode",
            "EMfreq",
            "cv_ratio",
            "reference_EMca",
            "reference_EMwmean",
            "reference_weight_sum",
        ])?;
        Ok(Self { table, rows: 0 })
    }
    pub(super) fn write(
        &mut self,
        p: &Project,
        members: &Members,
        values: &[f64],
        key: (&str, &str, &str),
        scores: (Option<f64>, f64),
        cohort: Option<usize>,
    ) -> Result<()> {
        let row = members.diagnostics(p, values)?;
        self.table
            .serialize((key, scores, values.len(), cohort, row))?;
        self.rows += 1;
        Ok(())
    }
    pub(super) fn missing(&mut self, source: &str) -> Result<()> {
        self.table
            .serialize((("projection", source, ""), ("", ""), 0, "", [""; 13]))?;
        self.rows += 1;
        Ok(())
    }
    pub(super) fn add_stack(
        &mut self,
        source: &str,
        row: &projection::available::Row,
    ) -> Result<()> {
        self.table.serialize((
            ("projection", source, ""),
            ("", row.primary),
            row.n,
            "",
            row.companion(),
        ))?;
        self.rows += 1;
        Ok(())
    }

    pub(super) fn finish(mut self, p: &Project) -> Result<Value> {
        self.table.flush()?;
        Ok(json!({
            "file":"ensemble_outputs.csv","rows":self.rows,"scope":"positive_weight_members_for_EMwmean_otherwise_all_included",
            "EMcv":"100 * sample_sd / mean","cv_ratio":"sample_sd / mean",
            "interval":{"df":"n_members + 1","alpha":p.alpha,"binary_clipped":p.binary(),"scale":"native_response"},
            "missing":"not_applicable_or_undefined_including_zero_mean_or_fewer_than_two_members_for_spread",
            "EMmode":"lowest_class_on_ties","EMfreq":"modal_count / n_members",
            "reference_EMca":"individual_training_cutoffs",
            "reference_EMwmean":"three_decimal_scores_decay_and_weights_not_renormalized_blank_outside_probability_domain"
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn four() -> Members {
        let cuts = vec![0.1, 0.25, 0.6, 0.75];
        Members {
            ids: vec![0, 1, 2, 3],
            weights: vec![3., 3., 1., 0.],
            cuts: cuts.clone(),
            calibration: cuts,
            rounded: vec![0.429, 0.429, 0.143, 0.],
            critical: ensemble::biomod_critical(4, 0.05).unwrap(),
            weighted: true,
        }
    }
    #[test]
    fn locked_r_dataframe_kernel_values_include_exact_threshold_ties() {
        let m = four();
        let p = Project {
            response: "binary".into(),
            ..Project::default()
        };
        let row = m.diagnostics(&p, &[0.1, 0.25, 0.6, 0.75]).unwrap();
        for (i, value) in [
            (0, 0.425),
            (1, 0.425),
            (3, 1.),
            (4, 70.914279686373),
            (5, 0.0376317115958245),
            (6, 0.812368288404175),
            (10, 1.),
            (11, 0.23595),
            (12, 1.001),
        ] {
            assert!((row[i].unwrap() - value).abs() < 1e-10, "{i}");
        }
        let zero = m.diagnostics(&p, &[0.; 4]).unwrap();
        assert_eq!(zero[4], None);
        assert_eq!((zero[5], zero[6]), (Some(0.), Some(0.)));
        let all = m.diagnostics(&p, &[1.; 4]).unwrap();
        assert_eq!(all[11], None);
        assert_eq!(all[2], Some(1.));
    }
    #[test]
    fn modal_tie_uses_first_level_but_frequency_is_dimensionless() {
        let p = Project {
            response: "multiclass".into(),
            ..Project::default()
        };
        let tied = four().diagnostics(&p, &[1., 0., 0., 1.]).unwrap();
        assert_eq!((tied[7], tied[8]), (Some(0.), Some(0.5)));
        let dominant = four().diagnostics(&p, &[1., 2., 2., 2.]).unwrap();
        assert_eq!((dominant[7], dominant[8]), (Some(2.), Some(0.75)));
    }
}
