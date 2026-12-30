//! Spherical, area-weighted pixel-centre means on the intersection of both masks.
use super::{field, json, Grid, Path, Result, Value};

pub(super) const RADIUS_KM: f64 = 6371.0088;
const EPS: f64 = 1e-12;

#[derive(Default)]
struct Sum {
    value: f64,
    residual: f64,
}

impl Sum {
    // Compensation matters for nearly opposing or very large symmetric regions.
    fn add(&mut self, term: f64) {
        let y = term - self.residual;
        let next = self.value + y;
        self.residual = (next - self.value) - y;
        self.value = next;
    }
}

#[derive(Default)]
struct Moment {
    cells: u64,
    area: Sum,
    x: Sum,
    y: Sum,
    z: Sum,
}

impl Moment {
    fn add(&mut self, xyz: [f64; 3], area: f64) {
        self.cells += 1;
        self.area.add(area);
        self.x.add(xyz[0]);
        self.y.add(xyz[1]);
        self.z.add(xyz[2]);
    }

    fn location(&self) -> Location {
        let (x, y, z) = (self.x.value, self.y.value, self.z.value);
        let horizontal = x.hypot(y);
        let norm = horizontal.hypot(z);
        if self.cells == 0 {
            return Location::missing("empty");
        }
        if norm <= EPS * self.area.value {
            return Location::missing("vector_cancelled");
        }
        if horizontal <= EPS * norm {
            // A pole has a well-defined position, but no unique longitude.
            return Location {
                status: "pole",
                lon: None,
                lat: Some(90. * z.signum()),
                unit: Some([0., 0., z.signum()]),
            };
        }
        let lon = y.atan2(x).to_degrees();
        let lon = if (lon.abs() - 180.).abs() < EPS {
            -180.
        } else {
            lon
        };
        Location {
            status: "ok",
            lon: Some(lon),
            lat: Some(z.atan2(horizontal).to_degrees()),
            unit: Some([x / norm, y / norm, z / norm]),
        }
    }
}

struct Location {
    status: &'static str,
    lon: Option<f64>,
    lat: Option<f64>,
    unit: Option<[f64; 3]>,
}

impl Location {
    fn missing(status: &'static str) -> Self {
        Self {
            status,
            lon: None,
            lat: None,
            unit: None,
        }
    }
}

#[derive(Default)]
pub(super) struct Pair {
    longitude: Vec<(f64, f64)>,
    from: Moment,
    to: Moment,
}

impl Pair {
    pub(super) fn new(g: &Grid) -> Self {
        let longitude = (0..g.width)
            .map(|col| (g.x + (f64::from(col) + 0.5) * g.dx).to_radians().sin_cos())
            .collect();
        Self {
            longitude,
            ..Self::default()
        }
    }

    pub(super) fn row(&mut self, latitude: f64, area: f64) -> impl FnMut(usize, bool, bool) + '_ {
        let (sin_lat, cos_lat) = latitude.to_radians().sin_cos();
        let radial = area * cos_lat;
        let vertical = area * sin_lat;
        move |col, from, to| {
            if !from && !to {
                return;
            }
            let (sin_lon, cos_lon) = self.longitude[col];
            let xyz = [radial * cos_lon, radial * sin_lon, vertical];
            if from {
                self.from.add(xyz, area);
            }
            if to {
                self.to.add(xyz, area);
            }
        }
    }

    pub(super) fn report(&self, ordinal: bool, common: Option<u64>) -> Value {
        let unavailable = match common {
            None => Some("different_grid"),
            Some(0) => Some("no_common_cells"),
            _ => None,
        };
        let location = |m: &Moment| unavailable.map_or_else(|| m.location(), Location::missing);
        let a = location(&self.from);
        let b = location(&self.to);
        let status = unavailable.unwrap_or_else(|| pair_status(&a, &b));
        let (distance, bearing, reason) = movement(&a, &b);
        let valid = unavailable.is_none();
        json!({
            "method":"spherical_area_weighted_unit_vector",
            "sphere_radius_km": RADIUS_KM,
            "basis": if ordinal {"nonzero_occupancy"} else {"binary_occupancy"},
            "status":status,"common_cells":common,
            "from_status":a.status,"to_status":b.status,
            "from_cells":valid.then_some(self.from.cells),"to_cells":valid.then_some(self.to.cells),
            "from_km2":valid.then_some(self.from.area.value),"to_km2":valid.then_some(self.to.area.value),
            "from_lon":a.lon,"from_lat":a.lat,"to_lon":b.lon,"to_lat":b.lat,
            "distance_km":distance,"bearing_deg":bearing,"bearing_status":reason
        })
    }
}

fn pair_status(a: &Location, b: &Location) -> &'static str {
    match (a.status, b.status) {
        ("empty", "empty") => "empty_both",
        ("vector_cancelled", "vector_cancelled") => "cancelled_both",
        ("empty", "vector_cancelled") | ("vector_cancelled", "empty") => "undefined_both",
        ("empty", _) => "empty_from",
        (_, "empty") => "empty_to",
        ("vector_cancelled", _) => "cancelled_from",
        (_, "vector_cancelled") => "cancelled_to",
        _ => "ok",
    }
}

fn movement(from: &Location, to: &Location) -> (Option<f64>, Option<f64>, &'static str) {
    let (Some([x, y, z]), Some([u, v, w])) = (from.unit, to.unit) else {
        return (None, None, "undefined");
    };
    let cross = (y * w - z * v).hypot(z * u - x * w).hypot(x * v - y * u);
    let dot = x * u + y * v + z * w;
    if cross <= EPS {
        return if dot > 0. {
            (Some(0.), None, "coincident")
        } else {
            (Some(std::f64::consts::PI * RADIUS_KM), None, "antipodal")
        };
    }
    let distance = Some(RADIUS_KM * cross.atan2(dot));
    if from.lon.is_none() {
        return (distance, None, "pole");
    }
    // Components in the local tangent plane, both scaled by cos(start latitude).
    let east = x * v - y * u;
    let north = w * (x * x + y * y) - z * (x * u + y * v);
    let bearing = east.atan2(north).to_degrees().rem_euclid(360.);
    let bearing = if 360. - bearing < EPS { 0. } else { bearing };
    (distance, Some(bearing), "ok")
}

pub(super) fn export(dest: &Path, rows: &[Value]) -> Result<()> {
    let source = ["job", "from", "to", "target", "metric", "cutoff"];
    let fields = [
        "basis",
        "status",
        "common_cells",
        "from_status",
        "to_status",
        "from_cells",
        "to_cells",
        "from_km2",
        "to_km2",
        "from_lon",
        "from_lat",
        "to_lon",
        "to_lat",
        "distance_km",
        "bearing_deg",
        "bearing_status",
        "sphere_radius_km",
    ];
    let mut table = csv::Writer::from_path(dest.join("centroids.csv"))?;
    table.write_record(source.into_iter().chain(fields).chain(["folder"]))?;
    for row in rows {
        let c = &row["centroid"];
        let values = source
            .iter()
            .map(|&key| field(&row[key]))
            .chain(fields.iter().map(|&key| field(&c[key])))
            .chain([field(&row["folder"])]);
        table.write_record(values)?;
    }
    table.flush()?;
    Ok(())
}
