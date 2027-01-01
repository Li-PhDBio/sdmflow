use super::{Point, Result};

type Axis = fn(&Point) -> f64;

pub(super) fn assign(
    points: &[Point],
    mut occ: Vec<usize>,
    orientation: &str,
    groups: &mut [usize],
) -> Result<()> {
    let x: Axis = |p| p.lon;
    let y: Axis = |p| p.lat;
    let (first, second) =
        match orientation {
            "lat_lon" => (y, x),
            "lon_lat" => (x, y),
            "lat_lat" => (y, y),
            "lon_lon" => (x, x),
            _ => return Err(
                "SDMFLOW_ENM_BLOCK_ORIENTATION: 分块方向须为 lat_lon、lon_lat、lat_lat 或 lon_lon"
                    .into(),
            ),
        };
    if occ.len() < 4 {
        return Err("SDMFLOW_ENM_BLOCK_COUNT: 四方分块至少需要 4 个存在点".into());
    }
    if points
        .iter()
        .any(|p| !p.lon.is_finite() || !p.lat.is_finite())
    {
        return Err("SDMFLOW_ENM_BLOCK_COORDINATES: 分块需要所有记录的有效坐标".into());
    }
    let (a, b, middle) = halves(&mut occ, points, first);
    // ENMeval reverses the upper half before the next stable sort. This
    // matters when multiple occurrences share the secondary coordinate.
    b.reverse();
    let lower = label(a, points, second, 1, groups);
    let upper = label(b, points, second, 3, groups);
    let parallel = matches!(orientation, "lat_lat" | "lon_lon");
    for (i, p) in points.iter().enumerate().filter(|(_, p)| !p.presence) {
        let (u, v) = (first(p), second(p));
        if parallel && u == middle && u == upper {
            return Err("SDMFLOW_ENM_BLOCK_TIE: 平行切线重合导致背景点重复归组，请更换方向".into());
        }
        // Strict and inclusive edges differ between the two halves.
        groups[i] = if u <= middle {
            1 + usize::from(if parallel { v > lower } else { v >= lower })
        } else {
            3 + usize::from(if parallel { v >= upper } else { v > upper })
        };
    }
    Ok(())
}

fn halves<'a>(
    ids: &'a mut [usize],
    points: &[Point],
    axis: Axis,
) -> (&'a mut [usize], &'a mut [usize], f64) {
    ids.sort_by(|&i, &j| axis(&points[i]).partial_cmp(&axis(&points[j])).unwrap());
    let m = ids.len().div_ceil(2);
    let cut = axis(&points[ids[m - 1]]).midpoint(axis(&points[ids[m]]));
    let (a, b) = ids.split_at_mut(m);
    (a, b, cut)
}

fn label(
    ids: &mut [usize],
    points: &[Point],
    axis: Axis,
    group: usize,
    groups: &mut [usize],
) -> f64 {
    let (a, b, boundary) = halves(ids, points, axis);
    for &i in a.iter() {
        groups[i] = group;
    }
    for &i in b.iter() {
        groups[i] = group + 1;
    }
    boundary
}
