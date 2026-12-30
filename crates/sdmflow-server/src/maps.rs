//! Render a bounded raster view and sample exactly the displayed grid.
use crate::{
    App,
    error::{Fault, Result, blocking},
};
use axum::{
    Json,
    extract::{Path as Id, Query, State},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sdmflow_desktop::atlas::{Atlas, Viewport};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
pub struct MapRequest {
    layer: usize,
    width: usize,
    height: usize,
    zoom: Option<f64>,
    x: Option<f64>,
    y: Option<f64>,
    px: Option<usize>,
    py: Option<usize>,
}
// One immutable view per server. A pointer move reuses the last frame instead of
// decoding every strip in a GeoTIFF. Never hold the lock while reading a layer.
#[derive(Clone, Default)]
pub struct Views(std::sync::Arc<std::sync::Mutex<Option<LastView>>>);
struct LastView {
    key: (PathBuf, usize, usize, usize, [u64; 3]),
    frame: std::sync::Arc<sdmflow_desktop::atlas::Frame>,
}
impl Views {
    fn frame(
        &self,
        root: &Path,
        q: &MapRequest,
    ) -> Result<std::sync::Arc<sdmflow_desktop::atlas::Frame>> {
        let zoom = q.zoom.unwrap_or(1.);
        let (x, y) = (q.x.unwrap_or(0.5), q.y.unwrap_or(0.5));
        if !(1.0..=48.).contains(&zoom)
            || !(0.0..=1.).contains(&x)
            || !(0.0..=1.).contains(&y)
            || q.width > 4096
            || q.height > 4096
        {
            return Err(Fault::bad(
                "SDMFLOW_VIEWPORT",
                "请检查缩放范围、地图宽高和中心点",
            ));
        }
        let key = (
            root.to_owned(),
            q.layer,
            q.width,
            q.height,
            [x.to_bits(), y.to_bits(), zoom.to_bits()],
        );
        if let Some(view) = self.0.lock().unwrap().as_ref().filter(|v| v.key == key) {
            return Ok(view.frame.clone());
        }
        let atlas = Atlas::scan(root)?;
        let entry = atlas.entries.get(q.layer).ok_or_else(Fault::missing)?;
        let mut view = Viewport::default();
        view.zoom_at(zoom, 0.5, 0.5);
        view.pan((x - 0.5) * zoom, (y - 0.5) * zoom);
        let frame = std::sync::Arc::new(view.read(&entry.path, q.width, q.height)?);
        *self.0.lock().unwrap() = Some(LastView {
            key,
            frame: frame.clone(),
        });
        Ok(frame)
    }
}
pub(super) fn png_uri(width: usize, height: usize, pixels: &[u32]) -> Result<String> {
    let mut png_buf = Vec::new();
    let mut encoder = png::Encoder::new(&mut png_buf, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut rgb = Vec::with_capacity(pixels.len() * 3);
    for pixel in pixels {
        rgb.extend_from_slice(&pixel.to_be_bytes()[1..]);
    }
    encoder
        .write_header()
        .map_err(Fault::internal)?
        .write_image_data(&rgb)
        .map_err(Fault::internal)?;
    Ok(format!(
        "data:image/png;base64,{}",
        STANDARD.encode(png_buf)
    ))
}
fn render(root: &Path, views: &Views, q: MapRequest) -> Result<Json<Value>> {
    let frame = views.frame(root, &q)?;
    if q.px.is_some() || q.py.is_some() {
        let cell =
            q.px.zip(q.py)
                .and_then(|(x, y)| frame.probe(x, y))
                .ok_or_else(|| Fault::bad("SDMFLOW_PIXEL", "取值点不在当前画面内"))?;
        let caption = cell.value.and_then(|v| frame.kind.label(v));
        return Ok(Json(
            json!({"probe":{"lon":cell.lon,"lat":cell.lat,"row":cell.row,"col":cell.col,"value":cell.value,"label":caption}}),
        ));
    }
    let (cols, rows) = frame.shape();
    Ok(Json(
        json!({"image":png_uri(frame.width,frame.height,&frame.pixels)?,
        "legend":frame.legend(),"min":frame.min,"max":frame.max,"width":frame.width,
        "height":frame.height,"cols":cols,"rows":rows,"kind":format!("{:?}",frame.kind)}),
    ))
}
pub async fn map(
    State(s): State<App>,
    Id(id): Id<String>,
    Query(q): Query<MapRequest>,
) -> Result<Json<Value>> {
    s.queue.completed(&id)?;
    let root = s.store.result(&id)?;
    let guard = s
        .readers
        .clone()
        .acquire_owned()
        .await
        .map_err(Fault::internal)?;
    blocking(move || {
        let _guard = guard;
        render(&root, &s.views, q)
    })
    .await
}

#[derive(Deserialize)]
pub struct Regions {
    layer: usize,
    zones: String,
}

pub async fn regions(
    State(s): State<App>,
    Id(id): Id<String>,
    Query(q): Query<Regions>,
) -> Result<Json<Value>> {
    s.queue.completed(&id)?;
    let root = s.store.result(&id)?;
    let guard = s
        .readers
        .clone()
        .acquire_owned()
        .await
        .map_err(Fault::internal)?;
    blocking(move || {
        let _guard = guard;
        let zones = s.store.input_file(&q.zones)?;
        let atlas = Atlas::scan(&root)?;
        let layer = atlas.entries.get(q.layer).ok_or_else(Fault::missing)?;
        let table = sdmflow_desktop::regions::zonal_summary(&layer.path, &zones)?;
        Ok(Json(table))
    })
    .await
}
