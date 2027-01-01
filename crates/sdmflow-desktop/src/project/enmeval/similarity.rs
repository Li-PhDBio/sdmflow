//! Per-partition environmental comparisons. Unlike a prediction, MESS must
//! evaluate the original values before any clamping or model transform.
use super::*;
use maps::Continuous;

pub(super) type Surfaces = Vec<(String, Continuous)>;

fn histogram(scores: &[f64]) -> Vec<Value> {
    let lo = scores.iter().copied().fold(0., f64::min);
    let mut ranges = Vec::new();
    for (low, high, count) in [(lo, 0., 10usize), (0., 100., 20)] {
        if low == high {
            continue;
        }
        for i in 0..count {
            let edge = |k: usize| low + (high - low) * (k as f64 / count as f64);
            let a = edge(i);
            let b = edge(i + 1);
            let n = scores
                .iter()
                .filter(|&&v| v >= a && (v < b || (b == 100. && v == 100.)))
                .count();
            ranges.push(json!({"lo":a,"hi":b,"count":n}));
        }
    }
    ranges
}
struct Site<'a> {
    row: &'a Record,
    fold: usize,
    role: &'static str,
}

impl Study<'_> {
    fn sites(&self) -> Vec<Site<'_>> {
        let test = self.options.partitions == "testing";
        let mut rows = Vec::new();
        for &row in &self.occurrences {
            rows.push(Site {
                row,
                role: "occurrences",
                fold: if test { 1 } else { row.fold },
            })
        }
        for &row in &self.background {
            rows.push(Site {
                row,
                role: "background",
                fold: row.fold,
            })
        }
        if test {
            for &row in &self.validation {
                rows.push(Site {
                    row,
                    role: "testing",
                    fold: 2,
                })
            }
        }
        rows
    }

    pub(super) fn similarity(&self, p: &Project) -> Result<(Surfaces, Value)> {
        let o = self.options;
        if !o.mess {
            return Ok((vec![], Value::Null));
        }
        let reference = if o.mess_reference == "background" {
            &self.background
        } else {
            &self.occurrences
        };
        let fit = |r: &[Vec<f64>]| Continuous::new(self.names, &p.categorical, r);
        let all = reference.iter().map(|r| r.x.clone()).collect::<Vec<_>>();
        let mut surfaces = vec![("MESS".to_owned(), fit(&all)?)];
        let skip = match o.partitions.as_str() {
            "none" => Some("无分区，仅计算整个研究区的环境相似性"),
            "jackknife" => Some("留一法每组只有一个发生点，不计算分区相似性"),
            _ if o.mess_reference == "background" && reference.iter().all(|r| r.fold == 0) => {
                Some("背景未分区，只有全域背景相似性")
            }
            _ => None,
        };
        if let Some(reason) = skip {
            return Ok((
                surfaces,
                json!({"status":"skipped","reason":reason,"groups":[],"reference":o.mess_reference}),
            ));
        }
        let sites = self.sites();
        let count = if o.partitions == "testing" {
            2
        } else {
            self.folds.len()
        };
        if count.saturating_mul(sites.len()) > 5_000_000 || count > 256 {
            return Ok((
                surfaces,
                json!({"status":"skipped","reason":"分区环境比较超出 500 万行或 256 组","groups":[],"reference":o.mess_reference}),
            ));
        }
        let mut output = csv::Writer::from_path(self.stage.join("env_similarity.csv"))?;
        output.write_record(["partition", "mess", "role", "source_row", "original_fold"])?;
        let mut summary = Vec::new();
        let mut ok = 0;
        for k in 1..=count {
            self.progress
                .step(format!("ENMeval · 分区环境相似性 {k}/{count}"))?;
            let held = sites
                .iter()
                .filter(|s| s.fold == k && (s.role == o.mess_reference || s.role == "testing"))
                .map(|s| s.row.x.clone())
                .collect::<Vec<_>>();
            let model = match fit(&held) {
                Ok(v) => v,
                Err(message) => {
                    summary.push(
                        json!({"fold":k,"reason":message,"reference_n":held.len(),"n":0,"bins":[]}),
                    );
                    continue;
                }
            };
            let mut values = Vec::with_capacity(sites.len());
            for site in sites.iter().filter(|s| s.fold != k) {
                if values.len() % 2048 == 0 {
                    self.progress.check()?
                }
                let mess = model.score(&site.row.x)?;
                output.serialize((k, mess, site.role, site.row.source, site.fold))?;
                values.push(mess);
            }
            summary.push(json!({"fold":k,"reference_n":held.len(),"n":values.len(),
                "outside":values.iter().filter(|&&v|v<0.).count(),"bins":histogram(&values),
                "min":values.iter().copied().reduce(f64::min),"max":values.iter().copied().reduce(f64::max)}));
            if o.mess_maps {
                surfaces.push((format!("MESS_fold{k:03}"), model))
            }
            ok += 1;
        }
        output.flush()?;
        Ok((
            surfaces,
            json!({"status":if ok==count{"ok"}else{"partial"},"reference":o.mess_reference,"groups":summary}),
        ))
    }
}
