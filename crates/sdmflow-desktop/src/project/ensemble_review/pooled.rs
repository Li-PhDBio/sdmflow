//! Additional out-of-fold estimand. Each identity is predicted exactly once,
//! using ONLY fitted members that actually held it out in their own PA/CV run.
use super::*;
use group_diagnostics::{GroupDiagnostics, Sample, MAX_CALLS, MAX_ROWS, MAX_SCAN};
use sdmflow_engine::analysis as stats;
use std::collections::btree_map::Entry;

// Budget is shared across every group and rule in one ensemble operation.
const MAX_TOTAL_SCAN: usize = 2_000_000;
const MAX_TOTAL_CALLS: usize = 20_000_000;
const MAX_COHORTS: usize = 4096;
#[derive(Default)]
pub(in crate::project) struct Budget {
    scanned: usize,
    predictions: usize,
}
impl Budget {
    fn reserve(&mut self, count: usize) -> bool {
        if count > MAX_TOTAL_CALLS - self.predictions {
            return false;
        }
        self.predictions += count;
        true
    }
    fn scan(&mut self) -> bool {
        if self.scanned >= MAX_TOTAL_SCAN {
            return false;
        }
        self.scanned += 1;
        true
    }
}
type Key = (u32, Option<usize>);
type Masks = BTreeMap<usize, u128>;

struct Cell {
    key: Key,
    sample: Sample,
    held: u128,
}

type Cells = BTreeMap<Key, Cell>;
struct Cohort {
    members: Members,
    cells: Vec<Cell>,
}
struct Review<'a> {
    p: &'a Project,
    bundle: &'a Bundle,
    src: &'a [Source],
    policy: &'a Value,
    opt: &'a GroupDiagnostics,
    progress: &'a Progress,
    budget: &'a mut Budget,
}

const BAD_ID: &str = "SDMFLOW_GROUP_SAMPLE_IDENTITY: 样本标识重复或跨任务数据不一致";
fn skipped(why: &str) -> Value {
    json!({"status":"skipped","reason":why,"n":0,"raw":null})
}

impl Review<'_> {
    fn collect(&mut self, jobs: BTreeMap<&Path, Masks>) -> Result<Option<Cells>> {
        let names = &self.bundle.variables;
        let mut cells = Cells::new();
        let mut by_source = BTreeMap::new();
        let mut scanned = 0;
        for (path, folds) in jobs {
            let mut masks = spatial_cv::ArchiveRoles::open(self.p, path, folds.keys().copied())?;
            let mut reader = csv::Reader::from_path(path.join("samples.csv"))?;
            let headers = reader.headers()?;
            for (j, v) in names.iter().enumerate() {
                if headers.get(6 + j) != Some(format!("var_{v}").as_str()) {
                    return Err("SDMFLOW_SAMPLE_VARIABLE_ORDER".into());
                }
            }
            let mut seen = HashSet::new();
            for record in reader.records() {
                scanned += 1;
                if scanned > MAX_SCAN || !self.budget.scan() {
                    return Ok(None);
                }
                if scanned % 128 == 0 {
                    self.progress.check()?;
                }
                let row = record?;
                // This validates FALSE for the actual holdout. Other folds
                // may mark the same row NA for their spatial buffer, but
                // they are never used in that row's out-of-fold prediction.
                let _other_folds_excluded = masks.omitted(&row)?;
                let fold = row[5].parse::<usize>()?;
                let key: Key = (
                    row[0].parse()?,
                    (!row[1].is_empty()).then(|| row[1].parse()).transpose()?,
                );
                if !seen.insert(key) {
                    return Err(BAD_ID.into());
                }
                if let Some(source) = key.1 {
                    if by_source
                        .insert(source, key.0)
                        .is_some_and(|id| id != key.0)
                    {
                        return Err(BAD_ID.into());
                    }
                }
                let sample = group_diagnostics::parse(&row, names.len())?;
                let held = folds.get(&fold).copied().unwrap_or(0);
                match cells.entry(key) {
                    Entry::Vacant(v) => {
                        v.insert(Cell { key, sample, held });
                    }
                    Entry::Occupied(mut v) => {
                        if v.get().sample != sample {
                            return Err(BAD_ID.into());
                        }
                        v.get_mut().held |= held;
                    }
                }
                if cells.len() > MAX_ROWS {
                    return Ok(None);
                }
            }
            masks.finish()?;
        }
        Ok(Some(cells))
    }

    fn cohorts(&self, cells: Cells) -> Result<Vec<Cohort>> {
        let mut groups = BTreeMap::new();
        for cell in cells.into_values().filter(|c| c.held != 0) {
            groups.entry(cell.held).or_insert_with(Vec::new).push(cell);
        }
        groups
            .into_iter()
            .map(|(bits, cells)| {
                let ids = (0..self.src.len())
                    .filter(|i| bits & (1u128 << i) != 0)
                    .collect();
                let members = Members::new(self.p, self.bundle, ids, self.policy)?;
                Ok(Cohort { members, cells })
            })
            .collect()
    }

    fn baseline(&self, dir: &Path, groups: &[Cohort], output: &mut Outputs) -> Result<Pairs> {
        let mut rows = csv::Writer::from_path(dir.join("pooled_oof.csv"))?;
        rows.write_record([
            "source_row",
            "pixel_id",
            "response",
            "prediction",
            "n_members",
            "cohort",
        ])?;
        let mut roster = csv::Writer::from_path(dir.join("pooled_oof_members.csv"))?;
        roster.write_record([
            "cohort",
            "member",
            "fold",
            "rows",
            "coefficient",
            "vote_cutoff",
        ])?;
        let mut result = Pairs::default();
        for (k, group) in groups.iter().enumerate() {
            let m = &group.members;
            for (j, &i) in m.ids.iter().enumerate() {
                roster.serialize((
                    k + 1,
                    &self.bundle.names[i],
                    self.src[i].fold,
                    group.cells.len(),
                    m.coefficient(self.p, j),
                    self.p.binary().then_some(m.cuts[j]),
                ))?;
            }
            let mut values = Vec::with_capacity(m.ids.len());
            for cell in &group.cells {
                if result.observed.len() % 128 == 0 {
                    self.progress.check()?;
                }
                let (pixel, source) = cell.key;
                let y = cell.sample.response;
                values.clear();
                values.extend(
                    m.ids
                        .iter()
                        .map(|&i| self.bundle.fits[i].predict(&cell.sample.x)),
                );
                let value = m.score(self.p, &values)?;
                result.add(y, value);
                rows.serialize((source, pixel, y, value, m.ids.len(), k + 1))?;
                let source = source.map(|s| s.to_string()).unwrap_or_default();
                output.write(
                    self.p,
                    m,
                    &values,
                    ("pooled_oof", &source, &pixel.to_string()),
                    (Some(y), value),
                    Some(k + 1),
                )?;
            }
        }
        rows.flush()?;
        roster.flush()?;
        Ok(result)
    }

    fn permute(&self, groups: &[Cohort], j: usize, seed: u64) -> Result<Vec<f64>> {
        let mut predictions = Vec::new();
        let mut values = Vec::new();
        let mut x = vec![0.; self.bundle.variables.len()];
        for (k, group) in groups.iter().enumerate() {
            let m = &group.members;
            let order = stats::shuffle(group.cells.len(), seed.wrapping_add(k as u64))?;
            for (cell, donor) in group.cells.iter().zip(order) {
                if predictions.len() % 128 == 0 {
                    self.progress.check()?;
                }
                x.copy_from_slice(&cell.sample.x);
                x[j] = group.cells[donor].sample.x[j];
                values.clear();
                values.extend(m.ids.iter().map(|&i| self.bundle.fits[i].predict(&x)));
                predictions.push(m.score(self.p, &values)?);
            }
        }
        Ok(predictions)
    }

    fn importance(
        &mut self,
        dir: &Path,
        groups: &[Cohort],
        baseline: &[f64],
        calls: usize,
    ) -> Result<(&'static str, Value)> {
        if self.opt.importance_reps == 0 {
            return Ok(("not_requested", Value::Null));
        }
        if groups.iter().all(|g| g.cells.len() < 2) {
            return Ok(("singleton_cohorts", Value::Null));
        }
        let names = &self.bundle.variables;
        let selected: Vec<_> = names
            .iter()
            .enumerate()
            .filter(|(_, v)| self.opt.variables.is_empty() || self.opt.variables.contains(v))
            .collect();
        let extra = calls.saturating_mul(selected.len() * self.opt.importance_reps);
        if calls.saturating_add(extra) > MAX_CALLS || !self.budget.reserve(extra) {
            return Ok(("prediction_limit", Value::Null));
        }
        let method = if self.p.factor() {
            "spearman"
        } else {
            "pearson"
        };
        let mut out = csv::Writer::from_path(dir.join("pooled_oof_importance.csv"))?;
        out.write_record([
            "variable",
            "replicate",
            "base_seed",
            "method",
            "importance",
            "status",
        ])?;
        let mut report = json!({});
        for (index, (column, name)) in selected.into_iter().enumerate() {
            let mut scores = Vec::new();
            for rep in 1..=self.opt.importance_reps {
                let seed = self.p.seed.wrapping_add((1 + index + rep) as u64);
                let values = self.permute(groups, column, seed)?;
                let score = stats::importance(baseline, &values, self.p.factor())?;
                out.serialize((
                    diagnostics::csv_text(name),
                    rep,
                    seed,
                    method,
                    score,
                    if score.is_some() {
                        "ok"
                    } else {
                        "constant_prediction"
                    },
                ))?;
                scores.push(score);
            }
            let s = stats::Summary::from_scores(&scores)?;
            report[name] = json!({"valid":s.count,"missing":s.missing,"mean":s.mean,"sd":s.sd});
        }
        out.flush()?;
        Ok(("complete", report))
    }

    fn evaluate(&mut self, dir: &Path, active: &[usize], output: &mut Outputs) -> Result<Value> {
        if self.src.len() > 128 {
            return Err("SDMFLOW_GROUP_LIMIT".into());
        }
        let mut jobs: BTreeMap<&Path, Masks> = BTreeMap::new();
        let mut eligible = 0;
        for &i in active {
            let s = &self.src[i];
            if s.fold == 0 {
                continue;
            }
            *jobs.entry(&s.dir).or_default().entry(s.fold).or_default() |= 1u128 << i;
            eligible += 1;
        }
        if jobs.is_empty() {
            return Ok(skipped("no_eligible_folds"));
        }
        self.progress.step("按各次留出角色合并成员预测")?;
        let Some(cells) = self.collect(jobs)? else {
            return Ok(skipped("sample_limit"));
        };
        let total = cells.len();
        let calls = cells
            .values()
            .map(|c| c.held.count_ones() as usize)
            .sum::<usize>();
        if calls > MAX_CALLS {
            return Ok(skipped("prediction_limit"));
        }
        let mut unique = HashSet::new();
        for mask in cells.values().map(|c| c.held).filter(|&bits| bits != 0) {
            unique.insert(mask);
            if unique.len() > MAX_COHORTS {
                return Ok(skipped("cohort_limit"));
            }
        }
        if !self.budget.reserve(calls) {
            return Ok(skipped("workflow_prediction_limit"));
        }
        if calls == 0 {
            return Ok(skipped("no_held_out_rows"));
        }
        let groups = self.cohorts(cells)?;
        let baseline = self.baseline(dir, &groups, output)?;
        let n = baseline.observed.len();
        let mut report = baseline.stats(
            self.p,
            self.bundle.classes.max(2),
            self.bundle.variables.len(),
            "no_held_out_rows",
        )?;
        let (status, importance) = self.importance(dir, &groups, &baseline.predicted, calls)?;
        report["status"] = json!("complete");
        report["coverage"] = json!(n as f64 / total as f64);
        report["unique_samples"] = json!(total);
        report["eligible_members"] = json!(eligible);
        report["cohorts"] = json!(groups.len());
        report["scored_output"] = json!(if self.p.factor() { "mode" } else { "ensemble" });
        report["importance_status"] = json!(status);
        report["importance_summary"] = importance;
        report["permutation"] = json!({"within":"identical_held_out_member_sets","seed":"base_seed + cohort - 1","replicates":self.opt.importance_reps});
        report["policy"]=json!("one prediction per (pixel_id,source_row) over its held-out members; EMwmean renormalizes their fitted coefficients");
        report["independent_test"] = json!(false);
        Ok(report)
    }
}

pub(super) fn write(
    dir: &Path,
    p: &Project,
    bundle: &Bundle,
    src: &[Source],
    active: &[usize],
    policy: &Value,
    context: (&Progress, &mut Outputs, &mut Budget),
) -> Result<Option<Value>> {
    let Some(opt) = p.group_diagnostics.as_ref().filter(|opt| opt.pooled_oof) else {
        return Ok(None);
    };
    if !opt.groups.is_empty() && !opt.groups.iter().any(|g| policy["group"] == g.as_str()) {
        return Ok(None);
    }
    let (progress, output, budget) = context;
    let mut work = Review {
        p,
        bundle,
        src,
        policy,
        opt,
        progress,
        budget,
    };
    let mut report = work.evaluate(dir, active, output)?;
    report["limits"] = json!({"group_samples":MAX_ROWS,"group_scan":MAX_SCAN,
        "group_predictions":MAX_CALLS,"group_cohorts":MAX_COHORTS,
        "workflow_scan":MAX_TOTAL_SCAN,"workflow_predictions":MAX_TOTAL_CALLS});
    Ok(Some(report))
}

#[cfg(test)]
mod budget_tests {
    use super::*;
    #[test]
    fn accumulated_budget_does_not_reset_when_the_group_or_rule_changes() {
        let mut budget = Budget::default();
        assert!(budget.scan());
        assert!(budget.reserve(MAX_TOTAL_CALLS - 3));
        assert!(!budget.reserve(usize::MAX));
        assert!(budget.reserve(3));
        assert!(!budget.reserve(1));
        budget.scanned = MAX_TOTAL_SCAN;
        assert!(!budget.scan());
    }
}
