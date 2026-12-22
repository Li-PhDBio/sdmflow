//! Offline inverse mapping of projected GeoTIFFs onto WGS84 pixel centers.
use super::{Grid, Layer, Result};
use proj4rs::{adaptors::transform_vertex_2d as transform, Proj};

pub(super) struct Projection {
    pub(super) epsg: u16,
    native: Grid,
    geo: Proj,
    meters: Proj,
}

impl Projection {
    pub(super) fn new(epsg: u16, native: Grid) -> Result<Self> {
        let definition = match epsg {
            3857 => "+proj=webmerc +datum=WGS84 +units=m".to_owned(),
            32601..=32660 | 32701..=32760 => format!(
                "+proj=utm +zone={} {} +datum=WGS84 +units=m",
                epsg % 100,
                if epsg >= 32701 { "+south" } else { "" }
            ),
            _ => return Err(format!("SDMFLOW_UNSUPPORTED_CRS: EPSG:{epsg}").into()),
        };
        let geo = Proj::from_proj_string("+proj=longlat +datum=WGS84")?;
        let meters = Proj::from_proj_string(&definition)?;
        Ok(Self {
            epsg,
            native,
            geo,
            meters,
        })
    }
    pub(super) fn bounds(&self) -> Result<Grid> {
        let g = &self.native;
        let (mut west, mut east, mut south, mut north) = (180f64, -180f64, 90f64, -90f64);
        for i in 0..=128 {
            let t = i as f64 / 128.;
            for (u, v) in [(t, 0.), (t, 1.), (0., t), (1., t)] {
                let x = g.x + u * g.width as f64 * g.dx;
                let y = g.y - v * g.height as f64 * g.dy;
                if !x.is_finite()
                    || !y.is_finite()
                    || match self.epsg {
                        3857 => x.abs() > 20037508.35 || y.abs() > 20037508.35,
                        _ => !(0. ..=1_000_000.).contains(&x) || !(0. ..=10_000_000.).contains(&y),
                    }
                {
                    return Err("SDMFLOW_CRS_DOMAIN: 投影坐标超出支持范围".into());
                }
                let (lon, lat) = transform(&self.meters, &self.geo, (x, y))?;
                let (lon, lat) = (lon.to_degrees(), lat.to_degrees());
                if !(-180. ..=180.).contains(&lon) || !(-90. ..=90.).contains(&lat) {
                    return Err("SDMFLOW_CRS_TRANSFORM".into());
                }
                let lon = if self.epsg == 3857 {
                    lon
                } else {
                    let central = (self.epsg % 100) as f64 * 6. - 183.;
                    central + super::longitude(lon - central)
                };
                west = west.min(lon);
                east = east.max(lon);
                north = north.max(lat);
                south = south.min(lat);
            }
        }
        if east <= west || north <= south || self.epsg != 3857 && east - west > 180. {
            return Err("SDMFLOW_CRS_EXTENT: 无效范围或跨越日期变更线".into());
        }
        Ok(Grid {
            width: g.width,
            height: g.height,
            x: super::longitude(west),
            y: north,
            dx: (east - west) / g.width as f64,
            dy: (north - south) / g.height as f64,
        })
    }
    fn cell(&self, lon: f64, lat: f64) -> Option<(f64, f64)> {
        let lon = super::longitude(lon);
        if self.epsg != 3857 {
            let mid = (self.epsg % 100) as f64 * 6. - 183.;
            if super::longitude(lon - mid).abs() > 90. {
                return None;
            }
        }
        let (x, y) = transform(
            &self.geo,
            &self.meters,
            (lon.to_radians(), lat.to_radians()),
        )
        .ok()?;
        let g = &self.native;
        let (u, v) = ((x - g.x) / g.dx, (g.y - y) / g.dy);
        if (0. ..g.width as f64).contains(&u) && (0. ..g.height as f64).contains(&v) {
            Some((u, v))
        } else {
            None
        }
    }
}
impl Layer {
    pub(super) fn projected_row(&mut self, y: u32, target: &Grid, linear: bool) -> Result<()> {
        let crs = self.projection.as_ref().ok_or("SDMFLOW_CRS_MISSING")?;
        let lat = target.y - (y as f64 + 0.5) * target.dy;
        let mut reads = Vec::with_capacity(target.width as usize * 2);
        self.aligned.fill(f64::NAN);
        for col in 0..target.width {
            let lon = target.x + (col as f64 + 0.5) * target.dx;
            let Some((u, v)) = crs.cell(lon, lat) else {
                continue;
            };
            if linear {
                let x = (u - 0.5).clamp(0., crs.native.width as f64 - 1.);
                let r = (v - 0.5).clamp(0., crs.native.height as f64 - 1.);
                reads.push((r.floor() as u32, col, x, 1. - r.fract()));
                if r.fract() > 0. {
                    reads.push((r.ceil() as u32, col, x, r.fract()));
                }
            } else {
                reads.push((v.floor() as u32, col, u.floor(), 1.));
            }
            self.aligned[col as usize] = 0.;
        }
        // Group requests by native row so a rotated scanline never re-decodes
        // a source strip for every destination pixel.
        reads.sort_unstable_by_key(|entry| entry.0);
        for (row, col, x, weight) in reads {
            let r = self.source_row(row)?;
            let value = r[x.floor() as usize] * (1. - x.fract()) + r[x.ceil() as usize] * x.fract();
            self.aligned[col as usize] += value * weight;
        }
        self.aligned_y = Some(y);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_projected_centers() {
        for (epsg, lon, lat, x, y) in [
            (3857, 1., 1., 111319.490793274, 111325.142866385),
            (32650, 117., 0., 500000., 0.),
            (32756, 153., 0., 500000., 10_000_000.),
        ] {
            let p = Projection::new(
                epsg,
                Grid {
                    width: 2,
                    height: 2,
                    x: x - 1.,
                    y: y + 1.,
                    dx: 1.,
                    dy: 1.,
                },
            )
            .unwrap();
            let (u, v) = p.cell(lon, lat).unwrap();
            assert!(
                (u - 1.).abs() < 1e-6 && (v - 1.).abs() < 1e-6,
                "{epsg} {u} {v}"
            );
        }
    }
}

#[cfg(test)]
mod metadata_tests {
    use super::*;
    use tiff::{
        encoder::{colortype::Gray32Float, TiffEncoder},
        tags::Tag,
    };
    #[test]
    fn reject_ambiguous_geokeys_and_incorrect_units() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("source.tif");
        for (n, extra) in [
            vec![3072, 0, 1, 32633],
            vec![3076, 0, 1, 9002],
            vec![3076, 34736, 1, 0],
            vec![1025, 0, 1, 2],
            vec![2048, 0, 1, 4269],
            vec![3076, 0, 2, 9001],
        ]
        .into_iter()
        .enumerate()
        {
            let mut keys = vec![1u16, 1, 0, 3, 1024, 0, 1, 1, 3072, 0, 1, 3857];
            keys.extend(extra);
            {
                let mut enc = TiffEncoder::new(std::fs::File::create(&file).unwrap()).unwrap();
                let mut img = enc.new_image::<Gray32Float>(2, 2).unwrap();
                img.encoder()
                    .write_tag(Tag::ModelPixelScaleTag, &[5., 5., 0.][..])
                    .unwrap();
                img.encoder()
                    .write_tag(Tag::ModelTiepointTag, &[0., 0., 0., 100., 100., 0.][..])
                    .unwrap();
                img.encoder()
                    .write_tag(Tag::GeoKeyDirectoryTag, keys.as_slice())
                    .unwrap();
                img.write_data(&[1., 2., 3., 4.]).unwrap();
            }
            assert!(Layer::open(&file).is_err(), "accepted ambiguous case {n}");
        }
    }

    #[test]
    fn reject_out_of_domain_extents() {
        let g = Grid {
            width: 4,
            height: 5,
            x: 0.,
            y: 0.,
            dx: 2.,
            dy: 1.,
        };
        assert!(Projection::new(32661, g.clone()).is_err());
        assert!(Projection::new(32700, g.clone()).is_err());
        assert!(Projection::new(32650, g.clone()).unwrap().bounds().is_err());
        assert!(Projection::new(3857, Grid { x: 20037508., ..g })
            .unwrap()
            .bounds()
            .is_err());
    }
}
