use super::*;

#[derive(Debug, serde::Serialize)]
pub struct StackValueError {
    pub code: &'static str,
    pub path: PathBuf,
    pub line: u64,
    pub column: usize,
    pub member: String,
    pub value: String,
    pub expected: String,
}

impl std::error::Error for StackValueError {}
impl std::fmt::Display for StackValueError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}: {} 第 {} 行第 {} 列（{}）的预测值 {:?} 无效，应为{}",
            self.code,
            self.path.display(),
            self.line,
            self.column,
            self.member,
            self.value,
            self.expected
        )
    }
}

fn stack_row(
    p: &Project,
    b: &Bundle,
    path: &Path,
    headers: &csv::StringRecord,
    indices: &[usize],
    row: &csv::StringRecord,
) -> Result<Vec<f64>> {
    let mut values = Vec::with_capacity(indices.len());
    for &k in indices {
        let v = row[k].parse::<f64>().unwrap_or(f64::NAN);
        let code = if archive::verify_values(p, &[v]).is_err() {
            "SDMFLOW_INVALID_PREDICTION"
        } else if projection::check_stack(p, b, &[v]).is_err() {
            "SDMFLOW_STACK_DOMAIN"
        } else {
            values.push(v);
            continue;
        };
        let expected = if p.binary() || p.response == "relative" {
            "[0, 1] 内的有限数值".into()
        } else if p.factor() {
            format!("[0, {}) 内的整数类别", b.classes)
        } else {
            "非负有限数值".into()
        };
        return Err(StackValueError {
            code,
            path: path.to_owned(),
            line: row.position().ok_or("SDMFLOW_BAD_STACK_ROW")?.line(),
            column: k + 1,
            member: headers[k].to_owned(),
            value: row[k].chars().take(120).collect(),
            expected,
        }
        .into());
    }
    Ok(values)
}

pub(super) fn csv(paths: &[PathBuf]) -> bool {
    paths.len() == 1
        && paths[0]
            .extension()
            .and_then(|v| v.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("csv"))
}
pub(super) fn columns(names: &[String], headers: &csv::StringRecord) -> Result<Vec<usize>> {
    let mut seen = std::collections::HashSet::new();
    names
        .iter()
        .map(|n| {
            let mut found = headers
                .iter()
                .enumerate()
                .filter(|(_, h)| n.eq_ignore_ascii_case(h));
            let col = found.next().ok_or_else(|| format!("缺少预测变量 {n}"))?.0;
            if found.next().is_some() {
                return Err(format!("变量列重复 {n}").into());
            }
            if !seen.insert(col) {
                return Err(format!("SDMFLOW_DUPLICATE_VARIABLE: 重复使用变量 {n}").into());
            }
            Ok(col)
        })
        .collect()
}
pub(super) fn read(row: &csv::StringRecord, indices: &[usize]) -> Result<Vec<f64>> {
    indices
        .iter()
        .map(|&k| {
            let v = row[k].parse::<f64>()?;
            if !v.is_finite() {
                return Err("环境变量必须是有限数值".into());
            }
            Ok(v)
        })
        .collect()
}
pub(super) fn observations(
    p: &Project,
    dropped: &mut Vec<(usize, &'static str)>,
    progress: &Progress,
    env_audit: &mut environment::Audit,
) -> Result<Vec<Record>> {
    let data = input(p, None, progress, dropped)?;
    let mut rows = thinning::filter(data.into_values(), p.thin_km, dropped, progress)?;
    *env_audit = environment::table(p, &mut rows, dropped, progress)?;
    if p.response == "presence" && p.pseudo_absence != "user" {
        if p.reference_sampling {
            return background::points(p, &p.table_columns, rows, progress);
        }
        let (mut obs, mut candidates): (Vec<_>, Vec<_>) = rows.into_iter().partition(|r| r.y == 1.);
        if candidates.is_empty() {
            return Err("无栅格时必须提供 response 为空或 NA 的候选背景行".into());
        }
        if p.pseudo_absence == "sre" {
            let env = Envelope::new(
                &obs.iter().map(|r| r.x.as_slice()).collect::<Vec<_>>(),
                p.sre_quantile,
            )?;
            candidates.retain(|r| env.predict(&r.x) == 0.);
        } else if p.pseudo_absence == "disk" {
            let mut filtered = Vec::new();
            for r in candidates {
                let mut d = f64::INFINITY;
                for (i, a) in obs.iter().enumerate() {
                    if i % 512 == 0 {
                        progress.check()?;
                    }
                    d = d.min(great_circle(r.lon, r.lat, a));
                    if d < p.min_km {
                        break;
                    }
                }
                if d >= p.min_km && p.max_km.is_none_or(|limit| d <= limit) {
                    filtered.push(r);
                }
            }
            candidates = filtered;
        }
        let mut seed = p.pa_seed.unwrap_or(p.seed);
        for i in (1..candidates.len()).rev() {
            candidates.swap(i, random(&mut seed) as usize % (i + 1));
        }
        candidates.truncate(p.background);
        obs.extend(candidates);
        obs.sort_by_key(|r| r.id);
        rows = obs;
    }
    Ok(rows)
}

pub(super) fn project(
    p: &Project,
    b: &Bundle,
    csvfile: &Path,
    dest: &Path,
    progress: &Progress,
) -> Result<Preview> {
    render(p, b, csvfile, dest, progress, None)
}
pub(super) fn render(
    p: &Project,
    b: &Bundle,
    csvfile: &Path,
    dest: &Path,
    progress: &Progress,
    stack: Option<&[String]>,
) -> Result<Preview> {
    if csvfile.metadata()?.len() > 128 * 1024 * 1024 {
        return Err("预测表超过 128 MiB".into());
    }
    let mut input = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_path(csvfile)?;
    let headers = input.headers()?.clone();
    let indices = columns(stack.unwrap_or(&b.variables), &headers)?;
    fs::create_dir(dest)?;
    let mut out = csv::Writer::from_path(dest.join("predictions.csv"))?;
    let mut header = vec!["row".to_string()];
    header.extend(b.names.clone());
    header.push("ensemble".into());
    if p.binary() {
        header.extend(["binary".into(), "filtered".into()]);
    }
    if p.factor() {
        header.push("frequency".into());
    }
    out.write_record(header)?;
    let thresholds = b.cuts(p.cutoff);
    let mut count = 0;
    for (i, row) in input.records().enumerate() {
        if i % 500 == 0 {
            progress.check()?
        }
        let row = row?;
        let pred = if stack.is_some() {
            stack_row(p, b, csvfile, &headers, &indices, &row)?
        } else {
            let x = read(&row, &indices)?;
            let values = b.fits.iter().map(|fit| fit.predict(&x)).collect::<Vec<_>>();
            archive::verify_values(p, &values)?;
            values
        };
        let kept = b.selected.iter().map(|&j| pred[j]).collect::<Vec<_>>();
        let value = match (&b.reference, p.ensemble.as_str()) {
            (Some(weights), "EMwmean") if !weights.is_empty() => {
                ensemble::weighted_prediction(&kept, weights, p.binary())?
            }
            _ if p.binary() && p.ensemble == "EMwmean" => {
                ensemble::weighted_prediction(&kept, &b.weights, true)?
            }
            _ => p.aggregate(&kept, &b.weights, &thresholds)?,
        };
        let mut values = vec![(i + 2).to_string()];
        values.extend(pred.iter().map(f64::to_string));
        values.push(value.to_string());
        if p.binary() {
            values.push(evaluation::threshold(value, p.cutoff, false).to_string());
            values.push(evaluation::threshold(value, p.cutoff, true).to_string());
        }
        if p.factor() {
            values.push(
                ensemble::vote(&kept.iter().map(|&v| v as usize).collect::<Vec<_>>())?
                    .1
                    .to_string(),
            )
        }
        out.write_record(values)?;
        count += 1;
    }
    if count == 0 {
        return Err("没有待预测记录".into());
    }
    out.flush()?;
    Ok(Preview {
        width: 0,
        height: 0,
        colors: vec![],
    })
}
