use super::*;
use sdmflow_engine::geometry::{Polygon, Region};

const INVALID: &str =
    "SDMFLOW_AREA_POLYGON: 需要经纬度 GeoJSON Polygon、MultiPolygon 或其 Feature 集合";

fn list(v: &Value) -> Result<&[Value]> {
    v.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| INVALID.into())
}

fn coordinate(v: &Value) -> Result<Point> {
    let xy = list(v)?;
    if !(2..=3).contains(&xy.len()) {
        return Err(INVALID.into());
    }
    let lon = xy[0].as_f64().ok_or(INVALID)?;
    if !(-360. ..=360.).contains(&lon) {
        return Err(INVALID.into());
    }
    Ok(Point::new(
        crate::longitude(lon),
        xy[1].as_f64().ok_or(INVALID)?,
    )?)
}

#[derive(Default)]
struct Reader {
    vertices: usize,
    polygons: Vec<Polygon>,
}

impl Reader {
    fn push(&mut self, coords: &Value) -> Result<()> {
        let mut rings = Vec::new();
        for r in list(coords)? {
            let coords = list(r)?;
            self.vertices += coords.len();
            if self.vertices > 4096 || rings.len() >= 128 || self.polygons.len() >= 128 {
                return Err(
                    "SDMFLOW_AREA_LIMIT: 超过 4096 顶点、128 个面或单面 128 条环的上限".into(),
                );
            }
            if coords.len() < 4 {
                return Err(INVALID.into());
            }
            rings.push(coords.iter().map(coordinate).collect::<Result<Vec<_>>>()?);
        }
        self.polygons.push(Polygon::checked(rings)?);
        Ok(())
    }

    fn visit(&mut self, v: &Value, depth: usize) -> Result<()> {
        if depth > 2 {
            return Err(INVALID.into());
        }
        if let Some(crs) = v.get("crs") {
            let name = crs["properties"]["name"].as_str().unwrap_or("");
            if !matches!(
                name,
                "urn:ogc:def:crs:OGC:1.3:CRS84" | "EPSG:4326" | "urn:ogc:def:crs:EPSG::4326"
            ) {
                return Err("SDMFLOW_AREA_POLYGON_CRS: 请使用 WGS84 经度、纬度坐标".into());
            }
        }
        match v["type"].as_str() {
            Some("Polygon") => self.push(&v["coordinates"])?,
            Some("MultiPolygon") => {
                for item in list(&v["coordinates"])? {
                    self.push(item)?;
                }
            }
            Some("Feature") => self.visit(&v["geometry"], depth + 1)?,
            Some("FeatureCollection") => {
                for item in list(&v["features"])? {
                    self.visit(item, depth + 1)?;
                }
            }
            _ => return Err(INVALID.into()),
        }
        Ok(())
    }
}

pub(super) fn region(v: &Value) -> Result<Region> {
    let mut reader = Reader::default();
    reader.visit(v, 0)?;
    if reader.polygons.is_empty() {
        return Err(INVALID.into());
    }
    Ok(Region::Polygons(reader.polygons, 0.))
}
