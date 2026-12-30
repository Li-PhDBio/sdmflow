//! Geographic primitives for the SDM workflow. Input and angular calculations use degrees.
#[path = "geometry_variogram.rs"]
pub mod variogram;
use crate::background::NearestPresence;

pub const DISTANCE_RADIUS_KM: f64 = 6378.137;
const EPS: f64 = 1e-11;
const POLYGON_ERROR: &str = "SDMFLOW_AREA_POLYGON: 环未闭合、退化、自交或孔洞位置无效";
const HULL_ERROR: &str = "SDMFLOW_AREA_DEGENERATE: 每组至少需要三个不共线的不同发生点";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub lon: f64,
    pub lat: f64,
}

impl Point {
    pub fn new(lon: f64, lat: f64) -> Result<Self, String> {
        if !(-180.0..=180.0).contains(&lon) || !(-90.0..=90.0).contains(&lat) {
            return Err("SDMFLOW_GEO_COORDINATES: 需要 WGS84 十进制经纬度".into());
        }
        Ok(Self {
            lon: if lon == 180. { -180. } else { lon },
            lat,
        })
    }

    fn near(mut self, origin: f64) -> Self {
        if (self.lon - origin).abs() > 180. {
            self.lon = origin + (self.lon - origin + 180.).rem_euclid(360.) - 180.;
        }
        self
    }

    pub fn distance(self, other: Self) -> f64 {
        let dy = ((self.lat - other.lat).to_radians() * 0.5).sin();
        let dx = ((self.lon - other.lon).to_radians() * 0.5).sin();
        let h = dy * dy + self.lat.to_radians().cos() * other.lat.to_radians().cos() * dx * dx;
        2. * DISTANCE_RADIUS_KM * h.clamp(0., 1.).sqrt().asin()
    }

    fn bearing(self, b: Self) -> f64 {
        let (sin, cos) = (b.lon - self.lon).to_radians().sin_cos();
        let (sa, ca) = self.lat.to_radians().sin_cos();
        let (sb, cb) = b.lat.to_radians().sin_cos();
        (sin * cb).atan2(ca * sb - sa * cb * cos)
    }
}

fn turn(a: Point, b: Point, c: Point) -> f64 {
    (b.lon - a.lon) * (c.lat - a.lat) - (c.lon - a.lon) * (b.lat - a.lat)
}

fn on_line(a: Point, b: Point, c: Point) -> bool {
    turn(a, b, c).abs() <= EPS
        && c.lon >= a.lon.min(b.lon) - EPS
        && c.lon <= a.lon.max(b.lon) + EPS
        && c.lat >= a.lat.min(b.lat) - EPS
        && c.lat <= a.lat.max(b.lat) + EPS
}

fn intersects(a: Point, b: Point, c: Point, d: Point) -> bool {
    if on_line(a, b, c) || on_line(a, b, d) || on_line(c, d, a) || on_line(c, d, b) {
        return true;
    }
    turn(a, b, c) * turn(a, b, d) < 0. && turn(c, d, a) * turn(c, d, b) < 0.
}

fn edges(points: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    points
        .iter()
        .copied()
        .zip(points.iter().copied().cycle().skip(1))
}

fn half(it: impl Iterator<Item = Point>) -> Vec<Point> {
    let mut stack = Vec::new();
    for p in it {
        while stack.len() > 1 {
            let n = stack.len();
            if turn(stack[n - 2], stack[n - 1], p) > EPS {
                break;
            }
            stack.pop();
        }
        stack.push(p);
    }
    stack.pop();
    stack
}

// Work on the short continuous longitude axis, not the entire planet between +179 and -179.
fn unwrap_local(points: &mut [Point], origin: f64) -> Result<(), String> {
    let (mut west, mut east) = (f64::INFINITY, f64::NEG_INFINITY);
    for point in points {
        *point = point.near(origin);
        west = west.min(point.lon);
        east = east.max(point.lon);
    }
    if east - west >= 180. - EPS {
        return Err(
            "SDMFLOW_AREA_EXTENT: 单个多边形经度跨度须小于 180°，请拆分区域或使用分组".into(),
        );
    }
    Ok(())
}

fn valid_ring(r: &[Point]) -> bool {
    if r.len() < 3 {
        return false;
    }
    let mut twice_area = 0.;
    for (i, (a, b)) in edges(r).enumerate() {
        if a == b {
            return false;
        }
        twice_area += turn(r[0], a, b);
        let c = r[(i + 2) % r.len()];
        if on_line(a, b, c) || on_line(b, c, a) {
            return false;
        }
        for (j, (c, d)) in edges(r).enumerate().skip(i + 2) {
            if i == 0 && j + 1 == r.len() {
                continue;
            }
            if intersects(a, b, c, d) {
                return false;
            }
        }
    }
    twice_area.abs() > EPS
}

fn inside(r: &[Point], p: Point) -> bool {
    let mut hit = false;
    for (a, b) in edges(r) {
        if on_line(a, b, p) {
            return true;
        }
        if (a.lat > p.lat) != (b.lat > p.lat) && (turn(a, b, p) > 0.) == (b.lat > a.lat) {
            hit = !hit;
        }
    }
    hit
}

fn rings_intersect(a: &[Point], b: &[Point]) -> bool {
    edges(a).any(|(p, q)| edges(b).any(|(x, y)| intersects(p, q, x, y)))
}

pub struct Polygon {
    exterior: Vec<Point>,
    holes: Vec<Vec<Point>>,
}

impl Polygon {
    pub fn hull(mut points: Vec<Point>) -> Result<Self, String> {
        let origin = points.first().ok_or(HULL_ERROR)?.lon;
        unwrap_local(&mut points, origin)?;
        points.sort_by(|p, q| p.lon.total_cmp(&q.lon).then(p.lat.total_cmp(&q.lat)));
        points.dedup();
        let mut exterior = half(points.iter().copied());
        exterior.extend(half(points.iter().rev().copied()));
        if exterior.len() < 3 {
            return Err(HULL_ERROR.into());
        }
        Ok(Self {
            exterior,
            holes: vec![],
        })
    }

    pub fn checked(mut rings: Vec<Vec<Point>>) -> Result<Self, String> {
        let origin = rings
            .first()
            .and_then(|r| r.first())
            .ok_or(POLYGON_ERROR)?
            .lon;
        if rings.iter().map(Vec::len).sum::<usize>() > 4096 {
            return Err("SDMFLOW_AREA_LIMIT".into());
        }
        for r in &mut rings {
            if r.len() < 4 || r.first() != r.last() {
                return Err(POLYGON_ERROR.into());
            }
            r.pop();
            unwrap_local(r, origin)?;
            if !valid_ring(r) {
                return Err(POLYGON_ERROR.into());
            }
        }
        let exterior = rings.remove(0);
        for (i, hole) in rings.iter().enumerate() {
            if !inside(&exterior, hole[0]) || rings_intersect(&exterior, hole) {
                return Err(POLYGON_ERROR.into());
            }
            for prev in &rings[..i] {
                if rings_intersect(prev, hole) || inside(prev, hole[0]) || inside(hole, prev[0]) {
                    return Err(POLYGON_ERROR.into());
                }
            }
        }
        Ok(Self {
            exterior,
            holes: rings,
        })
    }

    fn covers(&self, p: Point) -> bool {
        let p = p.near(self.exterior[0].lon);
        inside(&self.exterior, p) && !self.holes.iter().any(|hole| inside(hole, p))
    }

    fn cost(&self) -> usize {
        self.exterior.len() + self.holes.iter().map(Vec::len).sum::<usize>()
    }
}

fn edge_distance(p: Point, a: Point, b: Point) -> f64 {
    let angle = a.distance(p) / DISTANCE_RADIUS_KM;
    let bearing = a.bearing(p) - a.bearing(b);
    let along = (angle.sin() * bearing.cos()).atan2(angle.cos()) * DISTANCE_RADIUS_KM;
    if along <= 0. || along >= a.distance(b) {
        return a.distance(p).min(b.distance(p));
    }
    (angle.sin() * bearing.sin()).clamp(-1., 1.).asin().abs() * DISTANCE_RADIUS_KM
}

pub enum Region {
    Polygons(Vec<Polygon>, f64),
    Points(NearestPresence, f64),
    Bounds {
        west: f64,
        south: f64,
        span: f64,
        north: f64,
    },
}

impl Region {
    pub fn bounds([west, south, east, north]: [f64; 4]) -> Result<Self, String> {
        if !(-360. ..=360.).contains(&west)
            || !(-360. ..=360.).contains(&east)
            || (east - west).abs() > 360.
            || !(-90. ..=90.).contains(&south)
            || !(-90. ..=90.).contains(&north)
            || south >= north
        {
            return Err("SDMFLOW_AREA_BOUNDS: 范围须按西、南、东、北输入有效经纬度".into());
        }
        let span = if east > west {
            east - west
        } else {
            (east - west).rem_euclid(360.)
        };
        if span == 0. {
            return Err("SDMFLOW_AREA_DEGENERATE: 经度跨度为零".into());
        }
        Ok(Self::Bounds {
            west,
            south,
            span,
            north,
        })
    }
    pub fn point_buffer(points: &[(f64, f64)], km: f64) -> Result<Self, String> {
        Ok(Self::Points(NearestPresence::new(points)?, km))
    }
    pub fn covers(&self, p: Point) -> bool {
        match self {
            Self::Points(index, km) => index.km(p.lon, p.lat) <= *km,
            Self::Bounds {
                west,
                south,
                span,
                north,
            } => p.lat >= *south && p.lat <= *north && (p.lon - *west).rem_euclid(360.) <= *span,
            Self::Polygons(polys, km) => polys.iter().any(|poly| {
                poly.covers(p)
                    || *km > 0. && edges(&poly.exterior).any(|(a, b)| edge_distance(p, a, b) <= *km)
            }),
        }
    }
    pub fn cost(&self) -> usize {
        match self {
            Self::Polygons(v, km) => {
                v.iter().map(Polygon::cost).sum::<usize>() * if *km > 0. { 8 } else { 1 }
            }
            Self::Points(..) => 8,
            Self::Bounds { .. } => 1,
        }
    }
}
