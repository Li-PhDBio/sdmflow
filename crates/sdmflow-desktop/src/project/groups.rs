use super::*;

pub(super) fn grouped(
    root: &Path,
    p: &Project,
    index: &[serde_json::Value],
    progress: &Progress,
) -> Result<()> {
    if p.em_by == "PA+run" {
        return Ok(());
    }
    let mut assignments = BTreeMap::<String, Vec<(String, usize)>>::new();
    for item in index {
        let directory = item["directory"].as_str().ok_or("缺少任务目录")?;
        let models: Vec<String> = serde_json::from_value(item["models"].clone())?;
        for (j, name) in models.iter().enumerate() {
            let group = match p.em_by.as_str() {
                "all" => "all".into(),
                "algo" => name.to_string(),
                "PA" => format!("PA{}", item["pa"]),
                "PA+algo" => format!("PA{}_{name}", item["pa"]),
                _ => return Err("集成分组无效".into()),
            };
            assignments
                .entry(group)
                .or_default()
                .push((directory.into(), j));
        }
    }
    let folder = root.join("ensembles");
    fs::create_dir(&folder)?;
    let mut groups = Vec::new();
    for (key, pairs) in assignments {
        let mut sources = vec![];
        let mut member_ids = vec![];
        progress.step(format!("组合预测  {key}"))?;
        let mut combined = Bundle {
            version: 1,
            reference: None,
            comparison: None,
            cutoffs: Vec::new(),
            names: Vec::new(),
            variables: Vec::new(),
            selected: Vec::new(),
            weights: Vec::new(),
            ranges: Vec::new(),
            fits: Vec::new(),
        };
        let mut last = String::new();
        let mut current: Option<Bundle> = None;
        let mut size = 0;
        for (directory, idx) in pairs {
            if last != directory {
                let file = root.join(&directory).join("models.json");
                size += file.metadata()?.len();
                if size > 512 * 1024 * 1024 {
                    return Err("SDMFLOW_GROUP_LIMIT: 单组模型超过 512 MiB".into());
                }
                current = Some(serde_json::from_slice(&fs::read(file)?)?);
                last = directory.clone();
            }
            let m = current.as_ref().ok_or("缺少组模型")?;
            if combined.variables.is_empty() {
                combined.variables = m.variables.clone();
                combined.ranges = m.ranges.clone();
            }
            if m.variables != combined.variables {
                return Err("分组的环境变量不一致".into());
            }
            if let Some(position) = m.selected.iter().position(|&x| x == idx) {
                for ((a, b), &(lo, hi)) in combined.ranges.iter_mut().zip(&m.ranges) {
                    *a = a.min(lo);
                    *b = b.max(hi);
                }
                combined.selected.push(combined.fits.len());
                combined.fits.push(m.fits[idx].clone());
                let (pa, rep) = directory.split_once("_RUN").ok_or("SDMFLOW_BAD_RUN")?;
                let id = if p.cv_repetitions > 1 {
                    format!("{pa}_CV{rep}_allRun_{}", m.names[idx])
                } else {
                    format!("{pa}_allRun_{}", m.names[idx])
                };
                member_ids.push(id);
                sources.push(ensemble_review::Source {
                    dir: root.join(&directory),
                    algo: m.names[idx].clone(),
                    fold: 0,
                });
                combined.names.push(format!("{directory}_{}", m.names[idx]));
                combined
                    .cutoffs
                    .push(m.cutoffs.get(idx).copied().unwrap_or(p.cutoff));
                combined.weights.push(m.weights[position]);
            }
        }
        if combined.fits.len() > 128 {
            return Err("SDMFLOW_GROUP_LIMIT: 单个投影组不得超过 128 个模型".into());
        }
        let dest = folder.join(&key);
        fs::create_dir(&dest)?;
        if combined.fits.is_empty() {
            fs::write(
                dest.join("excluded.json"),
                b"{\"reason\":\"no_selected_model\"}",
            )?;
            fs::write(
                dest.join("members.json"),
                serde_json::to_vec_pretty(
                    &json!({"active":false,"group":key,"members":[],"reason":"no_member"}),
                )?,
            )?;
            groups.push(json!({"rule":0,"group":key,"path":key,"metric":p.keys().0,"method":p.ensemble,"member_count":0,"active":false,"reason":"no_member"}));
            continue;
        }
        fs::write(
            dest.join("members.json"),
            serde_json::to_vec_pretty(
                &json!({"group":key,"members":combined.names,"weights":combined.weights,"basis":"full_refits","active":true,"method":p.ensemble,"member_ids":member_ids,"metric":p.keys().0}),
            )?,
        )?;
        archive::write_model(&dest, p, &combined, "ensemble")?;
        let base = dest.join("current");
        project(p, &combined, &p.layers, &base, None, progress)?;
        for (name, set) in &p.scenarios {
            project(p, &combined, set, &dest.join(name), Some(&base), progress)?;
        }
        let scores = ensemble_review::write(&dest, p, &combined, &sources, progress)?;
        let primary = if table::csv(&p.layers) || p.layers.is_empty() {
            "predictions.csv"
        } else if p.ensemble == "EMfreq" {
            "frequency.tif"
        } else if p.binary() {
            "probability.tif"
        } else {
            "prediction.tif"
        };
        groups.push(json!({"rule":0,"group":key,"path":key,"metric":p.keys().0,"method":p.ensemble,"member_count":combined.fits.len(),"primary":primary,"active":true,"scores":scores}));
        archive::seal(&dest, "audit.json", progress)?;
    }
    ensemble_review::index(&folder, &groups)
}

pub(super) fn independent(
    p: &Project,
    dir: &Path,
    rows: &[Record],
    train: &[Record],
    bundle: &Bundle,
) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let mut writer = csv::Writer::from_path(dir.join("external.csv"))?;
    let mut header = vec![
        "source_row".to_string(),
        "pixel_id".into(),
        "response".into(),
    ];
    header.extend(bundle.names.iter().cloned());
    header.push("ensemble".into());
    writer.write_record(header)?;
    let k = if p.factor() {
        1 + train.iter().map(|r| r.y as usize).max().unwrap_or(0)
    } else {
        2
    };
    let labels = rows.iter().map(|r| r.y).collect::<Vec<_>>();
    let mut preds = vec![vec![]; bundle.fits.len() + 1];
    let cuts = bundle.cuts(p.cutoff);
    for row in rows {
        let mut fields = vec![
            row.source.unwrap_or(0).to_string(),
            row.id.to_string(),
            row.y.to_string(),
        ];
        let mut scores = bundle
            .fits
            .iter()
            .map(|m| m.predict(&row.x))
            .collect::<Vec<_>>();
        let chosen = bundle
            .selected
            .iter()
            .map(|&j| scores[j])
            .collect::<Vec<_>>();
        scores.push(p.aggregate(&chosen, &bundle.weights, &cuts)?);
        for (i, v) in scores.iter().enumerate() {
            preds[i].push(*v);
            fields.push(v.to_string())
        }
        writer.write_record(fields)?;
    }
    writer.flush()?;
    let mut metrics = BTreeMap::new();
    for (j, scores) in preds.iter().enumerate() {
        metrics.insert(
            bundle
                .names
                .get(j)
                .map(String::as_str)
                .unwrap_or("ensemble"),
            p.measure(&labels, scores, k)?,
        );
    }
    fs::write(
        dir.join("external_metrics.json"),
        serde_json::to_vec_pretty(&metrics)?,
    )?;
    Ok(())
}
