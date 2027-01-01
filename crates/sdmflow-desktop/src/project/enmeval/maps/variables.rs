//! MESS compares continuous predictors only, in original model column order.
use super::Mess;
pub(crate) struct Continuous {
    pub(crate) names: Vec<String>,
    input_size: usize,
    indices: Vec<usize>,
    reference: Mess,
}
impl Continuous {
    pub(crate) fn new(
        names: &[String],
        categorical: &[String],
        rows: &[Vec<f64>],
    ) -> Result<Self, String> {
        let indices = (0..names.len())
            .filter(|&i| !categorical.contains(&names[i]))
            .collect::<Vec<_>>();
        if indices.is_empty() || names.len() > 24 || rows.iter().any(|r| r.len() != names.len()) {
            return Err(
                "SDMFLOW_ENM_MESS_VARIABLES: 参考行须与预测列一致，且至少需要一个连续变量".into(),
            );
        }
        let reference = if indices.len() == names.len() {
            Mess::new(rows)?
        } else {
            let selected = rows
                .iter()
                .map(|row| indices.iter().map(|&i| row[i]).collect())
                .collect::<Vec<_>>();
            Mess::new(&selected)?
        };
        Ok(Self {
            names: indices.iter().map(|&i| names[i].clone()).collect(),
            input_size: names.len(),
            indices,
            reference,
        })
    }
    pub(crate) fn score(&self, row: &[f64]) -> Result<f64, String> {
        if row.len() != self.input_size {
            return Err("SDMFLOW_ENM_MESS_ROW".into());
        }
        if self.indices.len() == self.input_size {
            return self.reference.score(row);
        }
        let mut continuous = [0.; 24];
        for (value, &index) in continuous.iter_mut().zip(&self.indices) {
            *value = row[index];
        }
        self.reference.score(&continuous[..self.indices.len()])
    }
}
