use super::*;

#[derive(Clone, Debug, Serialize)]
pub(super) struct Metrics {
    pub auc_val: stats::Summary,
    pub auc_diff: stats::Summary,
    pub or_mtp: stats::Summary,
    pub or_10p: stats::Summary,
    pub cbi_val: stats::Summary,
}
impl Metrics {
    pub fn from_folds(folds: &[Validation], jackknife: bool) -> Result<Self> {
        let summarize = |value: fn(&stats::Fold) -> Option<f64>| -> Result<stats::Summary> {
            if folds.is_empty() {
                return Ok(stats::Summary {
                    n: 0,
                    valid: 0,
                    avg: None,
                    sd: None,
                });
            }
            let values = folds
                .iter()
                .map(|v| v.score.as_ref().and_then(value))
                .collect::<Vec<_>>();
            Ok(stats::summary(&values, jackknife)?)
        };
        Ok(Self {
            auc_val: summarize(|m| Some(m.auc_val))?,
            auc_diff: summarize(|m| Some(m.auc_diff))?,
            or_mtp: summarize(|m| Some(m.or_mtp))?,
            or_10p: summarize(|m| m.or_10p)?,
            cbi_val: summarize(|m| m.cbi_val)?,
        })
    }
    pub fn items(&self) -> [(&'static str, &stats::Summary); 5] {
        [
            ("auc.val", &self.auc_val),
            ("auc.diff", &self.auc_diff),
            ("or.mtp", &self.or_mtp),
            ("or.10p", &self.or_10p),
            ("cbi.val", &self.cbi_val),
        ]
    }
}
#[derive(Serialize)]
pub(super) struct Candidate {
    #[serde(flatten)]
    pub setting: Setting,
    pub rank: Option<usize>,
    pub status: &'static str,
    pub error: Option<String>,
    pub auc_train: Option<f64>,
    pub cbi_train: Option<f64>,
    pub cbi_note: Option<String>,
    #[serde(flatten)]
    pub metrics: Metrics,
    pub ncoef: Option<usize>,
    pub log_likelihood: Option<f64>,
    pub aicc: Option<f64>,
    pub aicc_note: Option<String>,
    pub delta_aicc: Option<f64>,
    pub weight: Option<f64>,
}
pub(super) struct Validation {
    pub fold: usize,
    pub train_n: usize,
    pub test_n: usize,
    pub train_bg: usize,
    pub test_bg: usize,
    pub score: Option<stats::Fold>,
    pub held: Vec<f64>,
    pub error: Option<String>,
}
pub(super) struct Evaluated {
    pub fit: Fit,
    pub train: stats::Train,
    pub metrics: Metrics,
    pub folds: Vec<Validation>,
}

fn predict(fit: &Fit, rows: &[&Record], progress: &Progress) -> Result<Vec<f64>> {
    rows.iter()
        .enumerate()
        .map(|(i, r)| {
            if i % 1024 == 0 {
                progress.check()?
            }
            fit.predict(&r.x)
        })
        .collect()
}

impl<'a> Study<'a> {
    pub fn held(&self, group: usize) -> Vec<&'a Record> {
        self.validation
            .iter()
            .copied()
            .filter(|r| r.fold == group)
            .collect()
    }
    fn fold(&self, s: &Setting, full: &Fit, occ: &[&Record], group: usize) -> Result<Validation> {
        let keep = |r: &&Record| group == 0 || r.fold != group;
        let train = occ.iter().copied().filter(keep).collect::<Vec<_>>();
        let bg = self
            .background
            .iter()
            .copied()
            .filter(keep)
            .collect::<Vec<_>>();
        let held = self.held(group);
        let shared = self.options.validation_bg == "full";
        let n_val_bg = if shared {
            self.background.len()
        } else {
            self.background.len() - bg.len()
        };
        let mut v = Validation {
            fold: group,
            train_n: train.len(),
            test_n: held.len(),
            train_bg: bg.len(),
            test_bg: n_val_bg,
            score: None,
            held: vec![],
            error: None,
        };
        let fitted;
        let fit = if group == 0 {
            full
        } else {
            fitted = match self.fit(s, &train, &bg) {
                Ok(model) => model,
                Err(e) => {
                    self.progress.check()?;
                    v.error = Some(e.to_string());
                    return Ok(v);
                }
            };
            &fitted
        };
        let tr = predict(fit, &train, self.progress)?;
        let predicted = predict(fit, &held, self.progress)?;
        let first = if shared {
            predict(fit, &self.background, self.progress)?
        } else {
            predict(fit, &bg, self.progress)?
        };
        // Keep all validation-background rows, including the final n held presences'
        // worth of rows lost by the 2.0.6 clamping slice.
        let second;
        let test_bg = if shared {
            &first
        } else {
            let held_bg = self
                .background
                .iter()
                .copied()
                .filter(|r| r.fold == group)
                .collect::<Vec<_>>();
            second = predict(fit, &held_bg, self.progress)?;
            &second
        };
        v.score = Some(stats::fold(
            &tr,
            &predicted,
            &first,
            test_bg,
            self.options.abs_auc_diff,
            self.options.partitions == "jackknife",
        )?);
        v.held = predicted;
        Ok(v)
    }
    pub fn evaluate(&self, s: &Setting, occ: &[&Record], label: &str) -> Result<Evaluated> {
        self.progress
            .step(format!("ENMeval · {label} · 全量拟合"))?;
        let fit = self.fit(s, occ, &self.background)?;
        let train = stats::train(
            &predict(&fit, occ, self.progress)?,
            &predict(&fit, &self.background, self.progress)?,
        )?;
        let mut folds = Vec::with_capacity(self.folds.len());
        for (i, &group) in self.folds.iter().enumerate() {
            self.progress.step(format!(
                "ENMeval · {label} · 验证 {}/{}",
                i + 1,
                self.folds.len()
            ))?;
            let v = self.fold(s, &fit, occ, group)?;
            folds.push(v);
        }
        let metrics = Metrics::from_folds(&folds, self.options.partitions == "jackknife")?;
        Ok(Evaluated {
            fit,
            train,
            metrics,
            folds,
        })
    }
}

impl Candidate {
    pub fn failed(s: &Setting, e: String) -> Result<Self> {
        Ok(Self {
            setting: s.clone(),
            rank: None,
            status: "failed",
            error: Some(e),
            auc_train: None,
            cbi_train: None,
            cbi_note: None,
            ncoef: None,
            log_likelihood: None,
            aicc: None,
            aicc_note: None,
            delta_aicc: None,
            weight: None,
            metrics: Metrics::from_folds(&[], false)?,
        })
    }
    pub fn measured(s: &Setting, r: &Evaluated) -> Result<Self> {
        let issue = r.folds.iter().find_map(|v| v.error.clone());
        let mut out = Self::failed(s, String::new())?;
        out.status = if issue.is_some() { "partial" } else { "ok" };
        out.error = issue;
        out.auc_train = Some(r.train.auc_train);
        out.cbi_train = r.train.cbi_train;
        out.cbi_note = r.train.cbi_note.clone();
        out.metrics = r.metrics.clone();
        out.ncoef = Some(r.fit.ncoef());
        Ok(out)
    }

    pub fn likelihood(
        &mut self,
        model: &Fit,
        occ: &[&Record],
        normalizer: &Value,
        domain: &str,
    ) -> Result<()> {
        if domain == "none" {
            return Ok(());
        }
        // Tabular ENMeval passes the model's already-normalized raw likelihood
        // through unchanged. Only the complete raster domain is re-normalized.
        let correction = if domain == "raster" {
            normalizer["log_sum_exp"]
                .as_f64()
                .ok_or("SDMFLOW_ENM_NORMALIZER")?
        } else {
            0.
        };
        let mut ll = 0.;
        for r in occ {
            let Some(log) = model.log_density(&r.x)? else {
                return Ok(());
            };
            ll += log - correction;
        }
        if !ll.is_finite() {
            return Err("SDMFLOW_ENM_LOGLIK".into());
        }
        self.log_likelihood = Some(ll);
        let k = model.ncoef();
        if occ.len() <= k + 1 {
            self.aicc_note = Some("样本量须大于非零系数个数加一".into());
            return Ok(());
        }
        let k = k as f64;
        let aicc = 2. * k - 2. * ll + 2. * k * (k + 1.) / (occ.len() as f64 - k - 1.);
        if aicc.is_finite() {
            self.aicc = Some(aicc)
        }
        Ok(())
    }
    fn value(&self, rank: &str) -> Option<f64> {
        match rank {
            "aicc" => self.aicc,
            "auc_train" => self.auc_train.map(|x| -x),
            "auc_val" => self.metrics.auc_val.avg.map(|x| -x),
            "cbi_val" => self.metrics.cbi_val.avg.map(|x| -x),
            "auc_diff" => self.metrics.auc_diff.avg,
            "or_mtp" => self.metrics.or_mtp.avg,
            "or_10p" => self.metrics.or_10p.avg,
            _ => None,
        }
    }
}

pub(super) fn rank<'a>(rows: &mut [Candidate], o: &'a Options) -> (&'a str, Option<usize>) {
    let best = rows.iter().filter_map(|r| r.aicc).min_by(f64::total_cmp);
    if let Some(min) = best {
        let total = rows
            .iter()
            .filter_map(|r| r.aicc)
            .map(|a| (-0.5 * (a - min)).exp())
            .sum::<f64>();
        for row in rows.iter_mut() {
            row.delta_aicc = row.aicc.map(|a| a - min);
            row.weight = row.delta_aicc.map(|a| (-0.5 * a).exp() / total);
        }
    }
    let by = match o.rank_by.as_str() {
        "auto" if rows.iter().any(|r| r.status == "ok" && r.aicc.is_some()) => "aicc",
        "auto" if o.partitions == "none" => "auc_train",
        "auto" => "auc_val",
        name => name,
    };
    let mut valid = rows
        .iter_mut()
        .filter(|r| r.status == "ok" && r.value(by).is_some())
        .collect::<Vec<_>>();
    valid.sort_by(|a, b| {
        a.value(by)
            .partial_cmp(&b.value(by))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.setting.id.cmp(&b.setting.id))
    });
    for (i, item) in valid.iter_mut().enumerate() {
        item.rank = Some(i + 1)
    }
    (by, valid.first().map(|v| v.setting.id))
}
