use super::{Point, Result};
use std::collections::HashMap;

// terra samples at most gridSampleN points within each cell and stratum.
// Refuse a truncated reference design rather than shift rows after sampling.
const MAX_PER_CELL: usize = 10_000;

pub(super) fn assign(
    method: &str,
    points: &[Point],
    factors: &[usize],
    groups: &mut [usize],
) -> Result<()> {
    if !(1..=2).contains(&factors.len())
        || factors.contains(&0)
        || (method == "checkerboard1" && factors.len() != 1)
        || (method == "checkerboard2" && factors.len() != 2)
    {
        return Err(
            "SDMFLOW_ENM_AGGREGATION: 基础棋盘需要一个正整数，分层棋盘需要两个正整数".into(),
        );
    }
    let mut bins = [0u8; 2];
    let mut occupancy = HashMap::new();
    for (i, p) in points.iter().enumerate() {
        let (row, col) = p
            .cell
            .ok_or_else(|| format!("SDMFLOW_ENM_CELL: 第 {} 条记录缺少有效栅格行列号", i + 1))?;
        let (r, c) = (row / factors[0], col / factors[0]);
        let fine = (r ^ c) & 1;
        let mut group = fine;
        if points.len() > MAX_PER_CELL {
            count(&mut occupancy, (p.presence, 0, r, c))?;
        }
        if let Some(&factor) = factors.get(1) {
            let (r, c) = (r / factor, c / factor);
            group = 2 * fine + ((r ^ c) & 1);
            if points.len() > MAX_PER_CELL {
                count(&mut occupancy, (p.presence, 1 + fine, r, c))?;
            }
        }
        groups[i] = group + 1;
        bins[usize::from(p.presence)] |= 1 << group;
    }
    if bins[1].count_ones() < 2 {
        return Err("SDMFLOW_ENM_CHECKERBOARD_BINS: 存在点仅覆盖一个棋盘组，请减小聚合尺度".into());
    }
    if bins[0] != bins[1] {
        return Err("SDMFLOW_ENM_CHECKERBOARD_BACKGROUND: 棋盘各组需同时具备存在点和背景点".into());
    }
    Ok(())
}

type Cell = (bool, usize, usize, usize);
fn count(map: &mut HashMap<Cell, usize>, cell: Cell) -> Result<()> {
    let n = map.entry(cell).or_default();
    *n += 1;
    if *n > MAX_PER_CELL {
        return Err(
            "SDMFLOW_ENM_GRID_SAMPLE: 每个聚合像元中每类样本最多 10000 条，请减小聚合尺度".into(),
        );
    }
    Ok(())
}
