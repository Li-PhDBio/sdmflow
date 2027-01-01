//! Unlabelled cells sampled from the study area independently of either
//! training or withheld occurrences. A user-supplied background takes priority.
use super::*;
use sdmflow_engine::{background::BackgroundRng, enm_partition::after_background};

const MAX_IN_MEMORY: u64 = 16_000_000;

pub(in crate::project) fn use_memory(p: &Project, g: &Grid) -> bool {
    p.cv == "enm"
        && p.response == "presence"
        && p.pseudo_absence == "random"
        && !p.reference_sampling
        && p.bias_layer.is_none()
        && p.priority_masks.is_empty()
        && g.height <= 100_000
        && u64::from(g.width) * u64::from(g.height) <= MAX_IN_MEMORY
}

/// Use raster-order reads even though the sampled IDs are randomized.
pub(in crate::project) fn draw(
    p: &Project,
    data: &mut Data,
    mut mask: Option<Layer>,
    rows: &mut Vec<Record>,
    progress: &Progress,
) -> Result<()> {
    let g = &data.grid;
    let mut ids = Vec::new();
    cells(&mut data.layers, g, |id, x| {
        if id % g.width == 0 {
            progress.check()?
        }
        if x.iter().any(|v| !v.is_finite()) {
            return Ok(());
        }
        if let Some(map) = mask.as_mut() {
            let v = map.row(id / g.width)?[(id % g.width) as usize];
            if !v.is_finite() || v <= 0. {
                return Ok(());
            }
        }
        ids.push(id);
        Ok(())
    })?;
    let mut stream = BackgroundRng::new(p.pa_seed.unwrap_or(p.seed))?;
    if (p.background as u64) < u64::from(g.width) * u64::from(g.height) {
        ids = stream.terra_memory(ids, g.width, g.y, g.dy, p.background)?;
    }
    let o = p.enmeval.as_ref().ok_or("SDMFLOW_ENM_OPTIONS")?;
    if o.partitions == "randomkfold" && p.pa_seed.is_none() {
        rows.sort_by_key(|r| r.source);
        let labels = after_background(&mut stream, rows.len(), o.kfolds)?;
        for (r, fold) in rows.iter_mut().zip(labels) {
            r.fold = fold
        }
    }
    let mut draws = ids.into_iter().enumerate().collect::<Vec<_>>();
    draws.sort_by_key(|(_, id)| *id);
    let mut chosen = Vec::with_capacity(draws.len());
    for (i, (order, id)) in draws.into_iter().enumerate() {
        if i % 512 == 0 {
            progress.check()?
        }
        let (lon, lat) = centre(g, id);
        let mut x = Vec::with_capacity(data.layers.len());
        for layer in &mut data.layers {
            x.push(layer.row(id / g.width)?[(id % g.width) as usize]);
        }
        chosen.push((
            order,
            Record {
                id,
                x,
                source: None,
                lon,
                lat,
                fold: 0,
                y: 0.,
                weight: 1.,
            },
        ));
    }
    chosen.sort_by_key(|(order, _)| *order);
    rows.extend(chosen.into_iter().map(|(_, row)| row));
    Ok(())
}

pub(super) fn describe(p: &Project) -> Result<&'static str> {
    if p.enmeval
        .as_ref()
        .is_some_and(|o| o.background_file.is_some())
    {
        return Ok("separate_table");
    }
    if p.response == "binary" || p.pseudo_absence == "user" {
        return Ok("labelled_table");
    }
    if p.bias_layer.is_some() {
        return Ok("survey_intensity");
    }
    if p.reference_sampling {
        return Ok("biomod2");
    }
    if p.layers.is_empty() {
        return Ok("candidate_table");
    }
    if p.pseudo_absence != "random" {
        return Ok("restricted_domain");
    }
    let template = p.template.as_ref().unwrap_or(&p.layers[0]);
    if use_memory(p, &Layer::open(template)?.grid) {
        Ok("terra_1_8_93_memory")
    } else {
        Ok("streaming_uniform_cells")
    }
}
