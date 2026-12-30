//! Training-time coordinate selection and full one-hot encoding for L2
//! distances. Distinct factor codes never imply an ordered distance.
use super::MAX_COLUMNS;
use std::collections::BTreeSet;

#[derive(Debug)]
struct Field {
    source: usize,
    levels: Vec<i64>,
}

#[derive(Debug)]
pub struct Encoding {
    width: usize,
    fields: Vec<Field>,
    retained: Vec<String>,
    encoded: Vec<String>,
}

fn level(value: f64) -> Result<i64, String> {
    if !value.is_finite() || value.fract() != 0. || value.abs() > 9_007_199_254_740_991. {
        return Err("SDMFLOW_AOA_LEVEL: 分类变量需要可精确表示的整数编码".into());
    }
    Ok(value as i64)
}

impl Encoding {
    pub fn fit<'a>(
        names: &[String],
        keep: &[usize],
        categorical: &[String],
        rows: impl Iterator<Item = &'a [f64]>,
    ) -> Result<Self, String> {
        if keep.is_empty()
            || keep.len() > MAX_COLUMNS
            || keep.iter().any(|&i| i >= names.len())
            || keep.windows(2).any(|pair| pair[0] >= pair[1])
        {
            return Err("SDMFLOW_AOA_COLUMNS: 保留变量索引无效".into());
        }
        let mut levels: Vec<_> = keep
            .iter()
            .map(|&i| categorical.contains(&names[i]).then(BTreeSet::new))
            .collect();
        if levels.iter().any(Option::is_some) {
            for row in rows {
                if row.len() != names.len() {
                    return Err("SDMFLOW_AOA_ROW: 训练变量数量不符".into());
                }
                for (&j, codes) in keep.iter().zip(&mut levels) {
                    if let Some(codes) = codes {
                        codes.insert(level(row[j])?);
                        if codes.len() > MAX_COLUMNS {
                            return Err(width_error());
                        }
                    }
                }
            }
        }
        let mut fields = Vec::new();
        let mut retained = Vec::new();
        let mut encoded = Vec::new();
        for (&source, values) in keep.iter().zip(levels) {
            let name = &names[source];
            retained.push(name.clone());
            let codes = match values {
                Some(codes) if codes.len() < 2 => {
                    return Err(format!("SDMFLOW_AOA_LEVEL: {name} 的训练水平不足两类"))
                }
                Some(codes) => {
                    encoded.extend(codes.iter().map(|v| format!("{name}[{v}]")));
                    codes.into_iter().collect()
                }
                None => {
                    encoded.push(name.clone());
                    Vec::new()
                }
            };
            if encoded.len() > MAX_COLUMNS {
                return Err(width_error());
            }
            fields.push(Field {
                source,
                levels: codes,
            });
        }
        if encoded.iter().collect::<BTreeSet<_>>().len() != encoded.len() {
            return Err("SDMFLOW_AOA_COLUMNS: 编码列重名".into());
        }
        Ok(Self {
            width: names.len(),
            fields,
            retained,
            encoded,
        })
    }

    pub fn transform<'a>(
        &self,
        row: &[f64],
        buf: &'a mut [f64; MAX_COLUMNS],
    ) -> Result<&'a [f64], String> {
        if row.len() != self.width {
            return Err("SDMFLOW_AOA_ROW: 原始预测变量数量不符".into());
        }
        let mut j = 0;
        for (field, name) in self.fields.iter().zip(&self.retained) {
            let x = row[field.source];
            if field.levels.is_empty() {
                if !x.is_finite() {
                    return Err(format!("SDMFLOW_AOA_ROW: {name} 缺少有效值"));
                }
                buf[j] = x;
                j += 1;
                continue;
            }
            let at = field
                .levels
                .binary_search(&level(x)?)
                .map_err(|_| format!("SDMFLOW_AOA_LEVEL: {name} 未知类别 {x}"))?;
            buf[j..j + field.levels.len()].fill(0.);
            buf[j + at] = 1.;
            j += field.levels.len();
        }
        Ok(&buf[..j])
    }

    pub fn retained(&self) -> &[String] {
        &self.retained
    }
    pub fn encoded(&self) -> &[String] {
        &self.encoded
    }
}

fn width_error() -> String {
    format!("SDMFLOW_AOA_COLUMNS: 保留变量展开所有类别后最多 {MAX_COLUMNS} 列")
}
