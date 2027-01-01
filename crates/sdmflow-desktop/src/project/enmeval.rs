//! Presence-background model selection, kept separate from presence-absence CV.
use super::*;
use sdmflow_engine::{
    enm_partition::{partition, Point},
    enm_stats::{self as stats, Mess},
};
use serde_json::Value;
pub(super) mod automatic;
mod background_file;
mod fit;
pub(super) mod inner;
mod maps;
mod options;
mod replay;
mod scores;
mod similarity;
pub use replay::replay;
pub(super) use replay::restored;
mod density;
mod export;
mod nulls;
pub use fit::{load_model, Fit};
pub use options::Options;
use options::Setting;
use scores::{Candidate, Evaluated};

pub(super) fn input_options(p: &Project) -> Option<&Options> {
    if matches!(p.cv.as_str(), "enm" | "enm_testing" | "enm_background") {
        p.enmeval.as_ref()
    } else {
        None
    }
}

fn input_project(p: &Project, o: &Options) -> Result<Project> {
    o.check(p)?;
    // Reuse the validated observation reader and spatial sampling options only.
    // Ordinary ensemble, CV, search and weighting controls cannot change this design.
    let mut q = Project {
        observations: p.observations.clone(),
        evaluation: p.evaluation.clone(),
        response: p.response.clone(),
        layers: p.layers.clone(),
        table_columns: p.table_columns.clone(),
        scenarios: p.scenarios.clone(),
        categorical: p.categorical.clone(),
        alignment: p.alignment.clone(),
        template: p.template.clone(),
        mask: p.mask.clone(),
        thin_km: p.thin_km,
        env_filter: p.env_filter.clone(),
        env_keep: p.env_keep.clone(),
        env_seed: p.env_seed,
        seed: p.seed,
        workers: p.workers,
        background: p.background,
        pa_column: p.pa_column,
        cv_column: p.cv_column,
        pa_seed: p.pa_seed,
        min_km: p.min_km,
        max_km: p.max_km,
        sre_quantile: p.sre_quantile,
        weights: "uniform".into(),
        curve_points: p.curve_points,
        curve_fixed: p.curve_fixed.clone(),
        odmap: p.odmap.clone(),
        enmeval: Some(o.clone()),
        models: vec!["GLM".into()],
        ..Default::default()
    };
    if o.background_file.is_some() {
        q.response = "binary".into()
    }
    if q.response == "presence" {
        q.pseudo_absence = p.pseudo_absence.clone();
        q.reference_sampling = p.reference_sampling;
        q.bias_layer = p.bias_layer.clone();
        q.priority_masks = p.priority_masks.clone();
        q.aggregation = p.aggregation;
        q.factor_priority = p.factor_priority.clone();
    }
    background::resolve(&mut q);
    q.validate_for(true)?;
    q.cv = "enm".into();
    if o.algorithm == "maxent.jar" {
        q.models = vec!["MAXENT".into()]
    }
    Ok(q)
}

struct Comparison {
    candidates: Vec<Candidate>,
    models: Vec<(usize, Fit)>,
    limit: usize,
}
struct Study<'a> {
    names: &'a [String],
    options: &'a Options,
    categorical: Vec<usize>,
    occurrences: Vec<&'a Record>,
    background: Vec<&'a Record>,
    validation: Vec<&'a Record>,
    folds: Vec<usize>,
    stage: &'a Path,
    progress: &'a Progress,
}

fn groups(samples: &mut Samples, o: &Options, seed: u64) -> Result<Vec<usize>> {
    samples
        .rows
        .sort_by_key(|r| (r.y != 1., r.source.unwrap_or(usize::MAX)));
    let points = samples
        .rows
        .iter()
        .map(|r| Point {
            presence: r.y == 1.,
            lon: r.lon,
            lat: r.lat,
            group: Some(r.fold),
            cell: samples
                .width
                .map(|w| ((r.id / w) as usize, (r.id % w) as usize)),
        })
        .collect::<Vec<_>>();
    let result = partition(
        &o.partitions,
        &points,
        &o.orientation,
        &o.aggregation,
        o.kfolds,
        seed,
    )?;
    for (r, g) in samples.rows.iter_mut().zip(result.groups) {
        r.fold = g
    }
    if o.partitions == "testing" {
        if samples.external.is_empty() || samples.external.iter().any(|r| r.y != 1.) {
            return Err("SDMFLOW_ENM_TEST_FILE: 独立测试表应仅含有效发生记录".into());
        }
        return Ok(vec![0]);
    }
    if !samples.external.is_empty() {
        let used = samples
            .external
            .iter()
            .map(|r| r.fold)
            .collect::<std::collections::BTreeSet<_>>();
        if o.partitions != "user"
            || samples.external.iter().any(|r| r.y != 1.)
            || !used.into_iter().eq(result.folds.iter().copied())
        {
            return Err(
                "SDMFLOW_ENM_VALIDATION_GROUPS: 独立验证表只能包含发生记录，且必须覆盖所有训练分组"
                    .into(),
            );
        }
    }
    Ok(result.folds)
}

impl Study<'_> {
    fn budget(&self, count: usize) -> Result<()> {
        let occ = self.occurrences.len();
        let bg = self.background.len();
        let o = self.options;
        let fits = (1 + self.folds.len()).saturating_mul(count + o.null_iterations);
        let total = (occ + bg + self.validation.len()).saturating_mul(fits);
        if fits > 10000 || total > 500_000_000 || (o.algorithm == "maxent.jar" && fits > 2000) {
            return Err(
                "SDMFLOW_ENM_BUDGET: 候选、折数与零模型重复的组合超出本次计算上限，请分批运行"
                    .into(),
            );
        }
        if occ < 2 || bg < 2 {
            return Err("SDMFLOW_ENM_LABELS: 至少需要两条发生记录与两个背景点".into());
        }
        let mut positives = vec![0; self.folds.len() + 1];
        let mut negative = positives.clone();
        for r in &self.occurrences {
            positives[r.fold] += 1
        }
        for r in &self.background {
            negative[r.fold] += 1
        }
        for &g in &self.folds {
            if g == 0 {
                continue;
            }
            if occ - positives[g] < 2 || bg - negative[g] < 2 {
                return Err(format!(
                    "SDMFLOW_ENM_SMALL_TRAINING: 第 {g} 折训练记录或背景点不足两个"
                )
                .into());
            }
            if o.validation_bg == "partition" && negative[g] == 0 {
                return Err(format!("SDMFLOW_ENM_VALIDATION_BG: 第 {g} 折没有独立背景").into());
            }
        }
        Ok(())
    }
    fn compare(
        &self,
        settings: &[Setting],
        samples: &Samples,
        workers: usize,
    ) -> Result<Comparison> {
        let mut candidates = Vec::new();
        let mut models = Vec::new();
        fs::create_dir(self.stage.join("models"))?;
        let mut files = export::ValidationFiles::new(self.stage)?;
        let limit = self.worker_limit(settings, workers);
        let mut total_bytes = 0;
        // A batch bounds live fits and held-out predictions. Persist results in
        // input order, never the order in which worker threads complete.
        for batch in settings.chunks(limit) {
            let completed = execution::dispatch(
                batch.len(),
                batch.len(),
                |_| false,
                |i| {
                    let item = &batch[i];
                    let label = format!("候选 {}/{}", item.id, settings.len());
                    let result = self
                        .evaluate(item, &self.occurrences, &label)
                        .map_err(|e| e.to_string());
                    self.progress.check().map_err(|e| e.to_string())?;
                    Ok(result)
                },
            )?;
            for (s, result) in batch.iter().zip(completed) {
                let result = match result {
                    Ok(r) => r,
                    Err(e) => {
                        candidates.push(Candidate::failed(s, e)?);
                        continue;
                    }
                };
                let scored = Candidate::measured(s, &result)?;
                files.append(self, s.id, &result)?;
                let reloaded =
                    fit::save(self.stage, s.id, &result.fit, &samples.rows, self.progress)?;
                total_bytes += self
                    .stage
                    .join(format!("models/ENM{:03}.json", s.id))
                    .metadata()?
                    .len();
                if total_bytes > 512 * 1024 * 1024 {
                    return Err(
                        "SDMFLOW_ENM_MODEL_BUDGET: 候选模型文件超过 512 MiB，请分批运行".into(),
                    );
                }
                models.push((s.id, reloaded));
                candidates.push(scored);
            }
        }
        files.finish()?;
        if models.is_empty() {
            let reason = candidates
                .first()
                .and_then(|v| v.error.as_deref())
                .unwrap_or("SDMFLOW_ENM_NO_MODEL");
            return Err(format!("SDMFLOW_ENM_ALL_FAILED: 所有候选拟合失败。{reason}").into());
        }
        Ok(Comparison {
            candidates,
            models,
            limit,
        })
    }

    fn worker_limit(&self, settings: &[Setting], requested: usize) -> usize {
        if self.options.algorithm == "maxent.jar" {
            return 1;
        }
        let p = self.names.len();
        let terms = settings
            .iter()
            .map(|s| {
                let classes = s.fc.as_deref().unwrap_or("");
                let mut count = p * 2 + self.categorical.len() * 256;
                if classes.contains('T') {
                    count += p * 50
                }
                if classes.contains('H') {
                    count += p * 100
                }
                if classes.contains('P') {
                    count += p * p / 2
                }
                count
            })
            .max()
            .unwrap_or(1);
        let n = self.occurrences.len() * 2 + self.background.len();
        let bytes =
            32 * 1024 * 1024 + n * (1024 + 128 * p) + n.saturating_mul(terms).min(24_000_000) * 32;
        let available = std::thread::available_parallelism().map_or(1, usize::from);
        requested
            .min(available)
            .min(settings.len())
            .min(1024 * 1024 * 1024 / bytes)
            .max(1)
    }
}

pub fn run(project: &Project, out: &Path, progress: &Progress) -> Result<()> {
    let _precision = execution::numeric_context();
    progress.step("ENMeval · 核查发生记录与背景")?;
    if out.try_exists()? {
        return Err("SDMFLOW_OUTPUT_EXISTS: 请使用一个新的输出目录".into());
    }
    let o = project
        .enmeval
        .as_ref()
        .ok_or("SDMFLOW_ENM_OPTIONS: 请先配置 ENMeval")?;
    let p = input_project(project, o)?;
    let taxon = splits::check_input(&p)?;
    let hashes = sources(&p)?;
    let mut samples = read_samples(&p, progress)?;
    let omitted_bg = background_file::append(&p, &taxon, &mut samples, progress)?;
    let settings = o.candidates(&samples.names, &p.categorical)?;
    let sampling = automatic::describe(&p)?;
    let folds = if sampling == "terra_1_8_93_memory"
        && o.partitions == "randomkfold"
        && p.pa_seed.is_none()
    {
        // Keep the assignments from the same RNG that selected background cells.
        let fixed = Options {
            partitions: "user".into(),
            ..o.clone()
        };
        groups(&mut samples, &fixed, p.seed)?
    } else {
        groups(&mut samples, o, p.seed)?
    };
    if o.partitions == "user" {
        background_file::check_groups(&p, &samples, &omitted_bg, &folds, progress)?;
    }
    let categorical = p
        .categorical
        .iter()
        .map(|v| {
            samples
                .names
                .iter()
                .position(|n| n == v)
                .ok_or_else(|| format!("SDMFLOW_ENM_FACTOR: 未知分类变量 {v}"))
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if categorical.iter().collect::<HashSet<_>>().len() != categorical.len() {
        return Err("SDMFLOW_ENM_FACTOR: 分类变量重复".into());
    }
    let transaction = tempfile::Builder::new()
        .prefix(".partial-enm-")
        .tempdir_in(out.parent().ok_or("SDMFLOW_OUTPUT_PATH")?)?;
    let stage = transaction.path();
    let (occurrences, background): (Vec<_>, Vec<_>) = samples.rows.iter().partition(|r| r.y == 1.);
    let validation = if !samples.external.is_empty() {
        samples.external.iter().collect()
    } else {
        occurrences.clone()
    };
    let study = Study {
        names: &samples.names,
        options: o,
        categorical,
        occurrences,
        background,
        validation,
        folds,
        stage,
        progress,
    };
    study.budget(settings.len())?;
    samples.env_audit.write(stage)?;
    export::groups(stage, &samples, &omitted_bg)?;
    let Comparison {
        mut candidates,
        models,
        limit,
    } = study.compare(&settings, &samples, p.workers)?;
    let (surfaces, similarity) = study.similarity(&p)?;
    let maps = maps::publish(
        &p,
        &samples.names,
        stage,
        &models,
        surfaces,
        Some(&samples.rows),
        progress,
    )?;
    let domain = match o.aicc_domain.as_str() {
        _ if o.algorithm == "bioclim" => "none",
        "auto" if p.layers.is_empty() => "background",
        "auto" => "raster",
        v => v,
    };
    for (id, model) in &models {
        candidates[*id - 1].likelihood(
            model,
            &study.occurrences,
            &maps["normalizers"][id.to_string()],
            domain,
        )?;
    }
    let (rank_by, best) = scores::rank(&mut candidates, o);
    let nulls = nulls::run(&study, &candidates, best, p.seed)?;
    progress.step("ENMeval · 整理候选与模型诊断")?;
    export::results(stage, &candidates)?;
    if o.predictions {
        export::prediction_tables(&study, &models)?;
    }
    export::diagnostics(&study, &models, &p)?;
    density::write(&study)?;
    let mut warnings = Vec::<String>::new();
    if sampling == "streaming_uniform_cells" {
        warnings.push("大栅格采用等像元概率的流式抽样，抽样序列与 terra 的内存路径不同。".into())
    }
    if p.response == "presence"
        && p.pseudo_absence != "user"
        && study.background.len() < p.background
    {
        warnings.push(format!(
            "有效背景仅 {} 条，少于请求的 {} 条",
            study.background.len(),
            p.background
        ));
    }
    if candidates
        .iter()
        .any(|c| c.status == "partial" && c.weight.is_some())
    {
        warnings.push(
            "AICc 权重使用所有可计算似然的全量模型，包括分折不完整的候选。推荐名单只含完整候选。"
                .into(),
        );
    }
    if best.is_none() {
        warnings.push("所选排序指标没有完整可用的候选，未指定最佳模型".into())
    }
    if candidates.iter().any(|c| c.status != "ok") {
        warnings.push("部分候选或分折未完成，未参加推荐排序，请查看结果表".into())
    }
    if o.partitions == "none" {
        warnings.push("未做留出验证，训练分数不能代表独立预测性能".into())
    }
    if !samples.external.is_empty() {
        warnings.push("如果利用测试集得分选择候选，请另留独立样本评估最终模型".into())
    }
    if project.weights == "balanced" {
        warnings.push("采用 ENMeval 等权输入，发生记录与背景点的权重由算法内部定义".into())
    }
    if o.do_clamp && study.background.iter().any(|r| r.fold != 0) {
        warnings
            .push("限幅后保留全部验证背景，修正 ENMeval 2.0.6 对分区背景切片时的行数偏差".into())
    }
    let validation_source = match o.partitions.as_str() {
        "none" => "none",
        "testing" => "testing",
        "user" if !samples.external.is_empty() => "independent_groups",
        _ => "cross_validation",
    };
    let result = json!({"schema":1,"sampling":sampling,"validation_source":validation_source,"algorithm":o.algorithm,"partitions":o.partitions,"variables":study.names,
        "folds":study.folds.len(),"occurrences":study.occurrences.len(),"background":study.background.len(),
        "testing":samples.external.len(),"excluded":samples.dropped.len()+samples.excluded_tests.len()+omitted_bg.len(),
        "execution":{"requested":p.workers,"worker_limit":limit,"candidates":settings.len(),"null_stream":"sequential"},
        "rank_by":rank_by,"best":best,"candidates":candidates,"aicc_domain":domain,
        "weight_population":"finite_full_model_AICc","ranking_population":"complete_candidates_with_valid_ranking_metric",
        "maps":maps,"env_similarity":similarity,"nulls":nulls,"warnings":warnings});
    export::metadata(&p, &taxon, stage, &result)?;
    if sources(&p)? != hashes {
        return Err("SDMFLOW_INPUT_CHANGED: 运行中输入文件发生变化".into());
    }
    write_json(stage, "enmeval.json", &result)?;
    let mut saved = p.clone();
    saved.cv = "kfold".into();
    saved.models.clear();
    write_json(stage, "project.json", &saved)?;
    write_json(
        stage,
        "audit.json",
        &json!({"kind":"enmeval","schema":1,"status":"complete","project_sha256":checksum(&stage.join("project.json"))?,"package":"ENMeval 2.0.6",
        "input_sha256":hashes,"n_observations":samples.rows.len(),"n_presences":study.occurrences.len(),
        "taxonomy":taxon,"seed":p.seed,"roles":{"one":"occurrence","zero":"background"}}),
    )?;
    archive::seal(stage, "audit.json", progress)?;
    progress.check()?;
    fs::rename(stage, out)?;
    Ok(())
}

fn write_json(stage: &Path, file: &str, v: &impl Serialize) -> Result<()> {
    fs::write(stage.join(file), serde_json::to_vec_pretty(v)?)?;
    Ok(())
}
