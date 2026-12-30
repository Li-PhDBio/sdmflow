use super::*;
use components::{decompose, Summary};

fn inputs(stage: &Path, group: &ClimateGroup) -> Result<(Grid, Vec<Layer>)> {
    let mut layers = Vec::new();
    for scene in group.scenarios.values() {
        for algo in &group.models {
            let image = Layer::open(&stage.join(scene).join(format!("{algo}.tif")))?;
            if image.projection.is_some() {
                return Err("SDMFLOW_CLIMATE_GRID: 投影输出必须为 EPSG:4326".into());
            }
            layers.push(image);
        }
    }
    let grid = layers.first().ok_or("SDMFLOW_CLIMATE_COUNT")?.grid.clone();
    if layers.iter().any(|l| l.grid != grid) {
        return Err(format!(
            "SDMFLOW_CLIMATE_GRID: {} 各情景输出网格不一致，请指定相同模板",
            group.name
        )
        .into());
    }
    let rows: u64 = layers
        .iter()
        .map(|l| l.chunk.1.min(grid.height) as u64)
        .sum();
    if (rows * 8 + OUTPUTS.len() as u64 * 4) * grid.width as u64 > MAX_BYTES {
        return Err("SDMFLOW_CLIMATE_LIMIT: 行缓存超出 128 MiB".into());
    }
    Ok((grid, layers))
}

fn consume(
    rows: &[&[f64]],
    out: &mut [Vec<f32>],
    group: &ClimateGroup,
    area: f64,
    summary: &mut Summary,
    progress: &Progress,
) -> Result<()> {
    let mut block = [0.; MAX_MEMBERS];
    let v = &mut block[..rows.len()];
    for line in &mut *out {
        line.fill(NODATA);
    }
    for x in 0..rows[0].len() {
        if x % 4096 == 0 {
            progress.check()?;
        }
        for (dst, line) in v.iter_mut().zip(rows) {
            *dst = line[x];
        }
        if v.iter().any(|x| !x.is_finite()) {
            continue;
        }
        let parts = decompose(v, group.scenarios.len(), group.models.len());
        let cell = summary.observe(parts, area)?;
        for (line, value) in out.iter_mut().zip(cell) {
            line[x] = value;
        }
    }
    Ok(())
}

fn stream(
    dest: &Path,
    group: &ClimateGroup,
    grid: &Grid,
    mut layers: Vec<Layer>,
    progress: &Progress,
) -> Result<Summary> {
    let mut files = OUTPUTS
        .iter()
        .map(|s| File::create(dest.join(format!("{s}.tif"))).map(BufWriter::new))
        .collect::<std::io::Result<Vec<_>>>()?;
    let mut encoders = files
        .iter_mut()
        .map(TiffEncoder::new)
        .collect::<tiff::TiffResult<Vec<_>>>()?;
    let mut images = Vec::new();
    for encoder in &mut encoders {
        let mut image = encoder.new_image::<Gray32Float>(grid.width, grid.height)?;
        image.rows_per_strip(1)?;
        let tags = image.encoder();
        tags.write_tag(Tag::ModelPixelScaleTag, &[grid.dx, grid.dy, 0.][..])?;
        tags.write_tag(Tag::ModelTiepointTag, &[0., 0., 0., grid.x, grid.y, 0.][..])?;
        tags.write_tag(
            Tag::GeoKeyDirectoryTag,
            &[
                1u16, 1, 0, 3, 1024, 0, 1, 2, 1025, 0, 1, 1, 2048, 0, 1, 4326,
            ][..],
        )?;
        tags.write_tag(Tag::GdalNodata, "-9999")?;
        images.push(image);
    }
    let mut summary = Summary::default();
    let mut lines = vec![vec![NODATA; grid.width as usize]; OUTPUTS.len()];
    for y in 0..grid.height {
        progress.check()?;
        let top = (grid.y - y as f64 * grid.dy).to_radians();
        let km = 6371.0088_f64.powi(2)
            * grid.dx.to_radians()
            * (top.sin() - (top - grid.dy.to_radians()).sin()).abs();
        let rows = layers
            .iter_mut()
            .map(|l| l.row(y))
            .collect::<Result<Vec<_>>>()?;
        consume(&rows, &mut lines, group, km, &mut summary, progress)?;
        for (img, values) in images.iter_mut().zip(&lines) {
            img.write_strip(values)?;
        }
    }
    for img in images {
        img.finish()?;
    }
    drop(encoders);
    for file in &mut files {
        file.flush()?;
    }
    Ok(summary)
}

#[derive(Default)]
pub(super) struct Budget {
    pub cells: u64,
    pub inputs: u64,
}

impl Budget {
    pub fn write(
        &mut self,
        stage: &Path,
        dir: &Path,
        group: &ClimateGroup,
        progress: &Progress,
    ) -> Result<Summary> {
        let (grid, layers) = inputs(stage, group)?;
        let n = grid.width as u64 * grid.height as u64;
        self.cells += n;
        self.inputs += n * layers.len() as u64;
        if self.cells > MAX_CELLS || self.inputs > MAX_INPUTS {
            return Err(
                "SDMFLOW_CLIMATE_LIMIT: 超过 5000 万组像元或 3 亿输入像元值，请分批运行".into(),
            );
        }
        fs::create_dir(dir)?;
        let stats = stream(dir, group, &grid, layers, progress)?;
        let metadata = json!({
            "outputs":OUTPUTS,"valid_pixels":stats.common,"share_valid_pixels":stats.common-stats.zeros,
            "output_epsg":4326,"width":grid.width,"height":grid.height,
            "extent":[grid.x,grid.y-grid.dy*grid.height as f64,grid.x+grid.dx*grid.width as f64,grid.y],
            "group":group,"metadata_source":"user_declared","nodata":NODATA
        });
        fs::write(
            dir.join("layers.json"),
            serde_json::to_vec_pretty(&metadata)?,
        )?;
        Ok(stats)
    }
}
