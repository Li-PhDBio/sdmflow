use super::*;
use archive::Member;
use sdmflow_engine::selection::reference_weights;
use serde_json::Value;

#[derive(Deserialize)]
struct Catalog {
    version: u8,
    members: Vec<Member>,
}

struct Candidate {
    id: String,
    path: PathBuf,
    member: Member,
    dataset: String,
    score: Option<f64>,
    threshold: Option<f64>,
    priority: f64,
    exclusion: Option<&'static str>,
}

pub(super) fn valid_names(p: &Project, model: &Bundle, audit: &Value) -> bool {
    let count = model.fits.len();
    if count > 128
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

fn select(
    p: &Project,
    m: &Member,
    metric: &str,
    id: &str,
) -> Result<(String, Option<f64>, Option<f64>, f64, Option<&'static str>)> {
    let dataset = match p.selection_dataset.as_str() {
        "auto" if m.fold == 0 => "calibration",
        "auto" => "validation",
        s => s,
    };
    let mut cut = None;
    let score = if metric == "user" {
        p.user_scores.get(id).copied()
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
    Ok((
        if metric == "user" { "user" } else { dataset }.into(),
        score,
        cut,
        weight,
        exclusion,
    ))
}

pub(super) fn generate(
    p: &Project,
    root: &Path,
    output: &Path,
    index: &[Value],
    progress: &Progress,
) -> Result<()> {
    let metric = p.selection_metric.as_deref().unwrap_or(p.keys().0);
    let mut groups = BTreeMap::<String, Vec<Candidate>>::new();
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
        let catalog: Catalog = serde_json::from_reader(std::io::BufReader::new(File::open(
            dir.join("catalog.json"),
        )?))?;
        if catalog.version != 1 {
            return Err("SDMFLOW_BAD_CATALOG".into());
        }
        for m in catalog.members {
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
            let file = if m.fold == 0 {
                dir.join("models.json")
            } else {
                dir.join("folds")
                    .join(format!("RUN{}", m.fold))
                    .join(&m.algo)
                    .join("models.json")
            };
            let (dataset, score, threshold, priority, exclusion) = select(p, &m, metric, &id)?;
            groups.entry(key).or_default().push(Candidate {
                id,
                path: file,
                member: m,
                dataset,
                score,
                threshold,
                priority,
                exclusion,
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
    let dest = output.join("ensembles");
    fs::create_dir(&dest)?;
    let mut included = 0;
    for (group, mut members) in groups {
        progress.step(format!("已拟合模型集成  {group}"))?;
        members.sort_by(|a, b| a.id.cmp(&b.id));
        let path = dest.join(&group);
        fs::create_dir(&path)?;
        let mut summary = Vec::new();
        let mut eligible = vec![];
        let mut priorities = vec![];
        let mut size = 0;
        let mut bundle = Bundle {
            version: 1,
            variables: vec![],
            fits: vec![],
            names: vec![],
            selected: vec![],
            cutoffs: vec![],
            weights: vec![],
            ranges: vec![],
            reference: None,
        };
        for item in members {
            let m = item.member;
            summary.push(json!({"name":item.id,"score":item.score,"dataset":item.dataset,"algorithm":m.algo,"training_cutoff":item.threshold,"included":item.exclusion.is_none(),"exclusion":item.exclusion,"model_sha256":m.hash}));
            if item.exclusion.is_some() {
                continue;
            }
            size += item.path.metadata()?.len();
            if size > 512 * 1024 * 1024 || bundle.names.len() >= 128 {
                return Err("SDMFLOW_GROUP_LIMIT".into());
            }
            if checksum(&item.path)? != m.hash {
                return Err("SDMFLOW_MEMBER_CHECKSUM".into());
            }
            let mut b: Bundle =
                serde_json::from_reader(std::io::BufReader::new(File::open(&item.path)?))?;
            if b.names.get(m.position) != Some(&m.algo) || b.fits.len() != b.names.len() {
                return Err("SDMFLOW_BAD_MEMBER".into());
            }
            if bundle.variables.is_empty() {
                bundle.variables = b.variables.clone();
                bundle.ranges = b.ranges.clone()
            } else if bundle.variables != b.variables {
                return Err("SDMFLOW_GROUP_FEATURE_MISMATCH".into());
            }
            for ((low, high), (a, b)) in bundle.ranges.iter_mut().zip(b.ranges) {
                *low = low.min(a);
                *high = high.max(b);
            }
            bundle.cutoffs.push(
                item.threshold
                    .or_else(|| b.cutoffs.get(m.position).copied())
                    .unwrap_or(p.cutoff),
            );
            bundle.names.push(item.id);
            bundle.selected.push(bundle.fits.len());
            bundle.fits.push(b.fits.swap_remove(m.position));
            eligible.push(m.algo != "SRE");
            priorities.push(item.priority);
        }
        let coeff = if priorities.is_empty() {
            Vec::new()
        } else {
            reference_weights(&priorities, &eligible, p.weight_decay)?
        };
        let weighted = if p.binary() {
            !coeff.is_empty()
        } else {
            !p.factor() && priorities.iter().sum::<f64>() > 0.
        };
        let active = !bundle.fits.is_empty() && (p.ensemble != "EMwmean" || weighted);
        let reported = if p.binary() {
            coeff.clone()
        } else if weighted {
            let total = priorities.iter().sum::<f64>();
            priorities.iter().map(|x| x / total).collect::<Vec<_>>()
        } else {
            vec![]
        };
        let report = json!({"members":bundle.names,"selection":summary,"weights":reported,"weighted_available":weighted,
            "active":active,"metric":metric,"method":p.ensemble,"source":p.member_source,"group":group,"score_threshold":p.score_threshold,"weight_decay":p.weight_decay});
        fs::write(
            path.join("members.json"),
            serde_json::to_vec_pretty(&report)?,
        )?;
        if !active {
            continue;
        }
        bundle.weights = vec![1.; bundle.fits.len()];
        if p.binary() {
            bundle.reference = Some(coeff)
        } else if priorities.iter().sum::<f64>() > 0. {
            bundle.weights = priorities;
        }
        archive::write_model(&path, p, &bundle, "ensemble")?;
        let current = path.join("current");
        project(p, &bundle, &p.layers, &current, None, progress)?;
        for (name, paths) in &p.scenarios {
            project(
                p,
                &bundle,
                paths,
                &path.join(name),
                Some(&current),
                progress,
            )?;
        }
        archive::seal(&path, "audit.json", progress)?;
        included += 1;
    }
    if included == 0 {
        return Err("SDMFLOW_NO_SELECTED_MEMBERS".into());
    }
    Ok(())
}
