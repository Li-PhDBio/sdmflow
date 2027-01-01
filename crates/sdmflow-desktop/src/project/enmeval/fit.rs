//! Serialize the fitted model, ordered predictors and fold-specific clamping
//! bounds together. Reloading never requires access to a training CSV or R.
use super::*;
use sdmflow_engine::{
    enm_partition::{Bioclim, MaximumEntropy},
    maxent::Maxent,
};

type Limit = (Option<f64>, Option<f64>);
#[derive(Serialize, Deserialize)]
#[serde(tag = "family", content = "model")]
enum Predictor {
    Maxnet(Box<MaximumEntropy>),
    Maxent(Box<Maxent>),
    Bioclim(Bioclim),
}
#[derive(Serialize, Deserialize)]
pub struct Fit {
    pub names: Vec<String>,
    setting: Setting,
    output: String,
    bounds: Vec<Limit>,
    predictor: Predictor,
}

impl Fit {
    pub fn predict(&self, row: &[f64]) -> Result<f64> {
        self.score(row, &self.output, true)
    }
    pub(super) fn response_curve(&self, row: &[f64]) -> Result<f64> {
        self.score(row, &self.output, false)
    }
    pub(super) fn log_density(&self, row: &[f64]) -> Result<Option<f64>> {
        if matches!(self.predictor, Predictor::Bioclim(_)) {
            return Ok(None);
        }
        self.score(row, "link", true).map(Some)
    }
    fn score(&self, row: &[f64], scale: &str, clamp: bool) -> Result<f64> {
        if row.len() != self.names.len() {
            return Err("SDMFLOW_ENM_LAYOUT: 环境变量数量不符".into());
        }
        let adjusted;
        let x = if !clamp || self.bounds.is_empty() {
            row
        } else {
            adjusted = stats::clamp_row(row, &self.bounds)?;
            &adjusted
        };
        // ENMevaluate clamps variables before prediction and disables feature clamping.
        let y = match &self.predictor {
            Predictor::Maxnet(m) => m.predict_enm(x, scale, false)?,
            Predictor::Maxent(m) => m.predict_enm(x, scale, false)?,
            Predictor::Bioclim(m) => m.predict_tails(x, &self.setting.tails)?,
        };
        if !y.is_finite() {
            return Err("SDMFLOW_ENM_NONFINITE: 预测超出有限值范围".into());
        }
        Ok(y)
    }
    pub(super) fn ncoef(&self) -> usize {
        match &self.predictor {
            Predictor::Maxnet(m) => m.ncoef_enm(),
            Predictor::Maxent(m) => m.ncoef_enm(),
            Predictor::Bioclim(m) => m.n_features(),
        }
    }
    pub(super) fn coefficients(&self) -> Vec<(String, f64)> {
        match &self.predictor {
            Predictor::Maxnet(m) => m.coefficients_enm(),
            Predictor::Maxent(m) => m.coefficients_enm(),
            Predictor::Bioclim(_) => vec![],
        }
    }
    pub(super) fn importance(&self) -> Option<&[sdmflow_engine::maxent::VariableImportance]> {
        match &self.predictor {
            Predictor::Maxent(m) => m.importance_enm(),
            _ => None,
        }
    }
}

impl Study<'_> {
    fn bounds(&self, rows: &[&Record]) -> Vec<Limit> {
        let o = self.options;
        if !o.do_clamp {
            return vec![];
        }
        let enabled = |set: &Option<Vec<String>>, name: &String| {
            set.as_ref().is_none_or(|v| v.contains(name))
        };
        self.names
            .iter()
            .enumerate()
            .map(|(j, name)| {
                if self.categorical.contains(&j) {
                    return (None, None);
                }
                let (lo, hi) = rows
                    .iter()
                    .map(|r| r.x[j])
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                        (lo.min(v), hi.max(v))
                    });
                (
                    enabled(&o.clamp_left, name).then_some(lo),
                    enabled(&o.clamp_right, name).then_some(hi),
                )
            })
            .collect()
    }
    pub(super) fn fit(&self, s: &Setting, occ: &[&Record], bg: &[&Record]) -> Result<Fit> {
        self.progress.check()?;
        if occ.len() < 2 || bg.len() < 2 {
            return Err(
                "SDMFLOW_ENM_SMALL_TRAINING: 每次拟合至少需要两条发生记录和两个背景点".into(),
            );
        }
        let all = occ.iter().chain(bg).copied().collect::<Vec<_>>();
        let o = self.options;
        let predictor = if o.algorithm == "bioclim" {
            let vectors = occ.iter().map(|r| r.x.as_slice()).collect::<Vec<_>>();
            Predictor::Bioclim(Bioclim::fit(&vectors)?)
        } else {
            let data = TrainingData {
                features: all.iter().map(|r| r.x.clone()).collect(),
                labels: (0..all.len()).map(|i| f64::from(i < occ.len())).collect(),
                weights: None,
                variable_names: self.names.to_vec(),
                fold_ids: None,
            };
            let fc = s.fc.as_deref().ok_or("SDMFLOW_ENM_FC")?;
            let rm = s.rm.ok_or("SDMFLOW_ENM_RM")?;
            if o.algorithm == "maxnet" {
                let m =
                    MaximumEntropy::train_enm(&data, fc, rm, &self.categorical, o.add_presences)?;
                Predictor::Maxnet(Box::new(m))
            } else {
                let xy = all.iter().map(|r| (r.lon, r.lat)).collect::<Vec<_>>();
                let temp = tempfile::Builder::new()
                    .prefix(".maxent-")
                    .tempdir_in(self.stage)?;
                let m = crate::maxent_runner::train_enm(
                    &data,
                    &xy,
                    temp.path(),
                    self.progress,
                    fc,
                    rm,
                    &self.categorical,
                    o.add_presences,
                )?;
                Predictor::Maxent(Box::new(m))
            }
        };
        Ok(Fit {
            names: self.names.to_vec(),
            setting: s.clone(),
            output: o.output.clone(),
            bounds: self.bounds(&all),
            predictor,
        })
    }
}

pub(super) fn save(
    stage: &Path,
    id: usize,
    fit: &Fit,
    rows: &[Record],
    progress: &Progress,
) -> Result<Fit> {
    let path = stage.join(format!("models/ENM{id:03}.json"));
    if let Predictor::Maxent(m) = &fit.predictor {
        let features = sdmflow_engine::maxent::lambdas::parse(&m.lambda_file)?;
        fs::write(path.with_extension("lambdas"), m.lambda_file.as_bytes())?;
        fs::write(
            path.with_extension("features.json"),
            serde_json::to_vec_pretty(&features)?,
        )?;
    }
    let bytes = serde_json::to_vec(fit)?;
    if bytes.len() > 128 * 1024 * 1024 {
        return Err("SDMFLOW_ENM_MODEL_SIZE".into());
    }
    fs::write(&path, &bytes)?;
    let reloaded: Fit = serde_json::from_slice(&bytes)?;
    for (i, r) in rows.iter().enumerate() {
        if i % 1024 == 0 {
            progress.check()?
        }
        let expected = fit.predict(&r.x)?;
        if (expected - reloaded.predict(&r.x)?).abs() > 1e-10 * expected.abs().max(1.) {
            return Err("SDMFLOW_RELOAD_MISMATCH".into());
        }
    }
    Ok(reloaded)
}

pub fn load_model(root: &Path, id: usize) -> Result<Fit> {
    if !(1..=64).contains(&id) {
        return Err("SDMFLOW_ENM_ID".into());
    }
    let items = verify(root)?;
    read_model(root, id, &items)
}
pub(super) fn verify(root: &Path) -> Result<Value> {
    let audit = archive::json_file(&root.join("audit.json"))?;
    if audit["kind"] != "enmeval" || !audit["artifacts_sha256"].is_string() {
        return Err("SDMFLOW_ENM_AUDIT".into());
    }
    archive::verify_outputs(root, &audit)?;
    archive::json_file(&root.join("artifacts.json"))
}
pub(super) fn read_model(root: &Path, id: usize, items: &Value) -> Result<Fit> {
    let key = format!("models/ENM{id:03}.json");
    let path = root.join(&key);
    if !items[&key].is_string() || path.metadata()?.len() > 128 * 1024 * 1024 {
        return Err("SDMFLOW_ENM_MODEL".into());
    }
    let fit: Fit = serde_json::from_slice(&fs::read(path)?)?;
    if fit.setting.id != id {
        return Err("SDMFLOW_ENM_ID".into());
    }
    Ok(fit)
}
