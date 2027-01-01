use super::*;

pub(super) fn cell<T: ToString>(v: Option<T>) -> String {
    v.map(|n| n.to_string()).unwrap_or_default()
}
fn coordinate(x: f64) -> String {
    cell(x.is_finite().then_some(x))
}
type Out = csv::Writer<File>;
fn csv_file(root: &Path, name: &str, header: &str) -> Result<Out> {
    let mut writer = csv::Writer::from_path(root.join(name))?;
    writer.write_record(header.split(','))?;
    Ok(writer)
}

pub(super) fn groups(
    stage: &Path,
    samples: &Samples,
    background: &[(usize, &'static str)],
) -> Result<()> {
    let mut csv = csv_file(
        stage,
        "groups.csv",
        "row,source_row,role,longitude,latitude,cell,fold",
    )?;
    let mut inputs = csv::Writer::from_path(stage.join("environment.csv"))?;
    inputs.write_record(std::iter::once("row").chain(samples.names.iter().map(String::as_str)))?;
    for (i, row) in samples.rows.iter().chain(&samples.external).enumerate() {
        let role = if i >= samples.rows.len() {
            "testing"
        } else if row.y == 1. {
            "occurrence"
        } else {
            "background"
        };
        csv.serialize((
            i + 1,
            row.source,
            role,
            coordinate(row.lon),
            coordinate(row.lat),
            samples.width.map(|_| row.id as u64 + 1),
            row.fold,
        ))?;
        inputs.write_record(
            std::iter::once((i + 1).to_string()).chain(row.x.iter().map(ToString::to_string)),
        )?;
    }
    csv.flush()?;
    inputs.flush()?;
    let mut dropped = csv_file(stage, "excluded.csv", "dataset,source_row,reason")?;
    for (role, rows) in [
        ("input", samples.dropped.as_slice()),
        ("testing", samples.excluded_tests.as_slice()),
        ("background", background),
    ] {
        for (row, reason) in rows {
            dropped.serialize((role, row, reason))?
        }
    }
    dropped.flush()?;
    Ok(())
}

pub(super) struct ValidationFiles {
    folds: Out,
    held: Out,
}
impl ValidationFiles {
    pub fn new(stage: &Path) -> Result<Self> {
        let folds=csv_file(stage,"results_partitions.csv","id,fold,train_n,test_n,train_bg,test_bg,auc.train,auc.val,auc.diff,cbi.val,or.mtp,or.10p,threshold.mtp,threshold.10p,status,error")?;
        let held = csv_file(
            stage,
            "heldout.csv",
            "id,fold,source_row,longitude,latitude,prediction,omitted_mtp,omitted_10p",
        )?;
        Ok(Self { folds, held })
    }
    pub fn append(&mut self, study: &Study, id: usize, result: &Evaluated) -> Result<()> {
        for v in &result.folds {
            let mut values = [id, v.fold, v.train_n, v.test_n, v.train_bg, v.test_bg]
                .map(|x| x.to_string())
                .to_vec();
            if let Some(m) = &v.score {
                values.extend(
                    [
                        Some(m.auc_train),
                        Some(m.auc_val),
                        Some(m.auc_diff),
                        m.cbi_val,
                        Some(m.or_mtp),
                        m.or_10p,
                        Some(m.threshold_mtp),
                        m.threshold_10p,
                    ]
                    .map(cell),
                );
                values.push("ok".into());
                for (r, y) in study.held(v.fold).iter().zip(&v.held) {
                    self.held.serialize((
                        id,
                        v.fold,
                        r.source,
                        coordinate(r.lon),
                        coordinate(r.lat),
                        y,
                        *y < m.threshold_mtp,
                        m.threshold_10p.map(|t| *y < t),
                    ))?;
                }
            } else {
                values.resize(14, String::new());
                values.push("failed".into());
            }
            values.push(v.error.clone().unwrap_or_default());
            self.folds.write_record(values)?;
        }
        Ok(())
    }
    pub fn finish(mut self) -> Result<()> {
        self.folds.flush()?;
        self.held.flush()?;
        Ok(())
    }
}
pub(super) fn results(stage: &Path, candidates: &[Candidate]) -> Result<()> {
    let mut out=csv_file(stage,"results.csv","id,rank,tune.args,fc,rm,tails,auc.train,cbi.train,auc.val.avg,auc.val.sd,auc.diff.avg,auc.diff.sd,or.mtp.avg,or.mtp.sd,or.10p.avg,or.10p.sd,cbi.val.avg,cbi.val.sd,ncoef,logLik,AICc,delta.AICc,w.AIC,status,error")?;
    for v in candidates {
        let s = &v.setting;
        let mut row = vec![
            s.id.to_string(),
            cell(v.rank),
            s.label(),
            cell(s.fc.as_ref()),
            cell(s.rm),
            s.tails
                .iter()
                .map(i8::to_string)
                .collect::<Vec<_>>()
                .join(" "),
            cell(v.auc_train),
            cell(v.cbi_train),
        ];
        for (_, m) in v.metrics.items() {
            row.extend([cell(m.avg), cell(m.sd)])
        }
        row.extend([
            cell(v.ncoef),
            cell(v.log_likelihood),
            cell(v.aicc),
            cell(v.delta_aicc),
            cell(v.weight),
            v.status.into(),
            v.error.clone().unwrap_or_default(),
        ]);
        out.write_record(row)?;
    }
    out.flush()?;
    Ok(())
}

fn curve_axes(study: &Study, p: &Project) -> (Vec<f64>, Vec<Vec<f64>>) {
    let mut fixed = Vec::new();
    let mut axes = Vec::new();
    for j in 0..study.names.len() {
        let mut x = study
            .occurrences
            .iter()
            .chain(&study.background)
            .map(|r| r.x[j])
            .collect::<Vec<_>>();
        x.sort_unstable_by(f64::total_cmp);
        let n = x.len();
        let (lo, hi) = (x[0], x[n - 1]);
        if study.categorical.contains(&j) {
            let mut counts = BTreeMap::<i64, usize>::new();
            for &level in &x {
                *counts.entry(level as i64).or_default() += 1
            }
            let dominant = counts
                .iter()
                .min_by_key(|(_, count)| std::cmp::Reverse(**count))
                .map(|(&k, _)| k)
                .unwrap_or_default();
            fixed.push(dominant as f64);
            x.dedup();
            axes.push(x);
        } else {
            fixed.push(match p.curve_fixed.as_str() {
                "min" => lo,
                "max" => hi,
                "median" => (x[(n - 1) / 2] + x[n / 2]) / 2.,
                _ => x.iter().sum::<f64>() / n as f64,
            });
            let k = p.curve_points.clamp(2, 500);
            let extra = study.options.curve_expansion;
            let span = (hi - lo) * (1. + 2. * extra);
            let mut axis = (0..k)
                .map(|i| lo - (hi - lo) * extra + span * i as f64 / (k - 1) as f64)
                .collect::<Vec<_>>();
            axis.extend([lo, hi]);
            axis.sort_by(f64::total_cmp);
            axes.push(axis);
        }
    }
    (fixed, axes)
}
fn marginal(study: &Study, fit: &Fit, j: usize, x: f64) -> Result<f64> {
    let mut value = 0.;
    let mut row = vec![0.; study.names.len()];
    for (i, r) in study
        .occurrences
        .iter()
        .chain(&study.background)
        .enumerate()
    {
        if i % 1024 == 0 {
            study.progress.check()?
        }
        row.copy_from_slice(&r.x);
        row[j] = x;
        value += fit.response_curve(&row)?;
    }
    Ok(value / (study.occurrences.len() + study.background.len()) as f64)
}

pub(super) fn diagnostics(study: &Study, models: &[(usize, Fit)], p: &Project) -> Result<()> {
    let mut curves = csv_file(study.stage, "curves.csv", "id,variable,x,prediction,fixed")?;
    let mut coeff = csv_file(study.stage, "coefficients.csv", "id,term,coefficient")?;
    let mut imp = csv_file(
        study.stage,
        "importance.csv",
        "id,variable,contribution,permutation_importance",
    )?;
    let (fixed, axes) = curve_axes(study, p);
    let marginal_type = study.options.curve_type == 2;
    let points = axes.iter().map(Vec::len).sum::<usize>();
    let extra = if marginal_type {
        study.occurrences.len() + study.background.len()
    } else {
        1
    };
    if points.saturating_mul(models.len()).saturating_mul(extra) > 50_000_000 {
        return Err(
            "SDMFLOW_ENM_CURVE_BUDGET: 响应曲线超过 5000 万次预测，请减少横轴点数或候选模型数"
                .into(),
        );
    }
    write_json(
        study.stage,
        "curve_baseline.json",
        &json!({"variables":study.names,"type":study.options.curve_type,"expansion":study.options.curve_expansion,"values":fixed,"continuous":p.curve_fixed,"categorical":"mode","population":"occurrences_and_background"}),
    )?;
    for (id, fit) in models {
        for (name, v) in fit.coefficients() {
            coeff.serialize((id, name, v))?
        }
        if let Some(entries) = fit.importance() {
            for e in entries {
                let name = study
                    .names
                    .get(e.variable)
                    .ok_or("SDMFLOW_ENM_IMPORTANCE")?;
                imp.serialize((id, name, e.contribution, e.permutation_importance))?;
            }
        }
        for (j, name) in study.names.iter().enumerate() {
            study.progress.check()?;
            let mut row = fixed.clone();
            for &x in &axes[j] {
                row[j] = x;
                let value = if marginal_type {
                    marginal(study, fit, j, x)?
                } else {
                    fit.response_curve(&row)?
                };
                let mode = if marginal_type {
                    "marginal"
                } else {
                    p.curve_fixed.as_str()
                };
                curves.serialize((id, name, x, value, mode))?;
            }
        }
    }
    curves.flush()?;
    imp.flush()?;
    coeff.flush()?;
    Ok(())
}

pub(super) fn metadata(p: &Project, taxon: &str, stage: &Path, r: &Value) -> Result<()> {
    let mut environment = json!({"variableNames":r["variables"],"categoricals":p.categorical});
    if !p.layers.is_empty() {
        let g = Data::open(&p.layers, p)?.grid;
        environment["resolution"] = json!([g.dx, g.dy]);
        environment["projection"] = json!("EPSG:4326");
        environment["extent"] = json!([
            g.x,
            g.x + g.dx * f64::from(g.width),
            g.y - g.dy * f64::from(g.height),
            g.y
        ]);
    }
    let mut settings = json!(p.enmeval);
    if let Some(obj) = settings.as_object_mut() {
        obj.remove("background_file");
    }
    environment["background_source"] = json!(if p
        .enmeval
        .as_ref()
        .is_some_and(|o| o.background_file.is_some())
    {
        "separate_table"
    } else if p.response == "presence" && p.pseudo_absence != "user" {
        "sampled"
    } else {
        "combined_table"
    });
    let record = json!({
        "code":{"software":{"packages":concat!("Sdmflow ",env!("CARGO_PKG_VERSION")),"reference":"ENMeval 2.0.6"}},
        "data":{"occurrence":{"taxon":taxon,"dataType":"presence only","presenceSampleSize":r["occurrences"],
         "backgroundSampleSize":r["background"],"testSampleSize":r["testing"]},"environment":environment},
        "model":{"algorithms":r["algorithm"],"tuneSettings":settings,"seed":p.seed,
          "partition":{"numberFolds":r["folds"],"partitionSet":r["partitions"]}},
        "assessment":{"selectionCriterion":r["rank_by"],"selectedCandidate":r["best"],
            "aiccDomain":r["aicc_domain"],"results":"results.csv","partitionResults":"results_partitions.csv"},
        "userNotes":p.odmap
    });
    write_json(stage, "rmm.json", &record)
}

pub(super) fn prediction_tables(study: &Study, models: &[(usize, Fit)]) -> Result<()> {
    for (name, rows, start) in [
        ("occurrences", &study.occurrences, 1),
        ("background", &study.background, study.occurrences.len() + 1),
    ] {
        let mut file = csv::Writer::from_path(study.stage.join(format!("predictions_{name}.csv")))?;
        file.write_record(
            std::iter::once("row".to_owned())
                .chain(models.iter().map(|(id, _)| format!("ENM{id:03}"))),
        )?;
        for (i, row) in rows.iter().enumerate() {
            if i % 512 == 0 {
                study.progress.check()?
            }
            let mut line = vec![(start + i).to_string()];
            for (_, m) in models {
                line.push(m.predict(&row.x)?.to_string())
            }
            file.write_record(line)?;
        }
        file.flush()?;
    }
    Ok(())
}
