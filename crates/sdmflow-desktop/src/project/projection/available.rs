//! Opt-in projection from incomplete member scores. A member is omitted only
//! when its prediction is unavailable, never for a malformed value.
use super::*;
type Score = Option<f64>;

#[derive(Default)]
pub(in crate::project) struct Row {
    pub(in crate::project) n: usize,
    pub(in crate::project) primary: Score,
    pub(in crate::project) weighted: Score,
    pub(in crate::project) committee: Score,
    pub(in crate::project) reference_vote: Score,
    pub(in crate::project) reference_weighted: Score,
    retained: Score,
    raw_sum: Score,
    rounded_mass: Score,
    mean: Score,
    median: Score,
    cv: Score,
    lower: Score,
    upper: Score,
    ci_low: Score,
    ci_high: Score,
    mode: Score,
    frequency: Score,
    raw_frequency: Score,
}

impl Row {
    pub(in crate::project) fn companion(&self) -> [Score; 13] {
        [
            self.mean,
            self.median,
            self.weighted,
            self.committee,
            self.cv.map(|v| 100. * v),
            self.ci_low,
            self.ci_high,
            self.mode,
            self.frequency,
            self.cv,
            self.reference_vote,
            self.reference_weighted,
            self.rounded_mass,
        ]
    }
    fn extra(&self, factor: bool) -> Vec<Score> {
        if factor {
            vec![Some(self.n as f64), self.raw_frequency]
        } else {
            vec![Some(self.n as f64), self.retained, self.raw_sum]
        }
    }
}

pub(in crate::project) fn headers(p: &Project, out: &mut Vec<String>) {
    out.push("available_members".into());
    if p.factor() {
        out.push("reference_na_frequency".into());
    } else {
        out.push("available_weight".into());
        out.push("reference_na_weighted".into());
    }
}

pub(in crate::project) fn policy(p: &Project, b: &Bundle, raster: bool) -> Value {
    json!({"enabled":true,"n_selected":b.selected.len(),
        "validity":"finite_member_scores_only","no_positive_weight":"missing_primary_EMwmean",
        "EMwmean":"renormalize_positive_weights_held_by_available_members",
        "available_weight":"sum_of_retained_coefficients_divided_by_full_sum",
        "reference_na_weighted":if raster{"biomod2_SpatRaster_sum_without_na_rm"}else{"biomod2_data_frame_sum_na_rm_no_renormalization"},
        "reference_coefficients":match &b.comparison{
            Some(c) if c.rounded.is_empty()=>"unavailable_after_rounding",
            Some(_)=>"reference_rounded",
            None=>"fitted_weights_normalized_over_all_members",
        },
        "frequency":"mode_count_divided_by_available_count",
        "reference_na_frequency":"mode_count_divided_by_original_count",
        "native_interval":"available_n_minus_1","reference_interval":"full_n_plus_1",
        "response":p.response})
}

pub(in crate::project) fn read_scores(row: &csv::StringRecord, cols: &[usize]) -> Result<Vec<f64>> {
    cols.iter()
        .map(|&i| {
            let s = row.get(i).ok_or("SDMFLOW_STACK_COLUMN")?;
            if s.is_empty() {
                Ok(f64::NAN)
            } else {
                s.parse::<f64>().map_err(Into::into)
            }
        })
        .collect()
}

pub(in crate::project) struct Plan<'a> {
    p: &'a Project,
    b: &'a Bundle,
    cuts: Vec<f64>,
    weights: &'a [f64],
    sum: f64,
    interval: Vec<Option<f64>>,
    reference_ci: Option<f64>,
    values: Vec<f64>,
    thresholds: Vec<f64>,
    uniform: Vec<f64>,
    omit_sre: bool,
}
impl<'a> Plan<'a> {
    pub(in crate::project) fn new(p: &'a Project, b: &'a Bundle) -> Result<Self> {
        let n = b.selected.len();
        let weights = b.reference.as_deref().unwrap_or(&b.weights);
        if n == 0 || (!weights.is_empty() && weights.len() != n) {
            return Err("SDMFLOW_INVALID_ENSEMBLE".into());
        }
        let mut interval = vec![None];
        for k in 1..=n {
            interval.push(ensemble::critical(k, p.alpha)?);
        }
        let metric = p
            .ensemble_rules
            .first()
            .map(|r| r.metric.as_str())
            .or(p.selection_metric.as_deref())
            .unwrap_or("AUCroc");
        let omit_sre = b.comparison.is_some() && matches!(metric, "AUCroc" | "AUCprg");
        Ok(Self {
            p,
            b,
            cuts: b.cuts(p.cutoff),
            weights,
            sum: weights.iter().sum(),
            interval,
            reference_ci: ensemble::biomod_critical(n, p.alpha)?,
            values: Vec::with_capacity(n),
            thresholds: Vec::with_capacity(n),
            uniform: vec![1.; n],
            omit_sre,
        })
    }

    pub(in crate::project) fn evaluate(&mut self, input: &[f64], raster: bool) -> Result<Row> {
        if input.len() != self.b.names.len() {
            return Err("SDMFLOW_PROJECTION_LAYER_COUNT".into());
        }
        for &v in input.iter().filter(|v| v.is_finite()) {
            archive::verify_values(self.p, &[v])?;
            super::check_stack(self.p, self.b, &[v])?;
        }
        self.values.clear();
        self.thresholds.clear();
        let aux = self.b.comparison.as_ref();
        let rounded = aux.map(|v| v.rounded.as_slice()).unwrap_or(&[]);
        let (mut mass, mut native, mut reference, mut rmass, mut votes) = (0., 0., 0., 0., 0usize);
        let mut missing_for_reference = false;
        for (j, &slot) in self.b.selected.iter().enumerate() {
            let v = input[slot];
            if !v.is_finite() {
                // AUC-based reference weighting excludes SRE before NA handling.
                if !self.omit_sre || !self.b.names[slot].ends_with("_SRE") {
                    missing_for_reference = true;
                }
                continue;
            }
            self.values.push(v);
            self.thresholds.push(self.cuts[j]);
            if let Some(&w) = self.weights.get(j) {
                mass += w;
                native += w * v;
            }
            if let Some(&w) = rounded.get(j) {
                rmass += w;
                reference += w * v;
            }
            if aux.is_some_and(|c| v >= c.cuts[j]) {
                votes += 1;
            }
        }
        let n = self.values.len();
        let mut out = Row {
            n,
            ..Row::default()
        };
        if self.p.factor() {
            if n != 0 {
                let votes = self.values.iter().map(|v| *v as usize).collect::<Vec<_>>();
                let (class, freq) = ensemble::vote(&votes)?;
                out.primary = Some(class as f64);
                out.mode = out.primary;
                out.frequency = Some(freq);
                out.raw_frequency = Some((freq * n as f64).round() / self.b.selected.len() as f64);
            }
            return Ok(out);
        }
        if self.sum > 0. {
            out.retained = Some((mass / self.sum).clamp(0., 1.));
            if (!raster || !missing_for_reference) && (aux.is_none() || !rounded.is_empty()) {
                let value = if rounded.is_empty() {
                    native / self.sum
                } else {
                    reference
                };
                out.raw_sum = Some(value);
                if !rounded.is_empty() && (!self.p.binary() || (0.0..=1.0).contains(&value)) {
                    out.reference_weighted = Some(value);
                }
            }
            if mass > 0. {
                let w = native / mass;
                out.weighted = Some(if self.p.binary() { w.clamp(0., 1.) } else { w });
            }
        }
        if !rounded.is_empty() {
            out.rounded_mass = Some(rmass);
        }
        if n == 0 {
            return Ok(out);
        }
        let stats = ensemble::statistics(
            &self.values,
            &self.uniform[..n],
            &self.thresholds,
            self.interval[n],
        )?;
        out.primary = if self.p.ensemble == "EMwmean" {
            out.weighted
        } else {
            stats.pick(&self.p.ensemble)
        };
        out.mean = Some(stats.mean);
        out.median = Some(stats.median);
        out.cv = stats.cv;
        out.lower = stats.lower;
        out.upper = stats.upper;
        out.committee = self.p.binary().then_some(stats.committee);
        if aux.is_some() {
            out.reference_vote = Some(votes as f64 / n as f64);
        }
        if n > 1 {
            let var = self
                .values
                .iter()
                .map(|v| (v - stats.mean).powi(2))
                .sum::<f64>()
                / (n - 1) as f64;
            let delta = var.sqrt() * self.reference_ci.ok_or("SDMFLOW_INVALID_CRITICAL_VALUE")?;
            let limit = |v: f64| if self.p.binary() { v.clamp(0., 1.) } else { v };
            out.ci_low = Some(limit(stats.mean - delta));
            out.ci_high = Some(limit(stats.mean + delta));
        }
        if let Some(v) = out.primary {
            archive::verify_values(self.p, &[v])?;
        }
        Ok(out)
    }

    pub(in crate::project) fn table(&mut self, input: &[f64]) -> Result<Vec<String>> {
        let row = self.evaluate(input, false)?;
        let mut values = input
            .iter()
            .map(|&v| v.is_finite().then_some(v))
            .collect::<Vec<_>>();
        values.push(row.primary);
        if self.p.binary() {
            values.push(
                row.primary
                    .map(|x| evaluation::threshold(x, self.p.cutoff, false)),
            );
            values.push(
                row.primary
                    .map(|x| evaluation::threshold(x, self.p.cutoff, true)),
            );
        }
        if self.p.factor() {
            values.push(row.frequency);
        }
        values.extend(row.extra(self.p.factor()));
        Ok(values
            .into_iter()
            .map(|v| v.map(|x| x.to_string()).unwrap_or_default())
            .collect())
    }

    pub(in crate::project) fn grid(
        &mut self,
        input: &[f64],
        column: usize,
        rows: &mut [Vec<f32>],
        valid: &mut [u64],
    ) -> Result<Score> {
        let row = self.evaluate(input, true)?;
        let mut i = 0;
        let mut put = |x: Score| -> Result<()> {
            let band = rows.get_mut(i).ok_or("SDMFLOW_STACK_LAYOUT")?;
            if let Some(x) = x {
                if !(x as f32).is_finite() {
                    return Err("SDMFLOW_NONFINITE_PROJECTION".into());
                }
                band[column] = x as f32;
            }
            i += 1;
            Ok(())
        };
        for (j, &v) in input.iter().enumerate() {
            if v.is_finite() {
                valid[j] += 1;
            }
            put(v.is_finite().then_some(v))?;
        }
        if self.p.factor() {
            put(row.mode)?;
            put(row.frequency)?;
            put(row.primary)?;
        } else {
            put(row.mean)?;
            put(row.median)?;
            put(row.weighted)?;
            if self.p.binary() {
                put(row.committee)?;
            }
            put(row.cv)?;
            put(row.lower)?;
            put(row.upper)?;
            put(row.primary)?;
        }
        if self.p.binary() {
            let probability = row.primary.map(|v| f64::from(v as f32));
            put(probability.map(|v| evaluation::threshold(v, self.p.cutoff, false)))?;
            put(probability.map(|v| evaluation::threshold(v, self.p.cutoff, true)))?;
            // The SpatRaster method rounds exact positive half-ties up.
            // Its data.frame companion keeps the unrounded probability.
            put(row.ci_low.map(f64::round))?;
            put(row.ci_high.map(f64::round))?;
            put(row.cv.map(|v| v * 100.))?;
            if self.b.comparison.is_some() {
                put(row.reference_weighted)?;
                put(row.reference_vote)?;
            }
            if input.len() <= 24 {
                for (j, &v) in input.iter().enumerate() {
                    let cut = self.b.cutoffs.get(j).copied().unwrap_or(self.p.cutoff);
                    let x = v.is_finite().then_some(f64::from(v as f32));
                    put(x.map(|s| evaluation::threshold(s, cut, false)))?;
                    put(x.map(|s| evaluation::threshold(s, cut, true)))?;
                }
            }
        }
        put(Some(row.n as f64))?;
        if self.p.factor() {
            put(row.raw_frequency)?;
        } else {
            put(row.retained)?;
            put(row.raw_sum)?;
        }
        if i != rows.len() {
            return Err("SDMFLOW_STACK_LAYOUT".into());
        }
        Ok(row.primary)
    }
}
