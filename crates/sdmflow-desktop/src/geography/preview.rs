use super::*;

const MAX_POINTS: usize = 5000;
const NODATA: u32 = 0xe1e5e6;

#[derive(Debug)]
pub struct Preview {
    pub pixels: Vec<u32>,
    pub meta: Value,
}

fn markers(p: &Project, g: &Grid, progress: &Progress) -> Result<(usize, Vec<[f64; 2]>)> {
    if p.observations.as_os_str().is_empty() || p.response == "multiclass" {
        return Ok((0, vec![]));
    }
    let sites = Sites::open(&p.observations, Some(g), progress)?;
    let label = column(&sites.headers, RESPONSE)?;
    let mut points = Vec::new();
    let mut count = 0;
    let mut seed = p.seed.max(1);
    for (i, site) in sites.data.iter().enumerate() {
        if i % 512 == 0 {
            check(progress)?;
        }
        if !occurs(p, site, label)? {
            continue;
        }
        count += 1;
        let xy = [site.point.lon, site.point.lat];
        if points.len() < MAX_POINTS {
            points.push(xy);
            continue;
        }
        let slot = crate::random(&mut seed) as usize % count;
        if slot < MAX_POINTS {
            points[slot] = xy;
        }
    }
    Ok((count, points))
}

fn color(v: f64, low: f64, high: f64) -> u32 {
    if !v.is_finite() {
        return NODATA;
    }
    let t = if low == high {
        0.5
    } else {
        (v - low) / (high - low)
    };
    let tone = |a: f64, b: f64| (a + t * (b - a)).round() as u32;
    (tone(247., 6.) << 16) | (tone(239., 102.) << 8) | tone(197., 94.)
}

fn index(pixel: usize, n: usize, original: u32) -> usize {
    ((2 * pixel + 1) * original as usize) / (2 * n)
}

/// Full training extent sampled at preview pixel centers. Points retain the original locations.
pub fn landscape(p: &Project, width: usize, height: usize, progress: &Progress) -> Result<Preview> {
    check(progress)?;
    if !(1..=4096).contains(&width) || !(1..=4096).contains(&height) || width * height > 2_000_000 {
        return Err("SDMFLOW_MAP_SIZE: 预览每边 1 至 4096 像素，总像素不超过 200 万".into());
    }
    let mut land = Landscape::open(p)?;
    let layer = land
        .names
        .iter()
        .position(|v| !p.categorical.contains(v))
        .ok_or("SDMFLOW_GEO_LAYER: 绘制底图至少需要一层连续环境变量")?;
    let g = land.grid.clone();
    let (count, points) = markers(p, &g, progress)?;
    let columns: Vec<_> = (0..width).map(|x| index(x, width, g.width)).collect();
    let mut values = Vec::with_capacity(width * height);
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut valid = 0;
    for y in 0..height {
        check(progress)?;
        let band = land.row(index(y, height, g.height) as u32)?;
        for &x in &columns {
            let v = if band.valid(x) {
                band.layers[layer][x]
            } else {
                f64::NAN
            };
            if v.is_finite() {
                lo = lo.min(v);
                hi = hi.max(v);
                valid += 1;
            }
            values.push(v);
        }
    }
    let pixels = values.into_iter().map(|v| color(v, lo, hi)).collect();
    let meta = json!({
        "width":width,"height":height,"west":g.x,"south":g.y-g.dy*g.height as f64,
        "east":g.x+g.dx*g.width as f64,"north":g.y,"points":points,"count":count,
        "variable":land.names[layer],"min":lo.is_finite().then_some(lo),"max":hi.is_finite().then_some(hi),
        "sampled_valid_pixels":valid,"nodata_color":"#e1e5e6","epsg":4326,
        "point_limit":MAX_POINTS,"point_seed":p.seed.max(1),
        "marker_status":if p.response=="multiclass" {"unordered_response"}else if count==0 {"no_presences"}else{"ok"}
    });
    Ok(Preview { pixels, meta })
}
