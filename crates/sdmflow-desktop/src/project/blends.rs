use super::*;
use archive::Member;
use sdmflow_engine::selection::normalized_weights;
use serde_json::Value;

#[derive(Deserialize)]
struct Catalog {
    version: u8,
    members: Vec<Member>,
}

struct Candidate {
    id: String,
    path: PathBuf,
    dir: PathBuf,
    member: Member,
    dataset: String,
    score: Option<f64>,
    threshold: Option<f64>,
    priority: f64,
    exclusion: Option<&'static str>,
}

// 同一任务的全量成员共享 models.json。按文件计预算，按原始位置取走拟合。
struct Pool {
    path: PathBuf,
    hash: String,
    header: Bundle,
    fits: Vec<Option<Fitted>>,
}
fn account(seen: &mut HashSet<PathBuf>, size: &mut u64, path: &Path, bytes: u64) -> Result<()> {
    if seen.insert(path.to_owned()) {
        *size = size.checked_add(bytes).ok_or("SDMFLOW_GROUP_LIMIT")?;
    }
    if *size > 512 * 1024 * 1024 {
        return Err("SDMFLOW_GROUP_LIMIT: 不重复的模型文件合计超过 512 MiB".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_archive_counts_once_and_distinct_files_remain_bounded() {
        let mut seen = HashSet::new();
        let mut size = 0;
        for _ in 0..12 {
            account(
                &mut seen,
                &mut size,
                Path::new("models.json"),
                43 * 1024 * 1024,
            )
            .unwrap();
        }
        assert_eq!(size, 43 * 1024 * 1024);
        assert!(account(
            &mut seen,
            &mut size,
            Path::new("other.json"),
            470 * 1024 * 1024
        )
        .is_err());
    }
}

pub(super) fn valid_names(p: &Project, model: &Bundle, audit: &Value) -> bool {
    let count = model.fits.len();
    if count > 128
        || model.fits.iter().any(|fit| {
            matches!(fit,
            Fitted::Selected { selection,.. } if selection.validate_for(&model.variables).is_err())
        })
        || model.names.iter().collect::<HashSet<_>>().len() != count
        || model.selected.iter().collect::<HashSet<_>>().len() != model.selected.len()
        || model.reference.as_ref().is_some_and(|weights| {
            (weights.is_empty() && p.ensemble == "EMwmean")
                || (!weights.is_empty() && weights.len() != model.selected.len())
                || weights.iter().any(|v| !v.is_finite() || *v < 0.)
        })
        || model
            .ranges
            .iter()
            .any(|(l, h)| !l.is_finite() || !h.is_finite() || l > h)
    {
        return false;
    }
    if audit["kind"] != "ensemble" {
        return model.names == p.models;
    }
    model.names.iter().all(|s| {
        let Some((prefix, algo)) = s.rsplit_once('_') else {
            return false;
        };
        !prefix.is_empty()
            && prefix.len() < 60
            && prefix.starts_with("PA")
            && prefix
                .bytes()
                .all(|v| v.is_ascii_alphanumeric() || v == b'_')
            && p.models.iter().any(|n| n == algo)
    })
}

struct Pending {
    member: Member,
    id: String,
    dir: PathBuf,
}

#[derive(Default)]
struct Datasets {
    total: usize,
    validation: usize,
}

impl Datasets {
    // The upstream default checks the entire model catalog, before selecting
    // algorithms, full versus fold members, groups or an individual criterion.
    fn observe(&mut self, m: &Member) {
        self.total += 1;
        let binary = [&m.selection.auc, &m.selection.tss].into_iter().any(|r| {
            r.as_ref()
                .and_then(|v| v.validation)
                .is_some_and(f64::is_finite)
        });
        let other = m
            .other
            .get("validation")
            .is_some_and(|row| row.values().flatten().any(|v| v.is_finite()));
        self.validation += usize::from(binary || other);
    }

    fn resolve<'a>(&self, requested: &'a str, metric: &str) -> &'a str {
        if metric == "user" {
            return "user";
        }
        match requested {
            "biomod" if self.validation == 0 => "calibration",
            "biomod" => "validation",
            name => name,
        }
    }
}

fn select(p: &Project, pending: Pending, metric: &str, source: &str) -> Result<Candidate> {
    let Pending { member: m, id, dir } = pending;
    let dataset = match source {
        "auto" if m.fold == 0 => "calibration",
        "auto" => "validation",
        s => s,
    };
    let mut cut = None;
    let score = if metric == "user" {
        p.user_scores.get(&id).copied()
    } else if p.binary() && matches!(metric, "AUCroc" | "TSS") {
        let r = if metric == "AUCroc" {
            &m.selection.auc
        } else {
            &m.selection.tss
        };
        let s = r.as_ref().ok_or("SDMFLOW_METRIC_UNAVAILABLE")?;
        cut = Some(s.cutoff);
        match dataset {
            "calibration" => Some(s.calibration),
            "validation" => s.validation,
            "evaluation" => s.evaluation,
            _ => None,
        }
    } else {
        if !m
            .other
            .get("calibration")
            .is_some_and(|a| a.contains_key(metric))
        {
            return Err(format!("SDMFLOW_UNKNOWN_METRIC: {metric}").into());
        }
        m.other
            .get(dataset)
            .and_then(|a| a.get(metric).copied().flatten())
    };
    let maximize = !matches!(
        metric,
        "MSE" | "RMSE" | "MAE" | "Max_error" | "POFD" | "FAR"
    );
    let mut weight = 0.;
    let mut exclusion = score.is_none().then_some("unavailable");
    if let Some(s) = score {
        let valid = p.score_threshold.is_none_or(|limit| {
            if metric == "BIAS" {
                (s - 1.).abs() <= limit
            } else if maximize {
                s >= limit
            } else {
                s <= limit
            }
        });
        if !valid {
            exclusion = Some("threshold");
        }
        weight = if !maximize {
            1. / (1e-12 + s)
        } else if metric == "BIAS" {
            1. / (1. + (1. - s).abs())
        } else {
            s.max(0.)
        };
    }
    let path = if m.fold == 0 {
        dir.join("models.json")
    } else {
        dir.join("folds")
            .join(format!("RUN{}", m.fold))
            .join(&m.algo)
            .join("models.json")
    };
    Ok(Candidate {
        id,
        path,
        dir: dir.to_owned(),
        member: m,
        dataset: if metric == "user" { "user" } else { dataset }.into(),
        score,
        threshold: cut,
        priority: weight,
        exclusion,
    })
}

#[derive(Default)]
struct Results {
    groups: Vec<Value>,
    pooled: ensemble_review::Budget,
}

pub(super) fn generate(
    p: &Project,
    root: &Path,
    output: &Path,
    index: &[Value],
    progress: &Progress,
) -> Result<()> {
    let mut results = Results::default();
    let dest = output.join("ensembles");
    fs::create_dir(&dest)?;
    if p.ensemble_rules.is_empty() {
        one(p, root, &dest, index, progress, false, 0, &mut results)?;
    } else {
        for (i, rule) in p.ensemble_rules.iter().enumerate() {
            progress.check()?;
            rule.validate(&p.response)?;
            let mut config = p.clone();
            config.ensemble_rules.clear();
            config.ensemble = rule.method.clone();
            config.selection_metric = Some(rule.metric.clone());
            config.score_threshold = rule.threshold;
            one(
                &config,
                root,
                &dest,
                index,
                progress,
                rule.mode == "reference",
                i + 1,
                &mut results,
            )?;
        }
    }
    if p.selection_dataset == "biomod"
        && !results.groups.is_empty()
        && results.groups.iter().all(|g| {
            let decision = &g["dataset_decision"];
            decision["resolved"] == "validation"
                && decision["group_candidates"] == decision["group_unavailable"]
        })
    {
        return Err("SDMFLOW_NO_SELECTED_MEMBERS: biomod 按整个目录统一使用验证集，所选成员没有可用验证得分。请选择分折成员，或明确改用校准集。".into());
    }
    ensemble_review::index(&dest, &results.groups)
}

#[allow(clippy::too_many_arguments)]
fn one(
    p: &Project,
    root: &Path,
    dest: &Path,
    index: &[Value],
    progress: &Progress,
    reference: bool,
    rule: usize,
    results: &mut Results,
) -> Result<()> {
    let metric = p.selection_metric.as_deref().unwrap_or(p.keys().0);
    let mut groups = BTreeMap::<String, Vec<Pending>>::new();
    let mut datasets = Datasets::default();
    let mut available = HashSet::new();
    let mut paths = vec![];
    if index.is_empty() {
        paths.push((root.to_owned(), 1, 1))
    } else {
        for row in index {
            let pa = row["pa"].as_u64().ok_or("缺少背景编号")? as usize;
            let cv = row["cv"].as_u64().ok_or("缺少验证编号")? as usize;
            paths.push((root.join(format!("PA{pa}_RUN{cv}")), pa, cv));
        }
    }
    for (dir, pa, rep) in paths {
        let audit: Value = serde_json::from_slice(&fs::read(dir.join("audit.json"))?)?;
        if audit["status"] != "complete"
            || audit["catalog_sha256"] != checksum(&dir.join("catalog.json"))?
            || audit["project_sha256"] != checksum(&dir.join("project.json"))?
        {
            return Err("SDMFLOW_CATALOG_CHECKSUM".into());
        }
        let settings = archive::json_file(&dir.join("project.json"))?;
        if settings["response"]
            .as_str()
            .is_some_and(|v| v != p.response)
        {
            return Err("SDMFLOW_MEMBER_RESPONSE".into());
        }
        let catalog: Catalog = serde_json::from_reader(std::io::BufReader::new(File::open(
            dir.join("catalog.json"),
        )?))?;
        if catalog.version != 1 {
            return Err("SDMFLOW_BAD_CATALOG".into());
        }
        for m in catalog.members {
            datasets.observe(&m);
            if (p.member_source == "full" && m.fold != 0)
                || (p.member_source == "folds" && m.fold == 0)
            {
                continue;
            }
            if !p.models.contains(&m.algo) || m.fold > 30 {
                return Err("SDMFLOW_BAD_MEMBER".into());
            }
            let id = m.id(pa, rep, p.cv_repetitions);
            if !available.insert(id.clone()) {
                return Err("SDMFLOW_DUPLICATE_MEMBER".into());
            }
            if !p.chosen_members.is_empty() && !p.chosen_members.contains(&id) {
                continue;
            }
            let run = id.rsplit_once('_').ok_or("无效的拟合编号")?.0;
            let key = match p.em_by.as_str() {
                "all" => "all".to_string(),
                "PA+run" => run.to_string(),
                "PA+algo" => format!("PA{pa}_{}", m.algo),
                "PA" => format!("PA{pa}"),
                "algo" => m.algo.clone(),
                _ => return Err("SDMFLOW_BAD_GROUP".into()),
            };
            groups.entry(key).or_default().push(Pending {
                member: m,
                id,
                dir: dir.clone(),
            });
        }
    }
    if p.chosen_members
        .iter()
        .chain(p.user_scores.keys())
        .any(|s| !available.contains(s))
    {
        return Err("SDMFLOW_UNKNOWN_MEMBER".into());
    }
    let source = datasets.resolve(&p.selection_dataset, metric);
    for (group, pending) in groups {
        let mut members = pending
            .into_iter()
            .map(|row| select(p, row, metric, source))
            .collect::<Result<Vec<_>>>()?;
        progress.step(format!("已拟合模型集成  {group}"))?;
        members.sort_by(|a, b| a.id.cmp(&b.id));
        let relative = if rule == 0 {
            group.clone()
        } else {
            format!("rule{rule:02}_{metric}_{}/{group}", p.ensemble)
        };
        let path = dest.join(&relative);
        fs::create_dir_all(&path)?;
        let error_metric = matches!(metric, "MSE" | "RMSE" | "MAE" | "Max_error");
        let best = members
            .iter()
            .filter_map(|x| x.score)
            .min_by(f64::total_cmp);
        let mut sources = vec![];
        let mut weighted_scores = vec![];
        let mut reference_cuts = vec![];
        let mut summary = Vec::new();
        let mut eligible = vec![];
        let mut priorities = vec![];
        let mut size = 0;
        let mut counted = HashSet::new();
        let mut pool: Option<Pool> = None;
        let mut bundle = Bundle {
            classes: 0,
            version: 1,
            variables: vec![],
            fits: vec![],
            names: vec![],
            selected: vec![],
            cutoffs: vec![],
            weights: vec![],
            ranges: vec![],
            reference: None,
            comparison: None,
        };
        let refit_metric = reference && p.binary() && !matches!(metric, "AUCroc" | "TSS" | "user");
        let reference_roc = reference && p.binary() && metric == "AUCroc";
        let mut known_cuts = true;
        for mut item in members {
            let original_score = item.score;
            let catalog_cutoff = item.threshold;
            if reference_roc {
                item.threshold = ensemble_review::criterion::member_roc_cutoff(
                    &item.dir,
                    &item.member,
                    progress,
                )?;
            }
            if reference {
                if refit_metric {
                    let (value, threshold) = ensemble_review::criterion::evaluate(
                        &item.dir,
                        &item.member,
                        metric,
                        &item.dataset,
                        progress,
                    )?;
                    item.score = value;
                    item.threshold = threshold;
                    item.priority = value.unwrap_or(0.).max(0.);
                    item.exclusion = value.is_none().then_some("unavailable");
                }
                if let (Some(score), Some(cut)) = (item.score, p.score_threshold) {
                    let keep = if error_metric {
                        score < best.unwrap() + cut
                    } else {
                        score > cut
                    };
                    item.exclusion = (!keep).then_some("threshold");
                }
            }
            if (refit_metric || reference_roc)
                && p.ensemble == "EMca"
                && item.threshold.is_none()
                && item.exclusion.is_none()
            {
                item.exclusion = Some("missing_training_cutoff");
            }
            let allow_weight =
                !(item.member.algo == "SRE" && matches!(metric, "AUCroc" | "AUCprg"));
            let m = item.member;
            summary.push(json!({"name":item.id,"score":item.score,"catalog_score":original_score,"reference_recalibrated":refit_metric,"dataset":item.dataset,"algorithm":m.algo,"fold":m.fold,"training_cutoff":item.threshold,"included":item.exclusion.is_none(),"exclusion":item.exclusion,"model_sha256":m.hash}));
            if reference_roc {
                let row = summary.last_mut().ok_or("SDMFLOW_ENSEMBLE_SELECTION")?;
                row["catalog_cutoff"] = json!(catalog_cutoff);
                row["reference_recalibrated"] = json!(true);
            }
            if item.exclusion.is_some() {
                continue;
            }
            progress.check()?;
            account(
                &mut counted,
                &mut size,
                &item.path,
                item.path.metadata()?.len(),
            )?;
            if bundle.names.len() >= 128 {
                return Err("SDMFLOW_GROUP_LIMIT: 单组最多 128 个成员".into());
            }
            if pool.as_ref().is_none_or(|b| b.path != item.path) {
                if checksum(&item.path)? != m.hash {
                    return Err("SDMFLOW_MEMBER_CHECKSUM".into());
                }
                let mut header: Bundle =
                    serde_json::from_reader(std::io::BufReader::new(File::open(&item.path)?))?;
                let fits = std::mem::take(&mut header.fits)
                    .into_iter()
                    .map(Some)
                    .collect();
                pool = Some(Pool {
                    path: item.path,
                    hash: m.hash.clone(),
                    header,
                    fits,
                });
            }
            let cached = pool.as_mut().ok_or("SDMFLOW_BAD_MEMBER")?;
            let b = &cached.header;
            if cached.hash != m.hash
                || b.names.get(m.position) != Some(&m.algo)
                || cached.fits.len() != b.names.len()
                || b.variables.len() != b.ranges.len()
            {
                return Err("SDMFLOW_BAD_MEMBER".into());
            }
            if bundle.variables.is_empty() {
                bundle.classes = b.classes;
                bundle.variables = b.variables.clone();
                bundle.ranges = b.ranges.clone()
            } else if bundle.variables != b.variables {
                return Err("SDMFLOW_GROUP_FEATURE_MISMATCH".into());
            }
            for ((low, high), (a, b)) in bundle.ranges.iter_mut().zip(b.ranges.iter().copied()) {
                *low = low.min(a);
                *high = high.max(b);
            }
            let stored = b.cutoffs.get(m.position).copied().unwrap_or(p.cutoff);
            let voting = if reference && p.ensemble == "EMca" {
                item.threshold.unwrap_or(stored)
            } else if p.auto_threshold {
                stored
            } else {
                p.cutoff
            };
            summary.last_mut().unwrap()["vote_cutoff"] = json!(voting);
            known_cuts &= item.threshold.is_some();
            reference_cuts.push(item.threshold.unwrap_or(stored));
            bundle.cutoffs.push(voting);
            sources.push(ensemble_review::Source {
                dir: item.dir,
                fold: m.fold,
                algo: m.algo.clone(),
            });
            bundle.names.push(item.id);
            bundle.selected.push(bundle.fits.len());
            bundle
                .fits
                .push(cached.fits[m.position].take().ok_or("SDMFLOW_BAD_MEMBER")?);
            eligible.push(allow_weight);
            weighted_scores.push(item.score.unwrap_or(0.));
            priorities.push(item.priority);
        }
        let mut coeff = if p.factor() {
            vec![]
        } else {
            normalized_weights(&priorities, &eligible, p.weight_decay)?
        };
        // 参考误差指标采用最小值与最大值之和减去原值，再归一化。
        if reference && error_metric && p.weight_decay.is_none() && !weighted_scores.is_empty() {
            let lo = weighted_scores
                .iter()
                .copied()
                .fold(f64::INFINITY, f64::min);
            let hi = weighted_scores
                .iter()
                .copied()
                .fold(f64::NEG_INFINITY, f64::max);
            let flipped = weighted_scores
                .iter()
                .map(|&v| if hi == 0. { 1. } else { lo + (hi - v) })
                .collect::<Vec<_>>();
            coeff = normalized_weights(&flipped, &eligible, None)?;
        }
        if !priorities.is_empty()
            && p.binary()
            && known_cuts
            && (refit_metric || matches!(metric, "AUCroc" | "TSS"))
        {
            bundle.comparison = Some(Comparison {
                cuts: reference_cuts,
                rounded: sdmflow_engine::selection::reference_weights(
                    &priorities,
                    &eligible,
                    p.weight_decay,
                )?,
            });
        }
        let weighted = !coeff.is_empty();
        let active = !bundle.fits.is_empty() && (p.ensemble != "EMwmean" || weighted);
        let primary_weights = match p.ensemble.as_str() {
            "EMmean" | "EMca" if !bundle.names.is_empty() => {
                Some(vec![1. / bundle.names.len() as f64; bundle.names.len()])
            }
            "EMwmean" if weighted => Some(coeff.clone()),
            _ => None,
        };
        let mut j = 0;
        for item in &mut summary {
            if item["included"] == true {
                item["weight"] = json!(coeff.get(j));
                item["primary_weight"] = json!(primary_weights.as_ref().and_then(|w| w.get(j)));
                let contributes = p.ensemble != "EMwmean" || coeff.get(j).is_some_and(|w| *w > 0.);
                item["contributes"] = json!(contributes);
                if !eligible[j] {
                    item["weight_exclusion"] = json!("sre_auc");
                } else if !contributes {
                    item["weight_exclusion"] = json!("zero_weight");
                }
                j += 1;
            }
        }
        let effective = if p.ensemble == "EMwmean" {
            coeff.iter().filter(|&&x| x > 0.).count()
        } else {
            bundle.names.len()
        };
        let main_layer = if table::csv(&p.layers) || p.layers.is_empty() {
            "predictions.csv"
        } else if p.ensemble == "EMfreq" {
            "frequency.tif"
        } else if p.binary() {
            "probability.tif"
        } else {
            "prediction.tif"
        };
        let decision = json!({"requested":p.selection_dataset,"resolved":source,
            "scope":if metric=="user"{"user_scores"}else if p.selection_dataset=="biomod"{"catalog_before_filtering"}
                   else if source=="auto"{"per_member"}else{"explicit"},
            "catalog_members":datasets.total,"members_with_validation":datasets.validation,
            "group_candidates":summary.len(),"group_unavailable":summary.iter().filter(|r|r["exclusion"]=="unavailable").count()});
        let mut entry = json!({"dataset_decision":decision,"path":relative,"rule":rule,"group":group,"metric":metric,"method":p.ensemble,"active":active,
            "mode":if reference{"reference"}else{"absolute"},"threshold":p.score_threshold,"member_count":bundle.names.len(),"effective_members":effective,
            "primary":main_layer,"reason":if active{None}else if bundle.names.is_empty(){Some("no_member")}else{Some("no_weight")}});
        let mut report = json!({"dataset_decision":decision,"members":bundle.names,"selection":summary,"weights":coeff,"primary_weights":primary_weights,"weighted_available":weighted,
            "active":active,"metric":metric,"method":p.ensemble,"source":p.member_source,"group":group,"score_threshold":p.score_threshold,"weight_decay":p.weight_decay,
            "mode":entry["mode"],"rule":rule,"best_available":if error_metric{best}else{None},"effective_error_ceiling":if reference&&error_metric{best.zip(p.score_threshold).map(|(x,y)|x+y)}else{None},
            "primary":main_layer,"effective_members":effective,"primary_column":if p.ensemble=="EMfreq"{"frequency"}else{"ensemble"},
            "reference_comparison":bundle.comparison,"vote_cutoffs":bundle.cutoffs,
            "vote_cutoff_source": if reference && p.ensemble=="EMca" && known_cuts {"metric_calibration"}
                else if p.auto_threshold{"member_cutoff"}else{"project_cutoff"},
            "score_source":if refit_metric{"quantized_training_optimum_applied_to_selected_dataset"}else{"catalog_or_user"},
            "formal_weight_policy":"normalized_full_precision",
            "weight_decay_direction": match p.weight_decay {
                None=>"proportional",
                Some(d) if d<1.=>"lower_rank_first",
                Some(d) if d>1.=>"higher_rank_first",
                _=>"equal_positive_ranks"
            },
            "reference_weight_status": match &bundle.comparison {
                Some(c) if !c.rounded.is_empty()=>"available",
                Some(_) if weighted=>"unavailable_after_rounding",
                Some(_)=>"no_eligible_weight",
                None=>"not_applicable"
            },
            "reference_weight_policy":"score_3dp_positive_tied_power_mean_3dp_normalized_3dp","reason":entry["reason"]});
        if reference_roc {
            report["training_cutoff_rule"] =
                json!("pROC_closest_topleft_first_finite_required_for_EMca");
            let missing = !known_cuts
                || !active
                    && summary
                        .iter()
                        .any(|m| m["exclusion"] == "missing_training_cutoff");
            report["reference_vote_status"] = json!(if missing {
                "missing_training_cutoff"
            } else if active {
                "available"
            } else {
                "inactive"
            });
            if !known_cuts && weighted {
                report["reference_weight_status"] =
                    json!("computed_separately_for_reference_scores");
            }
        }
        fs::write(
            path.join("members.json"),
            serde_json::to_vec_pretty(&report)?,
        )?;
        projection::contrast::policy(&path, &report)?;
        if !active {
            results.groups.push(entry);
            continue;
        }
        bundle.weights = vec![1.; bundle.fits.len()];
        if p.binary() {
            bundle.reference = Some(coeff);
        } else if weighted {
            bundle.weights = coeff;
        }
        let mut stored = p.clone();
        if rule > 0 {
            stored.ensemble_rules = vec![EnsembleRule {
                method: p.ensemble.clone(),
                metric: metric.into(),
                threshold: p.score_threshold,
                mode: if reference { "reference" } else { "absolute" }.into(),
            }];
            stored.selection_metric = None;
            stored.score_threshold = None;
        }
        archive::write_model(&path, &stored, &bundle, "ensemble")?;
        projection::render_training(p, &bundle, &path, progress)?;
        let review = ensemble_review::write_budgeted(
            &path,
            p,
            &bundle,
            &sources,
            progress,
            &mut results.pooled,
        )?;
        projection::finish_training(&stored, &bundle, &path, Some(&sources), progress)?;
        entry["scores"] = review;
        results.groups.push(entry);
        archive::seal(&path, "audit.json", progress)?;
    }
    Ok(())
}

#[cfg(test)]
mod dataset_tests {
    use super::*;
    #[test]
    fn no_validation_anywhere_allows_a_catalog_calibration_fallback() {
        let mut audit = Datasets::default();
        let mut m = Member {
            algo: "CTA".into(),
            fold: 0,
            position: 0,
            directory: ".".into(),
            hash: String::new(),
            selection: Default::default(),
            other: BTreeMap::from([(
                "validation".into(),
                BTreeMap::from([("Accuracy".into(), None)]),
            )]),
        };
        audit.observe(&m);
        assert_eq!(audit.resolve("biomod", "Accuracy"), "calibration");
        assert_eq!(audit.resolve("biomod", "user"), "user");
        m.fold = 1;
        m.other
            .get_mut("validation")
            .unwrap()
            .insert("F1".into(), Some(0.));
        audit.observe(&m);
        assert_eq!(audit.resolve("biomod", "Accuracy"), "validation");
        assert_eq!(audit.resolve("auto", "Accuracy"), "auto");
        assert_eq!(audit.resolve("calibration", "Accuracy"), "calibration");
        assert_eq!(audit.resolve("evaluation", "Accuracy"), "evaluation");
        assert_eq!((audit.total, audit.validation), (2, 1));
    }
}
