use super::*;

/// An ENMeval background can be a second table with independent row numbers.
/// No pseudoabsence generation and no duplicate removal against presences.
pub(super) fn append(
    p: &Project,
    taxon: &str,
    samples: &mut Samples,
    progress: &Progress,
) -> Result<Vec<(usize, &'static str)>> {
    let Some(path) = p.enmeval.as_ref().and_then(|o| o.background_file.as_ref()) else {
        return Ok(vec![]);
    };
    if samples.rows.iter().any(|r| r.y != 1.) {
        return Err("SDMFLOW_ENM_PRESENCE_FILE: 已单独提供背景，发生表不能混入零标签".into());
    }
    if path == &p.observations || p.evaluation.as_ref() == Some(path) {
        return Err("SDMFLOW_ENM_BACKGROUND_FILE: 背景、发生和测试表必须独立".into());
    }
    let mut bg = p.clone();
    bg.observations = path.clone();
    bg.cv = "enm_background".into();
    bg.thin_km = 0.;
    bg.env_filter.clear();
    bg.env_keep = "first".into();
    bg.env_seed = None;
    bg.evaluation = None;
    if let Some(o) = bg.enmeval.as_mut() {
        o.taxon = Some(taxon.into())
    }
    let mut dropped = Vec::new();
    let mut rows = if bg.layers.is_empty() {
        table::observations(&bg, &mut dropped, progress, &mut Default::default())?
    } else {
        let mut data = Data::open(&bg.layers, &bg)?;
        sample(
            &bg,
            &mut data,
            &mut dropped,
            progress,
            &HashSet::new(),
            &mut Default::default(),
        )?
    };
    if rows.iter().any(|r| r.y != 0.) {
        return Err("SDMFLOW_ENM_BACKGROUND_FILE: 背景表不能含有发生记录".into());
    }
    samples.rows.append(&mut rows);
    Ok(dropped)
}

/// Check the original declared groups only when filtering could have erased one.
/// Otherwise a removed highest-numbered fold would reduce K without a gap.
pub(super) fn check_groups(
    p: &Project,
    data: &Samples,
    bg: &[(usize, &'static str)],
    groups: &[usize],
    progress: &Progress,
) -> Result<()> {
    let o = p.enmeval.as_ref().ok_or("SDMFLOW_ENM_OPTIONS")?;
    let sources = [
        (Some(&p.observations), data.dropped.as_slice()),
        (o.background_file.as_ref(), bg),
    ];
    for (path, removed) in sources {
        let Some(path) = path else { continue };
        let lines = removed
            .iter()
            .filter(|(_, reason)| *reason != "unselected")
            .map(|(line, _)| *line)
            .collect::<HashSet<_>>();
        if lines.is_empty() {
            continue;
        }
        let mut reader = csv::ReaderBuilder::new()
            .trim(csv::Trim::All)
            .from_path(path)?;
        let header = reader.headers()?;
        let key = format!("fold{}", p.cv_column);
        let index = header
            .iter()
            .position(|s| s.eq_ignore_ascii_case(&key))
            .or_else(|| {
                header
                    .iter()
                    .position(|s| s.eq_ignore_ascii_case("fold") || s == "折号")
            })
            .ok_or("SDMFLOW_ENM_GROUP")?;
        for (i, row) in reader.records().enumerate() {
            if i % 1024 == 0 {
                progress.check()?
            }
            let row = row?;
            if !lines.contains(&(i + 2)) {
                continue;
            }
            let group = row[index].parse::<usize>()?;
            if group > 0 && !groups.contains(&group) {
                return Err(format!("SDMFLOW_ENM_GROUP_REMOVED: 分组 {group} 在去重或缺失值处理后已无有效发生记录，请复核分组设计").into());
            }
        }
    }
    Ok(())
}
