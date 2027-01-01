//! Scores are read twice with bounded memory. Normalization is per pair,
//! after intersecting valid cells, never across unrelated table inputs.
use super::*;

struct Pair<'a> {
    a: &'a Scene,
    b: &'a Scene,
    i: usize,
    j: usize,
}

impl Pair<'_> {
    fn scan(&self, plan: &Plan, mut visit: impl FnMut(f64, f64) -> Result<()>) -> Result<()> {
        let mut a = BufReader::new(File::open(&self.a.paths[self.i])?);
        let mut b = BufReader::new(File::open(&self.b.paths[self.j])?);
        let link = plan.output == "link";
        for k in 0..self.a.rows {
            if k % 8192 == 0 {
                plan.progress.check()?;
            }
            let x = next_value(&mut a)?;
            let y = next_value(&mut b)?;
            if x.is_nan() || y.is_nan() {
                continue;
            }
            if link {
                visit(x, y)?;
            } else {
                visit(x.ln(), y.ln())?;
            }
        }
        Ok(())
    }

    fn save(&self, plan: &Plan, csv: &mut csv::Writer<File>) -> Result<bool> {
        let mut x = Mass::default();
        let mut y = Mass::default();
        self.scan(plan, |a, b| {
            x.add(a)?;
            y.add(b)?;
            Ok(())
        })?;
        let status = if x.cells == 0 {
            "no_common_cells"
        } else if x.log_total().is_none() || y.log_total().is_none() {
            "zero_mass"
        } else {
            "ok"
        };
        let mut indices = (None, None);
        if status == "ok" {
            let (mut distance, mut hellinger) = (0., 0.);
            self.scan(plan, |a, b| {
                let (p, q) = (x.probability(a), y.probability(b));
                distance += (p - q).abs();
                hellinger += (p.sqrt() - q.sqrt()).powi(2);
                Ok(())
            })?;
            indices = (
                Some((1. - distance / 2.).clamp(0., 1.)),
                Some((1. - hellinger / 2.).clamp(0., 1.)),
            );
        }
        let scale = if plan.output == "link" {
            "exp_link"
        } else {
            plan.output
        };
        csv.serialize((
            &self.a.name,
            &plan.labels[self.i],
            &self.b.name,
            &plan.labels[self.j],
            x.cells,
            indices.0,
            indices.1,
            scale,
            status,
        ))?;
        Ok(status == "ok")
    }
}

pub(super) fn write(
    plan: &Plan,
    scenes: &[Scene],
    stage: &Path,
    budget: &mut Budget,
) -> Result<Value> {
    let m = plan.models.len();
    let mut cross = Vec::new();
    let mut skipped = 0u64;
    for (i, a) in scenes.iter().enumerate() {
        for b in &scenes[i + 1..] {
            if a.grid.is_none() || a.grid != b.grid {
                skipped += 1;
                continue;
            }
            budget.pairs = budget.pairs.saturating_add(a.rows.saturating_mul(m as u64));
            budget.check_pairs()?;
            cross.push((a, b));
        }
    }
    let total = scenes.len() * (m * (m - 1) / 2) + m * cross.len();
    let mut csv = csv::Writer::from_path(stage.join("overlap.csv"))?;
    csv.write_record([
        "scene_a", "model_a", "scene_b", "model_b", "cells", "D", "I", "scale", "status",
    ])?;
    let mut valid = 0;
    let mut done = 0;
    let mut measure = |p: Pair<'_>| -> Result<()> {
        if done % 16 == 0 {
            plan.progress
                .step(format!("ENMeval 生态位重叠 · {done}/{total}"))?;
        }
        valid += usize::from(p.save(plan, &mut csv)?);
        done += 1;
        Ok(())
    };
    for a in scenes {
        for i in 0..m {
            for j in i + 1..m {
                measure(Pair { a, b: a, i, j })?;
            }
        }
    }
    for (a, b) in cross {
        for i in 0..m {
            measure(Pair { a, b, i, j: i })?;
        }
    }
    csv.flush()?;
    Ok(
        json!({"file":"overlap.csv","comparisons":total,"valid":valid,"skipped_scene_pairs":skipped,
       "cross_scene":"same_model_matching_grids_only","domain":"common_valid_cells_or_rows",
       "weighting":"equal_cells","precision":"f64_before_export",
       "scale":if plan.output=="link"{"exp_link"}else{plan.output}}),
    )
}

/// For table-trained evaluations D/I uses the complete fitted population, not
/// the incidental layout of the original CSV. No test rows enter this domain.
pub(super) fn calibration_table(
    plan: &Plan,
    scene: &mut Scene,
    rows: &[Record],
    budget: &mut Budget,
) -> Result<()> {
    let n = rows.len() as u64;
    if n > scene.rows {
        plan.reserve(budget, n - scene.rows, plan.models.len())?;
    }
    for (path, (_, model)) in scene.paths.iter().zip(plan.models) {
        let mut sink = BufWriter::new(File::create(path)?);
        for (i, r) in rows.iter().enumerate() {
            if i % 2048 == 0 {
                plan.progress.check()?
            }
            sink.write_all(&model.predict(&r.x)?.to_le_bytes())?;
        }
        sink.flush()?;
    }
    scene.rows = n;
    scene.valid = n;
    Ok(())
}
