//! Read per-fold exclusions in lockstep with the original samples for ensembles.
use super::*;

const ALIGNMENT: &str = "SDMFLOW_CV_BUFFER_ALIGNMENT: 样本表和验证掩码未按像元、源行与折号对齐";

pub(in crate::project) struct ArchiveRoles {
    records: Option<csv::StringRecordsIntoIter<File>>,
    folds: Vec<usize>,
}

impl ArchiveRoles {
    pub(in crate::project) fn open(
        p: &Project,
        dir: &Path,
        folds: impl Iterator<Item = usize>,
    ) -> Result<Self> {
        let mut folds: Vec<_> = folds.filter(|&k| k > 0).collect();
        folds.sort_unstable();
        folds.dedup();
        if folds.is_empty() || (!per_fold(p) && p.cv != "calibration") {
            return Ok(Self {
                records: None,
                folds,
            });
        }
        let mut file = csv::Reader::from_path(dir.join("calibration.csv"))
            .map_err(|e| format!("{ALIGNMENT} ({e})"))?;
        let header = file.headers()?;
        for &fold in &folds {
            if fold > 30
                || !header
                    .get(fold + 1)
                    .is_some_and(|name| name.ends_with(&format!("_RUN{fold}")))
            {
                return Err(ALIGNMENT.into());
            }
        }
        Ok(Self {
            records: Some(file.into_records()),
            folds,
        })
    }

    pub(in crate::project) fn omitted(&mut self, row: &csv::StringRecord) -> Result<bool> {
        let Some(records) = &mut self.records else {
            return Ok(false);
        };
        let mask = records.next().ok_or(ALIGNMENT)??;
        if row.get(0) != mask.get(0) || row.get(1) != mask.get(1) {
            return Err(ALIGNMENT.into());
        }
        let held: usize = row.get(5).ok_or(ALIGNMENT)?.parse()?;
        let mut excluded = false;
        for &fold in &self.folds {
            match mask.get(fold + 1) {
                Some("NA") if held != fold => excluded = true,
                Some("FALSE") if held == fold => (),
                Some("TRUE") if held != fold => (),
                _ => return Err(ALIGNMENT.into()),
            }
        }
        Ok(excluded)
    }

    pub(in crate::project) fn finish(mut self) -> Result<()> {
        if self.records.as_mut().is_some_and(|it| it.next().is_some()) {
            return Err(ALIGNMENT.into());
        }
        Ok(())
    }
}
