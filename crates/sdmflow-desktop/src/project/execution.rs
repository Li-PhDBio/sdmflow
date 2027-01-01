//! Bounded training queue for one PA/CV job. Callers merge results by task
//! index, never by completion order. No worker shares a model or RNG.
use super::*;
use std::thread;

// MinGW initializes the x87 precision bits differently in main and in
// CreateThread. Its f64 math routines can therefore disagree by one ULP.
// Match the GNU startup precision only for this thread, then restore it.
#[cfg(all(windows, target_env = "gnu", target_arch = "x86_64"))]
mod precision {
    use std::{arch::asm, marker::PhantomData};

    pub(super) struct Local(u16, PhantomData<*mut ()>);

    fn read() -> u16 {
        let mut value = 0u16;
        // SAFETY: FNSTCW stores exactly two bytes to the live local variable.
        unsafe {
            asm!("fnstcw [{0}]",in(reg)&mut value,options(nostack,preserves_flags));
        }
        value
    }

    fn write(value: u16) {
        // SAFETY: FLDCW reads the two-byte control word of this thread.
        // Neither exception masks nor rounding direction are changed.
        unsafe {
            asm!("fldcw [{0}]",in(reg)&value, options(nostack,preserves_flags));
        }
    }

    pub(super) fn enter() -> Local {
        let previous = read();
        write(previous | 0x300);
        Local(previous, PhantomData)
    }
    impl Drop for Local {
        fn drop(&mut self) {
            write(self.0);
        }
    }
    #[test]
    fn thread_local_precision_restores_after_unwind() {
        let original = read();
        let observed = std::cell::Cell::new(0);
        let unwind = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _local = enter();
            observed.set(read());
            panic!("probe")
        }));
        assert!(unwind.is_err());
        assert_eq!(observed.get(), original | 0x300);
        assert_eq!(original, read());
    }
}
pub(super) fn numeric_context() -> impl Drop {
    #[cfg(all(windows, target_env = "gnu", target_arch = "x86_64"))]
    {
        precision::enter()
    }
    #[cfg(not(all(windows, target_env = "gnu", target_arch = "x86_64")))]
    {
        struct Noop;
        impl Drop for Noop {
            fn drop(&mut self) {}
        }
        Noop
    }
}

pub(super) const MAX_WORKERS: usize = 8;

#[derive(Debug, Serialize)]
pub(super) struct Plan {
    #[serde(skip)]
    include_full: bool,
    workers_requested: usize,
    available: usize,
    pub worker_limit: usize,
    pub jobs: usize,
    native_jobs: usize,
    pub serial_maxent_jobs: usize,
    estimated_job_bytes: usize,
    pub peak_active: usize,
}

impl Plan {
    pub fn for_job(p: &Project, n: usize, variables: usize, k: usize) -> Self {
        Self::new(p, n, variables, k, true)
    }

    pub fn folds_only(p: &Project, n: usize, variables: usize, k: usize) -> Self {
        Self::new(p, n, variables, k, false)
    }

    fn new(p: &Project, n: usize, variables: usize, k: usize, include_full: bool) -> Self {
        let tasks_per_model = k + usize::from(include_full);
        let jobs = p.models.len() * tasks_per_model;
        let serial_maxent_jobs = if p.models.iter().any(|m| m == "MAXENT") {
            tasks_per_model
        } else {
            0
        };
        let native_jobs = jobs - serial_maxent_jobs;
        let available = thread::available_parallelism().map_or(1, usize::from);
        // Heuristic for concurrent transient buffers, not a process-level RAM limit.
        let mut per_row = 1024 + variables * 128;
        for algo in &p.models {
            let effective = p.options_for(algo);
            if matches!(algo.as_str(), "RF" | "RFd" | "GBM" | "XGBOOST") {
                per_row = per_row
                    .max((variables * 128).saturating_add(effective.tree.trees.saturating_mul(96)));
            }
        }
        let estimated_job_bytes = n.saturating_mul(per_row).saturating_add(16 * 1024 * 1024);
        let memory_workers = (1024 * 1024 * 1024 / estimated_job_bytes).max(1);
        let worker_limit = p
            .workers
            .min(MAX_WORKERS)
            .min(available)
            .min(memory_workers)
            .min(native_jobs.max(1));
        Self {
            include_full,
            workers_requested: p.workers,
            available,
            worker_limit,
            jobs,
            native_jobs,
            serial_maxent_jobs,
            estimated_job_bytes,
            peak_active: 0,
        }
    }
}

// Keep external JVM invocations outside the worker pool. They have their
// own memory budget. Disallow starting any more work after an error.
pub(super) fn ordered<T: Send>(
    p: &Project,
    plan: &mut Plan,
    k: usize,
    progress: &Progress,
    work: impl Fn(usize, usize) -> Result<T> + Sync,
) -> Result<Vec<T>> {
    let mut tasks = Vec::with_capacity(plan.jobs);
    for (id, algo) in p.models.iter().enumerate() {
        for fold in (1..=k).chain(plan.include_full.then_some(0)) {
            tasks.push((id, fold, algo == "MAXENT"));
        }
    }
    let completed = AtomicUsize::new(0);
    let active = AtomicUsize::new(0);
    let peak = AtomicUsize::new(0);
    let run = |index: usize| -> std::result::Result<T, String> {
        let (id, fold, _) = tasks[index];
        let algo = &p.models[id];
        let label = if fold == 0 {
            "全数据拟合".into()
        } else {
            format!("交叉验证 {fold}/{k}")
        };
        progress
            .step(format!(
                "{algo} {label}　完成 {}/{}",
                completed.load(Ordering::Relaxed),
                tasks.len()
            ))
            .map_err(|e| e.to_string())?;
        let concurrent = active.fetch_add(1, Ordering::Relaxed) + 1;
        peak.fetch_max(concurrent, Ordering::Relaxed);
        let result = work(id, fold).map_err(|e| format!("{e} [{algo} {label}]"));
        active.fetch_sub(1, Ordering::Relaxed);
        if result.is_ok() {
            completed.fetch_add(1, Ordering::Relaxed);
        }
        result
    };
    let results = dispatch(tasks.len(), plan.worker_limit, |index| tasks[index].2, run)?;
    progress.check()?;
    plan.peak_active = peak.load(Ordering::Relaxed);
    Ok(results)
}

/// Execute bounded independent jobs and always publish their input order.
pub(super) fn dispatch<T: Send>(
    n: usize,
    limit: usize,
    serial: impl Fn(usize) -> bool + Sync,
    run: impl Fn(usize) -> std::result::Result<T, String> + Sync,
) -> Result<Vec<T>> {
    if limit == 0 || limit > MAX_WORKERS {
        return Err("SDMFLOW_WORKERS".into());
    }
    let mut results: Vec<Option<T>> = (0..n).map(|_| None).collect();
    if limit == 1 {
        for (index, item) in results.iter_mut().enumerate() {
            *item = Some(run(index)?);
        }
    } else {
        let next = AtomicUsize::new(0);
        let stop = AtomicBool::new(false);
        let worker = || {
            let _precision = numeric_context();
            let mut partial = Vec::new();
            while !stop.load(Ordering::Acquire) {
                let idx = next.fetch_add(1, Ordering::Relaxed);
                if idx >= n {
                    break;
                }
                if serial(idx) {
                    continue;
                }
                let item = run(idx);
                if item.is_err() {
                    stop.store(true, Ordering::Release);
                }
                partial.push((idx, item));
            }
            partial
        };
        let mut failures = vec![];
        thread::scope(|scope| -> Result<()> {
            let mut handles = Vec::new();
            for i in 0..limit {
                let builder = thread::Builder::new()
                    .name(format!("sdmflow-fit-{i}"))
                    .stack_size(4 * 1024 * 1024);
                match builder.spawn_scoped(scope, worker) {
                    Ok(h) => handles.push(h),
                    Err(e) => {
                        stop.store(true, Ordering::Release);
                        failures.push((0, format!("SDMFLOW_WORKER_START: {e}")));
                        break;
                    }
                }
            }
            for handle in handles {
                match handle.join() {
                    Ok(items) => {
                        for (idx, result) in items {
                            match result {
                                Ok(item) => results[idx] = Some(item),
                                Err(msg) => failures.push((idx, msg)),
                            }
                        }
                    }
                    Err(_) => {
                        stop.store(true, Ordering::Release);
                        failures.push((0, "SDMFLOW_WORKER_PANIC: 并行任务异常退出".to_string()));
                    }
                }
            }
            Ok(())
        })?;
        if let Some((_, error)) = failures.into_iter().min_by_key(|f| f.0) {
            return Err(error.into());
        }
        for (index, item) in results.iter_mut().enumerate() {
            if serial(index) {
                *item = Some(run(index)?);
            }
        }
    }
    results
        .into_iter()
        .map(|item| item.ok_or_else(|| "SDMFLOW_JOB_MISSING".into()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordering_is_stable_and_external_models_are_exclusive() {
        let p = Project {
            models: vec!["GLM".into(), "MAXENT".into(), "SRE".into()],
            workers: 4,
            ..Default::default()
        };
        let mut plan = Plan::for_job(&p, 100, 2, 2);
        // Exercise the queue on single-core CI runners too.
        plan.worker_limit = 2;
        let gate = std::sync::Barrier::new(2);
        let finished = AtomicUsize::new(0);
        let items = ordered(&p, &mut plan, 2, &Progress::default(), |id, fold| {
            if id == 0 && fold != 0 {
                gate.wait();
            }
            if id == 1 {
                assert_eq!(finished.load(Ordering::Acquire), 6);
            } else {
                finished.fetch_add(1, Ordering::Release);
            }
            Ok(id * 10 + fold)
        })
        .unwrap();
        assert_eq!(items, [1, 2, 0, 11, 12, 10, 21, 22, 20]);
        assert_eq!(plan.peak_active, 2);
        assert_eq!(plan.serial_maxent_jobs, 3);
    }
    #[test]
    fn large_forests_reduce_the_concurrency_budget() {
        let p = Project {
            models: vec!["RF".into()],
            workers: 8,
            reference_options: true,
            ..Default::default()
        };
        let plan = Plan::for_job(&p, 150_000, 24, 5);
        assert_eq!(plan.worker_limit, 1);
    }
}
