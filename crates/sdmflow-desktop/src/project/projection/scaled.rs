//! Presentation copies of final, unscaled predictions. No downstream calculation
//! consumes these files, including the distinction between member and ensemble
//! rounding in BIOMOD_EnsembleForecasting.
use super::*;
use tiff::encoder::colortype::{ColorType, GrayI16};

#[derive(Clone, Copy)]
enum Scale {
    Thousand,
    Decimal(f64),
}
pub(super) fn validate(p: &Project) -> Result<()> {
    if p.projection_on_0_1000
        && (!p.binary() && p.response != "relative" || p.projection_digits.is_some())
    {
        return Err(
            "SDMFLOW_PROJECTION_SCALE: 千分制只支持二元、仅出现或相对丰度，不能同时指定小数位数"
                .into(),
        );
    }
    if let Some(n) = p.projection_digits {
        if n > 9 || !matches!(p.response.as_str(), "count" | "abundance") {
            return Err("SDMFLOW_PROJECTION_SCALE: 只有计数和丰度支持 0 到 9 位小数".into());
        }
    }
    Ok(())
}

impl Scale {
    fn round(self, x: f64, round_away: bool) -> Result<f64> {
        if !x.is_finite() {
            return Err("SDMFLOW_PROJECTION_SCALE: 无效数值".into());
        }
        match self {
            Self::Thousand => {
                if !(0.0..=1.).contains(&x) {
                    return Err(
                        "SDMFLOW_PROJECTION_SCALE: 输入已超出 0 到 1，无法生成千分制副本".into(),
                    );
                }
                let y = x * 1000.;
                Ok(if round_away {
                    y.round()
                } else {
                    y.round_ties_even()
                })
            }
            Self::Decimal(factor) => {
                let x = x.max(0.);
                if factor == 1. {
                    return Ok(if round_away {
                        x.round()
                    } else {
                        x.round_ties_even()
                    });
                }
                let scaled = x * factor;
                if scaled >= 2_f64.powi(53) {
                    return Ok(x);
                }
                if round_away {
                    return Ok(scaled.round() / factor);
                }
                // R compares distances to the neighboring decimal values in
                // the original domain. Multiplication alone changes 2.675.
                let i = scaled.floor();
                let lo = i / factor;
                let hi = scaled.ceil() / factor;
                let (down, up) = (x - lo, hi - x);
                Ok(if down > up || down == up && i % 2. != 0. {
                    hi
                } else {
                    lo
                })
            }
        }
    }
}

#[derive(Default)]
struct Counts {
    valid: u64,
    missing: u64,
    negative_to_zero: u64,
}
impl Counts {
    fn convert(&mut self, x: f64, scale: Scale, round_away: bool) -> Result<f64> {
        self.valid += 1;
        self.negative_to_zero += u64::from(x < 0.);
        scale.round(x, round_away)
    }
}

fn table_copy(
    folder: &Path,
    columns: &[String],
    scale: Scale,
    progress: &Progress,
) -> Result<Counts> {
    let mut source = csv::Reader::from_path(folder.join("predictions.csv"))?;
    let mut header = vec!["row".to_owned()];
    header.extend_from_slice(columns);
    let indices = table::columns(&header, source.headers()?)?;
    let mut dest = csv::Writer::from_path(folder.join("scaled/predictions.csv"))?;
    dest.write_record(header)?;
    let mut counts = Counts::default();
    let mut row = csv::StringRecord::new();
    for (i, record) in source.records().enumerate() {
        if i % 500 == 0 {
            progress.check()?;
        }
        let record = record?;
        row.clear();
        row.push_field(&record[indices[0]]);
        for &idx in &indices[1..] {
            if record[idx].is_empty() {
                counts.missing += 1;
                row.push_field("");
            } else {
                let x = record[idx].parse()?;
                row.push_field(&counts.convert(x, scale, false)?.to_string());
            }
        }
        dest.write_record(&row)?;
    }
    dest.flush()?;
    Ok(counts)
}
fn grid_copy<C: ColorType>(
    folder: &Path,
    columns: &[String],
    scale: Scale,
    progress: &Progress,
    primary_away: bool,
    cast: fn(f64) -> C::Inner,
) -> Result<Counts>
where
    C::Inner: Copy + From<i16>,
    [C::Inner]: tiff::encoder::TiffValue,
{
    let mut counts = Counts::default();
    for (idx, name) in columns.iter().enumerate() {
        let round_away = idx + 1 < columns.len() || primary_away;
        let file = format!("{name}.tif");
        let mut src = Layer::open(&folder.join(&file))?;
        let g = src.grid.clone();
        let dest = folder.join("scaled").join(file);
        ranges::typed_grid::<C>(&dest, &g, progress, |y, row| {
            for (cell, &x) in row.iter_mut().zip(src.row(y)?) {
                if x.is_finite() {
                    *cell = cast(counts.convert(x, scale, round_away)?);
                } else {
                    counts.missing += 1;
                }
            }
            Ok(())
        })?;
    }
    Ok(counts)
}

pub(super) fn write(
    folder: &Path,
    p: &Project,
    b: &Bundle,
    grid: bool,
    progress: &Progress,
) -> Result<Option<Value>> {
    validate(p)?;
    let scale = if p.projection_on_0_1000 {
        Scale::Thousand
    } else if let Some(n) = p.projection_digits {
        Scale::Decimal(10_f64.powi(i32::from(n)))
    } else {
        return Ok(None);
    };
    // Pick only the exact member names and main prediction. Never walk the
    // directory for other layers: masks and diagnostics have different units.
    let primary = if !grid {
        "ensemble"
    } else if p.binary() {
        "probability"
    } else {
        "prediction"
    };
    let mut columns = b.names.clone();
    columns.push(primary.into());
    let target = folder.join("scaled");
    fs::create_dir(&target)?;
    // terra::round handles member grids and decimal output. For a multi-model
    // mean, median, weighted mean or vote, the package instead uses scalar
    // R round() inside terra::app; a single raster is passed through as-is.
    let primary_away = grid && (!p.projection_on_0_1000 || b.selected.len() == 1);
    let (counts, storage, files) = if grid {
        let (counts, storage) = match scale {
            Scale::Thousand => (
                grid_copy::<GrayI16>(folder, &columns, scale, progress, primary_away, |x| {
                    x as i16
                })?,
                "Int16",
            ),
            Scale::Decimal(_) => (
                grid_copy::<Gray32Float>(folder, &columns, scale, progress, primary_away, |x| {
                    x as f32
                })?,
                "Float32",
            ),
        };
        (
            counts,
            storage,
            columns
                .iter()
                .map(|name| format!("{name}.tif"))
                .collect::<Vec<_>>(),
        )
    } else {
        (
            table_copy(folder, &columns, scale, progress)?,
            "CSV",
            vec!["predictions.csv".to_string()],
        )
    };
    let bytes = files.iter().try_fold(0u64, |n, file| {
        fs::metadata(target.join(file)).map(|meta| n + meta.len())
    })?;
    let mode = if p.projection_on_0_1000 {
        "on_0_1000"
    } else {
        "digits"
    };
    let report = json!({
        "valid":counts.valid,"missing":counts.missing,"negative_to_zero":counts.negative_to_zero,
        "schema":1,"mode":mode,"response":p.response,"basis":"final_unscaled_predictions",
        "storage":storage,"source_storage":if grid {"Float32"} else {"CSV"},
        "rounding":if grid {"half_away_from_zero"} else {"ties_even"},
        "primary_rounding":if primary_away {"half_away_from_zero"} else {"ties_even"},
        "multiplier":if p.projection_on_0_1000 {1000} else {1},"digits":p.projection_digits,
        "nodata":grid.then_some(-9999),"columns":columns,"primary":primary,"files":files,"data_bytes":bytes
    });
    save(&target.join("manifest.json"), &report)?;
    Ok(Some(
        json!({"manifest":"scaled/manifest.json","mode":mode,"storage":storage,"data_bytes":bytes}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn negative_counts_are_clipped_and_scores_are_not_silently_rescaled() {
        let mut counts = Counts::default();
        for round_away in [true, false] {
            assert_eq!(
                counts
                    .convert(-0.7, Scale::Decimal(100.), round_away)
                    .unwrap(),
                0.
            );
            for invalid in [-0.1, 1.0001, 500., f64::NAN, f64::INFINITY] {
                assert!(Scale::Thousand.round(invalid, round_away).is_err());
            }
            assert!(Scale::Decimal(1.).round(f64::NAN, round_away).is_err());
        }
        assert_eq!(counts.negative_to_zero, 2);
    }
}
