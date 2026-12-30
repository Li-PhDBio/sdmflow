//! Lossless scanline rectangles of the final mask. Adjacent rectangles are distinct features.
use super::*;

const LIMIT: usize = 8192;
#[derive(Default)]
pub(super) struct Outline {
    rects: Vec<[usize; 4]>,
    previous: BTreeMap<(usize, usize), usize>,
    too_many: bool,
}

impl Outline {
    pub fn feed(&mut self, y: usize, row: &[f32]) {
        if self.too_many {
            return;
        }
        let mut current = BTreeMap::new();
        let mut x = 0;
        while x < row.len() {
            if row[x] != 1. {
                x += 1;
                continue;
            }
            let left = x;
            while x < row.len() && row[x] == 1. {
                x += 1;
            }
            let id = if let Some(&id) = self.previous.get(&(left, x)) {
                self.rects[id][3] = y + 1;
                id
            } else {
                if self.rects.len() >= LIMIT {
                    self.too_many = true;
                    return;
                }
                self.rects.push([left, y, x, y + 1]);
                self.rects.len() - 1
            };
            current.insert((left, x), id);
        }
        self.previous = current;
    }

    pub fn save(&self, g: &Grid, dir: &Path) -> Result<bool> {
        if self.too_many {
            return Ok(false);
        }
        let mut features = Vec::new();
        for &[left, top, right, bottom] in &self.rects {
            let north = g.y - top as f64 * g.dy;
            let south = g.y - bottom as f64 * g.dy;
            let west = crate::longitude(g.x + left as f64 * g.dx);
            let east = west + (right - left) as f64 * g.dx;
            for (a, b) in [(west, east.min(180.)), (-180., east - 360.)] {
                if b <= a {
                    continue;
                }
                if features.len() >= LIMIT {
                    return Ok(false);
                }
                features.push(json!({"type":"Feature","properties":{"mask":1},"geometry":{
                    "type":"Polygon","coordinates":[[[a,south],[b,south],[b,north],[a,north],[a,south]]]
                }}));
            }
        }
        let data = json!({"type":"FeatureCollection","features":features});
        fs::write(dir.join("area.geojson"), serde_json::to_vec(&data)?)?;
        Ok(true)
    }
}
