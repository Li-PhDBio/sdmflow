//! Partition scores by dataset, measure and scale. For large reports, spill
//! compact (fit index, value) records and process one grouping at a time.
use super::*;
use std::io::{BufReader, Read, Seek};

#[derive(Default)]
struct Series {
    values: Vec<(usize, Option<f64>)>,
    spool: Option<BufWriter<File>>,
}

impl Series {
    fn record(&mut self, root: &Path, limit: usize, fit: usize, value: Option<f64>) -> Result<()> {
        if self.spool.is_none() && self.values.len() >= limit {
            let mut stream = BufWriter::new(tempfile::tempfile_in(root)?);
            for (id, v) in std::mem::take(&mut self.values) {
                Self::encode(&mut stream, id, v)?;
            }
            self.spool = Some(stream);
        }
        if let Some(stream) = &mut self.spool {
            Self::encode(stream, fit, value)?;
        } else {
            self.values.push((fit, value));
        }
        Ok(())
    }
    fn encode(stream: &mut BufWriter<File>, id: usize, value: Option<f64>) -> Result<()> {
        stream.write_all(&u32::try_from(id)?.to_le_bytes())?;
        stream.write_all(&value.unwrap_or(f64::NAN).to_le_bytes())?;
        Ok(())
    }

    fn visit(
        &mut self,
        progress: &Progress,
        mut add: impl FnMut(usize, Option<f64>),
    ) -> Result<()> {
        if let Some(writer) = &mut self.spool {
            writer.flush()?;
            let file = writer.get_mut();
            file.rewind()?;
            let length = file.metadata()?.len();
            if length % 12 != 0 {
                return Err("SDMFLOW_SUMMARY_TRUNCATED".into());
            }
            let mut reader = BufReader::with_capacity(256 * 1024, file);
            let mut bytes = [0u8; 12];
            for index in 0..length / 12 {
                if index % 32768 == 0 {
                    progress.check()?;
                }
                reader.read_exact(&mut bytes)?;
                let id = u32::from_le_bytes(bytes[..4].try_into()?) as usize;
                let value = f64::from_le_bytes(bytes[4..].try_into()?);
                add(id, (!value.is_nan()).then_some(value));
            }
        } else {
            for &(id, value) in &self.values {
                add(id, value);
            }
        }
        Ok(())
    }
}

struct Dimensions {
    by: &'static str,
    names: Vec<String>,
    // Indexed by fit, not by individual permutation.
    slots: Vec<usize>,
}
impl Dimensions {
    fn new(by: &'static str, fits: &[Group]) -> Self {
        let mut names = Vec::new();
        let mut lookup = BTreeMap::new();
        let slots = fits
            .iter()
            .map(|g| {
                let label = match by {
                    "algo" => g.model.clone(),
                    "PA" => g.pa.clone(),
                    "cv" => g.cv.clone(),
                    "run" => g.run.clone(),
                    "PA+algo" => format!("{} · {}", g.pa, g.model),
                    "run+algo" => format!("{} · {}", g.run, g.model),
                    _ => g.full.clone(),
                };
                *lookup.entry(label.clone()).or_insert_with(|| {
                    names.push(label);
                    names.len() - 1
                })
            })
            .collect();
        Self { by, names, slots }
    }
}

pub(super) fn summarize_table(
    root: &Path,
    importance: bool,
    progress: &Progress,
) -> Result<Groups> {
    summarize_with_limit(root, importance, progress, 8192)
}

fn summarize_with_limit(
    root: &Path,
    importance: bool,
    progress: &Progress,
    limit: usize,
) -> Result<Groups> {
    let (source, target, field, headers) = if importance {
        (
            "permutation.csv",
            "importance_summary.csv",
            "variable",
            &PERM[..],
        )
    } else {
        (
            "group_scores.csv",
            "evaluation_summary.csv",
            "metric",
            &SCORES[..],
        )
    };
    let mut reader = csv::Reader::from_path(root.join(source))?;
    if reader.headers()?.iter().ne(headers.iter().copied()) {
        return Err("SDMFLOW_SUMMARY_HEADER".into());
    }
    let mut columns = BTreeMap::<(String, String, String), Series>::new();
    let mut fits = Vec::<Group>::new();
    let mut last = None;
    for (i, record) in reader.records().enumerate() {
        if i % 512 == 0 {
            progress.check()?;
        }
        let record = record?;
        if !last.is_some_and(|index: usize| fits[index].full == record[0]) {
            fits.push(Group {
                full: record[0].into(),
                model: record[1].into(),
                run: record[2].into(),
                pa: record[3].into(),
                cv: record[4].into(),
            });
            last = Some(fits.len() - 1);
        }
        let (partition, metric, scale, raw) = if importance {
            ("all_records", &record[5], &record[8], &record[9])
        } else {
            (&record[5], &record[6], &record[7], &record[8])
        };
        let score = if raw.is_empty() {
            None
        } else {
            let value = raw.parse::<f64>()?;
            if !value.is_finite() {
                return Err("SDMFLOW_NONFINITE_STATISTIC".into());
            }
            Some(value)
        };
        columns
            .entry((partition.into(), metric.into(), scale.into()))
            .or_default()
            .record(root, limit, fits.len() - 1, score)?;
    }
    let dims = [
        "algo",
        "PA",
        "run",
        "cv",
        "PA+algo",
        "run+algo",
        "full.name",
    ]
    .map(|name| Dimensions::new(name, &fits));
    let mut output = writer(
        root,
        target,
        &[
            "scope",
            "group_by",
            "group",
            "partition",
            field,
            "scale",
            "count",
            "missing",
            "mean",
            "sd",
            "min",
            "q25",
            "median",
            "q75",
            "max",
        ],
    )?;
    let mut charts = Groups::new();
    for ((partition, metric, scale), mut series) in columns {
        for dim in &dims {
            let axis = dim.by;
            for scope in ["all", "full", "folds"] {
                if scope != "all" && matches!(axis, "run" | "run+algo" | "full.name") {
                    continue;
                }
                if scope == "full" && partition == "validation" {
                    continue;
                }
                progress.check()?;
                let mut groups = vec![Vec::new(); dim.names.len()];
                series.visit(progress, |id, score| {
                    if scope == "all" || fits[id].scope() == scope {
                        groups[dim.slots[id]].push(score);
                    }
                })?;
                for (index, (group, scores)) in dim.names.iter().zip(groups).enumerate() {
                    if index % 512 == 0 {
                        progress.check()?;
                    }
                    if scores.is_empty() {
                        continue;
                    }
                    let stats = Distribution::from_scores(&scores)?;
                    output.serialize((
                        scope,
                        axis,
                        group,
                        &partition,
                        &metric,
                        &scale,
                        stats.count,
                        stats.missing,
                        stats.mean,
                        stats.sd,
                        stats.min,
                        stats.q25,
                        stats.median,
                        stats.q75,
                        stats.max,
                    ))?;
                    if matches!(axis, "algo" | "PA" | "run" | "cv")
                        && (scope != "all" || axis == "run")
                    {
                        charts.insert(
                            Key {
                                scope,
                                by: axis,
                                group: group.clone(),
                                dataset: partition.clone(),
                                metric: metric.clone(),
                                scale: scale.clone(),
                            },
                            stats,
                        );
                    }
                }
            }
        }
    }
    output.flush()?;
    Ok(charts)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spilled_groups_are_equivalent_and_keep_nulls() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let mut csv = writer(root, "group_scores.csv", &SCORES).unwrap();
        for i in 0..40 {
            csv.serialize((
                format!("sample{i}"),
                "GLM",
                format!("RUN{}", i % 3 + 1),
                "PA1",
                "CV1",
                "validation",
                "TSS",
                "raw",
                (i % 5 != 0).then_some(i as f64 / 100.),
            ))
            .unwrap();
        }
        csv.flush().unwrap();
        drop(csv);
        let run = |limit| {
            let table = summarize_with_limit(root, false, &Progress::default(), limit).unwrap();
            let key = table
                .iter()
                .find(|(k, _)| k.scope == "folds" && k.by == "algo")
                .unwrap();
            assert_eq!((key.1.missing, key.1.count), (8, 32));
            fs::read(root.join("evaluation_summary.csv")).unwrap()
        };
        assert_eq!(run(100), run(3));
        assert_eq!(fs::read_dir(root).unwrap().count(), 2);
    }
}
