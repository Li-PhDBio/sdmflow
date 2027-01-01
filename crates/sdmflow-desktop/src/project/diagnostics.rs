use super::*;
use statrs::distribution::{ContinuousCDF, Normal};
use std::fmt::Write as _;
const FIELDS: &str = include_str!("../../../../schemas/reporting/odmap-1.csv");
const AUTO: &[usize] = &[
    6, 7, 14, 15, 16, 19, 20, 21, 22, 23, 26, 31, 32, 34, 35, 36, 38, 39, 40, 41, 43, 44, 45, 48,
    56, 57, 58, 61, 62, 63, 65, 66, 67, 68, 72, 73, 74, 75, 76, 78, 79, 80, 84,
];

fn chosen(names: &[String], name: &str) -> bool {
    names.is_empty() || names.iter().any(|x| x == name)
}
impl Project {
    pub(super) fn include_diagnostics(&self, algo: &str) -> bool {
        chosen(&self.diagnostic_models, algo)
    }
    pub(super) fn include_curve(&self, name: &str) -> bool {
        chosen(&self.curve_variables, name)
    }
    pub(super) fn permute(&self, algo: &str, name: &str) -> bool {
        self.include_diagnostics(algo) && chosen(&self.importance_variables, name)
    }
}
fn check_list(list: &[String], allowed: &[String]) -> Result<()> {
    let mut seen = HashSet::new();
    if let Some(field) = list
        .iter()
        .find(|v| !allowed.contains(v) || !seen.insert(*v))
    {
        return Err(format!("SDMFLOW_DIAGNOSTIC_FIELD: 诊断项 {field} 重复或不存在").into());
    }
    Ok(())
}
pub(super) fn check_variables(p: &Project, names: &[String]) -> Result<()> {
    check_list(&p.curve_variables, names)?;
    check_list(&p.importance_variables, names)?;
    if p.bivariate && !p.curve_variables.is_empty() && p.curve_variables.len() < 2 {
        return Err("SDMFLOW_CURVE_PAIR: 双变量响应曲线至少需选两个变量".into());
    }
    Ok(())
}
pub(super) fn validate(p: &Project) -> Result<()> {
    check_list(&p.diagnostic_models, &p.models)?;
    if !(2..=1001).contains(&p.curve_points) || !(2..=101).contains(&p.surface_points) {
        return Err("SDMFLOW_BAD_CURVE_GRID".into());
    }
    for (&k, text) in &p.odmap {
        if k == 0
            || k > 84
            || AUTO.contains(&k)
            || text.encode_utf16().count() > 8192
            || text.chars().any(|ch| ch == '\0')
        {
            return Err(
                format!("SDMFLOW_ODMAP_INVALID: 字段 {k} 无效、过长或由软件自动填写").into(),
            );
        }
    }
    Ok(())
}

pub(super) fn csv_text(v: &str) -> String {
    if v.trim_start().starts_with(['=', '+', '-', '@']) {
        format!("'{v}")
    } else {
        v.to_owned()
    }
}
pub(super) fn protocol(
    root: &Path,
    p: &Project,
    model: &Trained,
    species: &str,
    rows: &[Record],
    n_eval: usize,
) -> Result<String> {
    let grid = if p.layers.is_empty() {
        None
    } else {
        Some(Layer::open(p.template.as_ref().unwrap_or(&p.layers[0]))?.grid)
    };
    let mut fields = p.odmap.clone();
    let techniques = p.models.join(", ");
    let selected = model
        .bundle
        .selected
        .iter()
        .map(|&idx| p.models[idx].as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let positives = rows.iter().filter(|r| r.y == 1.).count();
    let mut set = |index: usize, value: String| {
        fields.insert(index, value);
    };
    set(6, if grid.is_some() { "GeoTIFF" } else { "CSV" }.into());
    for i in [7, 26] {
        set(i, species.to_owned())
    }
    set(
        14,
        if p.response == "presence" {
            "presence-only"
        } else if p.binary() {
            "presence-absence"
        } else {
            &p.response
        }
        .into(),
    );
    set(
        15,
        if p.binary() {
            "binary".into()
        } else {
            p.response.clone()
        },
    );
    set(
        16,
        if p.categorical.is_empty() {
            "numeric".into()
        } else {
            format!("categorical: {}", p.categorical.join(", "))
        },
    );
    set(19, techniques.clone());
    set(
        20,
        format!(
            "{} predictors, {} algorithm(s). See models.json",
            model.bundle.variables.len(),
            p.models.len()
        ),
    );
    set(21, p.ensemble.clone());
    set(
        22,
        "project.json / catalog.json / metrics.json / audit.json".into(),
    );
    set(23, format!("Sdmflow {}", env!("CARGO_PKG_VERSION")));
    set(31, rows.len().to_string());
    set(
        32,
        if p.mask.is_some() {
            "Positive mask cells"
        } else {
            "No mask"
        }
        .into(),
    );
    set(
        34,
        format!("deduplication={}, thinning_km={}", p.deduplicate, p.thin_km),
    );
    if p.binary() {
        set(
            35,
            if p.response == "presence" {
                "No observed absences".to_owned()
            } else {
                format!("{} observed absences", rows.len() - positives)
            },
        );
        if p.response == "presence" {
            set(
                36,
                format!(
                    "{} / {} cells / seed {}",
                    p.pseudo_absence,
                    rows.len() - positives,
                    p.pa_seed.unwrap_or(p.seed)
                ),
            )
        }
    }
    set(
        38,
        "See folds/RUN*/<model>/predictions.csv, calibration".into(),
    );
    set(
        39,
        format!(
            "{}, {} validation split(s), assignment in samples.csv",
            p.cv,
            model.report[&p.models[0]]["folds"]
                .as_array()
                .map_or(0, Vec::len)
        ),
    );
    set(
        40,
        if n_eval > 0 {
            format!("{n_eval} independent observations")
        } else {
            "Not supplied".into()
        },
    );
    set(41, model.bundle.variables.join(", "));
    if let Some(g) = grid.as_ref() {
        set(
            43,
            format!(
                "[{}, {}] x [{}, {}]",
                g.x,
                g.x + g.dx * g.width as f64,
                g.y - g.dy * g.height as f64,
                g.y
            ),
        );
        set(44, format!("{} x {} degrees", g.dx, g.dy));
        set(45, "EPSG:4326".into());
        set(48, p.alignment.clone());
    }
    if !p.scenarios.is_empty() {
        set(
            56,
            p.scenarios.keys().cloned().collect::<Vec<_>>().join(", "),
        );
        set(57, p.alignment.clone());
        set(
            58,
            "Continuous predictor range checks in clamping.tif where raster inputs are used."
                .into(),
        );
    }
    let dnn = if p.models.iter().any(|name| name == "DNN") {
        let chosen = p.options_for("DNN");
        let net = &chosen.parameters;
        format!("DNN recipe={}, activation={}, optimizer={}, layers={:?}, lr={}, epochs={}, batch={}, tune_width={}",p.dnn_recipe,net.dnn_activation,net.dnn_optimizer,net.dnn_layers,net.learning_rate,net.epochs.map_or("auto".into(),|n|n.to_string()),if net.dnn_auto_batch{"10% train".into()}else{net.batch.to_string()},chosen.tune)
    } else {
        String::new()
    };
    set(
        61,
        format!(
            "seed={}, weights={}, inner_cv={}, reference_options={}, bigboss_options={}, scale_models={}{} project.json, fitted_models.csv",
            p.seed, p.weights, p.tune,p.reference_options,p.bigboss_options,p.scale_models,if dnn.is_empty(){",".into()}else{format!(", {dnn},")}
        ),
    );
    set(
        62,
        "Projection uses the stored estimator and its fitted preprocessing.".into(),
    );
    set(63, "models.json".into());
    if p.importance_reps > 0 {
        set(
            65,
            format!(
                "Permutation of all modeling rows per fit, 1 - max(0, rounded {} correlation), {} repeats, permutation.csv",
                if p.factor(){"Spearman"}else{"Pearson"}, p.importance_reps
            ),
        )
    }
    set(
        66,
        format!("Member selection in catalog.json, full run includes {selected}"),
    );
    set(67, p.ensemble.clone());
    set(68, format!("{} / {}", p.member_source, p.em_by));
    if p.binary() {
        set(
            72,
            format!(
                "Ensemble cutoff {}, per-model training TSS optimization {}",
                p.cutoff, p.auto_threshold
            ),
        )
    }
    set(73, "Calibration rows in evaluations.csv".into());
    set(
        74,
        "Validation rows in evaluations.csv, pooled held-out scores in metrics.json".into(),
    );
    if n_eval > 0 {
        set(75, "external_metrics.json".into())
    }
    set(
        76,
        format!("curves.csv, fixed numeric inputs {}", p.curve_fixed),
    );
    set(
        78,
        if grid.is_some() {
            "grid cell"
        } else {
            "input row"
        }
        .into(),
    );
    if p.binary() {
        set(79, "threshold and filtering".into())
    }
    if grid.is_some() {
        if model.bundle.selected.len() > 1 {
            set(
                80,
                if p.factor() {
                    "frequency.tif"
                } else {
                    "cv.tif"
                }
                .into(),
            )
        }
        set(84, "clamping.tif".into());
    }
    let mut w = csv::Writer::from_path(root.join("ODMAP.csv"))?;
    w.write_record(["section", "subsection", "element", "value"])?;
    let mut source = csv::Reader::from_reader(FIELDS.as_bytes());
    let mut html=String::from("<details><summary>ODMAP　研究记录</summary><p>未填写的作者、数据来源和研究假设等项目保持空白。自动生成的字段可通过运行文件核查。</p><table><tr><th>编号与字段</th><th>分组</th><th>内容</th></tr>");
    for (i, rec) in source.records().enumerate() {
        let rec = rec?;
        let value = fields.get(&(i + 1)).map(String::as_str).unwrap_or("");
        w.write_record([&rec[0], &rec[1], &rec[2], &csv_text(value)])?;
        let _ = write!(
            html,
            "<tr><td>{} · {}</td><td>{}</td><td>{}</td></tr>",
            i + 1,
            figures::esc(&rec[2]),
            figures::esc(&rec[1]),
            figures::esc(value)
        );
    }
    w.flush()?;
    html.push_str("</table><small>Zurell et al. (2020), Ecography. DOI 10.1111/ecog.04960. Field layout aligned with biomod2 4.3-4-9.</small></details>");
    let mut recipe = format!(
        "# 复现运行\n\n软件版本 Sdmflow {}，随机种子 {}。模型为 {}。\n\n",
        env!("CARGO_PKG_VERSION"),
        p.seed,
        techniques
    );
    recipe.push_str(&format!("并行训练任务上限为 {}。实际并行情况见 audit.json 的 execution。更改并行数不改变种子和分折。\n\n",p.workers));
    if !dnn.is_empty() {
        recipe.push_str(&format!(
            "{dnn}\n\n每折实际参数见 metrics.json 的 dnn_training 和 effective_settings。\n\n"
        ));
    }
    recipe.push_str("打开结果目录里的 project.json 并确认源文件未发生变化。在软件中选择新的输出位置或从命令行以新的空目录名执行以下命令。\n\n");
    recipe.push_str("    Sdmflow.exe --project \"project.json\" \"replication\"\n\n");
    recipe.push_str("输入摘要记录在 audit.json。每次拟合的训练和留出记录可从 folds 目录独立复查。表格数据的原始记录序号从表头下一条开始。模型参数和分组清单分别见 models.json 和 catalog.json。\n\nODMAP 表格采用 Zurell 等人提出的[物种分布模型报告规范](https://doi.org/10.1111/ecog.04960)，字段顺序与 biomod2 4.3-4-9 的 ODMAP 数据对象一致。未提供的研究信息没有自动推断。\n");
    fs::write(root.join("reproduce.md"), recipe)?;
    Ok(html)
}

pub(super) fn write_rows(
    root: &Path,
    rows: &[Record],
    trained: &Trained,
    p: &Project,
) -> Result<()> {
    let mut stats = csv::Writer::from_path(root.join("fit_statistics.csv"))?;
    stats.write_record([
        "model",
        "run",
        "partition",
        "n",
        "r_squared",
        "adjusted_r_squared",
        "mean_residual",
        "rmse",
    ])?;
    let mut observations = csv::Writer::from_path(root.join("model_analysis.csv"))?;
    observations.write_record([
        "model",
        "run",
        "partition",
        "pixel_id",
        "source_row",
        "observed",
        "predicted",
        "residual",
    ])?;
    let mut evaluations = csv::Writer::from_path(root.join("evaluations.csv"))?;
    evaluations.write_record([
        "model",
        "run",
        "partition",
        "metric",
        "raw",
        "biomod_score",
        "cutoff",
        "n",
    ])?;
    let mut fitted = csv::Writer::from_path(root.join("fitted_models.csv"))?;
    fitted.write_record([
        "model",
        "run",
        "training_n",
        "validation_n",
        "evaluation_n",
        "model_path",
        "calibration",
        "intercept",
        "slope",
        "positive_weight",
        "negative_weight",
        "threshold",
        "prediction_path",
        "selected_parameter",
    ])?;
    for meta in &trained.members {
        let algo = meta.algo.as_str();
        let run = if meta.fold == 0 {
            "allRun".into()
        } else {
            format!("RUN{}", meta.fold)
        };
        let mut datasets = BTreeMap::<String, (Vec<f64>, Vec<f64>)>::new();
        let mut collect =
            |partition: &str, id: u32, src: Option<usize>, obs: f64, pred: f64| -> Result<()> {
                let error = if p.factor() {
                    f64::from(obs != pred)
                } else {
                    obs - pred
                };
                if p.include_diagnostics(algo) {
                    observations.serialize((algo, &run, partition, id, src, obs, pred, error))?;
                }
                let (x, y) = datasets.entry(partition.to_owned()).or_default();
                x.push(obs);
                y.push(pred);
                Ok(())
            };
        let detail = if meta.fold == 0 {
            for (row, &pred) in rows.iter().zip(&trained.full[meta.position]) {
                collect("calibration", row.id, row.source, row.y, pred)?;
            }
            if p.evaluation.is_some() {
                let mut r = csv::Reader::from_path(root.join("external.csv"))?;
                for rec in r.records() {
                    let rec = rec?;
                    collect(
                        "evaluation",
                        rec[1].parse()?,
                        rec[0].parse().ok(),
                        rec[2].parse()?,
                        rec[3 + meta.position].parse()?,
                    )?;
                }
            }
            &trained.report[algo]
        } else {
            let mut r = csv::Reader::from_path(root.join(&meta.directory).join("predictions.csv"))?;
            for rec in r.records() {
                let rec = rec?;
                collect(
                    &rec[0],
                    rec[1].parse()?,
                    rec[2].parse().ok(),
                    rec[3].parse()?,
                    rec[4].parse()?,
                )?;
            }
            &trained.report[algo]["folds"][meta.fold - 1]
        };
        let n = |key: &str| datasets.get(key).map_or(0, |t| t.0.len());
        let coef = &detail["scaling"];
        let weights = &detail["class_weights"];
        let (model_file, predictions) = if meta.fold == 0 {
            ("models.json".to_owned(), "samples.csv".to_owned())
        } else {
            (
                format!("{}/models.json", meta.directory),
                format!("{}/predictions.csv", meta.directory),
            )
        };
        let chosen = if meta.fold == 0 {
            detail["tuning"]
                .as_array()
                .and_then(|v| v.iter().find(|r| r["holdout"] == 0))
                .and_then(|v| v["chosen"].as_f64())
        } else {
            detail["tuning"]["chosen"].as_f64()
        };
        fitted.serialize((
            algo,
            &run,
            n("calibration"),
            n("validation"),
            n("evaluation"),
            model_file,
            if coef.is_object() { "probit" } else { "none" },
            coef["intercept"].as_f64(),
            coef["slope"].as_f64(),
            weights["positive"].as_f64(),
            weights["negative"].as_f64(),
            if meta.fold == 0 {
                detail["calibration"]["cutoff"].as_f64()
            } else {
                detail["training_cutoff"].as_f64()
            },
            predictions,
            chosen,
        ))?;
        for (partition, (truth, pred)) in datasets {
            let n = truth.len();
            let values = &detail[&partition];
            let metrics = values["raw"].as_object().ok_or("SDMFLOW_MISSING_METRICS")?;
            for (metric, score) in metrics {
                let cut = if metric == "MPA" {
                    values["mpa_cutoff"].as_f64()
                } else if matches!(metric.as_str(), "AUCroc" | "AUCprg" | "BOYCE") {
                    None
                } else {
                    values["cutoff"].as_f64()
                };
                evaluations.serialize((
                    algo,
                    &run,
                    &partition,
                    metric,
                    score.as_f64(),
                    values["biomod"][metric].as_f64(),
                    cut,
                    n,
                ))?;
            }
            if !p.include_diagnostics(algo) {
                continue;
            }
            let fit = evaluation::numeric(&truth, &pred, trained.bundle.variables.len())?;
            let residual = truth.iter().zip(&pred).map(|(t, v)| t - v).sum::<f64>() / n as f64;
            let continuous = !p.factor();
            stats.serialize((
                algo,
                &run,
                &partition,
                n,
                continuous.then_some(fit["Rsquared"]).flatten(),
                continuous.then_some(fit["Rsquared_aj"]).flatten(),
                continuous.then_some(residual),
                continuous.then_some(fit["RMSE"]).flatten(),
            ))?;
        }
    }
    stats.flush()?;
    fitted.flush()?;
    observations.flush()?;
    evaluations.flush()?;
    Ok(())
}

fn histogram(values: &[f64]) -> String {
    let n = values.len();
    let bins = (n as f64).sqrt().ceil().clamp(1., 32.) as usize;
    let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mut counts = vec![0usize; bins];
    for v in values {
        let i = if hi > lo {
            ((v - lo) / (hi - lo) * bins as f64) as usize
        } else {
            bins / 2
        };
        counts[i.min(bins - 1)] += 1;
    }
    let peak = *counts.iter().max().unwrap_or(&1) as f64;
    let mut s = format!(
        r##"<svg viewBox="0 0 416 195"><path d="M55 15V155H380" fill="none" stroke="#7b918d"/><text x="2" y="27">{peak}</text><text x="55" y="179">{lo:.3}</text><text x="380" text-anchor="end" y="179">{hi:.3}</text>"##
    );
    let width = 320. / bins as f64;
    for (i, height) in counts.iter().enumerate() {
        let h = 130. * (*height as f64) / peak.max(1.);
        let _ = write!(
            s,
            r##"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{h:.1}" fill="#167568"><title>{height}</title></rect>"##,
            56. + width * i as f64,
            155. - h,
            width - 1.
        );
    }
    s.push_str("</svg>");
    s
}
pub(super) fn panels(
    errors: &[(f64, f64)],
    indices: &[f64],
    scores: &[(String, Vec<f64>)],
) -> Result<String> {
    let mut sorted: Vec<_> = errors.iter().map(|pair| pair.1).collect();
    if sorted.is_empty() {
        return Ok(String::new());
    }
    let hist = histogram(&sorted);
    let order = indices
        .iter()
        .copied()
        .zip(sorted.iter().copied())
        .collect::<Vec<_>>();
    sorted.sort_by(f64::total_cmp);
    let normal = Normal::new(0., 1.)?;
    let qq = sorted
        .iter()
        .enumerate()
        .map(|(i, &y)| {
            (
                normal.inverse_cdf((i as f64 + 0.5) / sorted.len() as f64),
                y,
            )
        })
        .collect::<Vec<_>>();
    Ok(format!("<figure><figcaption>样本序号与折外残差</figcaption>{}</figure><figure><figcaption>残差分布</figcaption>{hist}</figure><figure><figcaption>正态 Q-Q 图</figcaption>{}</figure><figure><figcaption>校准与验证 R²</figcaption>{}</figure>",
        figures::line(&order,true),figures::line(&qq,true),figures::boxplot(scores)))
}
