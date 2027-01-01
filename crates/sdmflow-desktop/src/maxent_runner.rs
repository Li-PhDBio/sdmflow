use crate::{checksum, Result};
use sdmflow_engine::{
    enm_partition::EnmInput,
    maxent::{Maxent, VariableImportance},
    model_trait::TrainingData,
    models::Fitted,
    options::Parameters,
};
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

fn java(base: &Path) -> std::path::PathBuf {
    if cfg!(target_os = "linux") {
        return "/usr/lib/jvm/java-17-openjdk-amd64/bin/java".into();
    }
    base.join("runtime/bin/java.exe")
}

pub fn installed() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| {
            p.parent().map(|dir| {
                let base = dir.join("Maxent");
                java(&base).is_file() && base.join("maxent.jar").is_file()
            })
        })
        .unwrap_or(false)
}

pub fn train(
    d: &TrainingData,
    xy: &[(f64, f64)],
    work: &Path,
    progress: &crate::project::Progress,
    options: &Parameters,
) -> Result<Fitted> {
    Ok(Fitted::Maxent(fit(
        d,
        xy,
        work,
        progress,
        Profile::Standard(options),
    )?))
}

#[allow(clippy::too_many_arguments)]
pub fn train_enm(
    d: &TrainingData,
    xy: &[(f64, f64)],
    work: &Path,
    progress: &crate::project::Progress,
    fc: &str,
    rm: f64,
    categorical: &[usize],
    add_presences: bool,
) -> Result<Maxent> {
    let input = EnmInput::new(d, fc, rm, categorical)?;
    fit(
        d,
        xy,
        work,
        progress,
        Profile::Enm {
            fc,
            rm,
            input,
            categorical,
            add_presences,
            iterations: None,
        },
    )
}

/// Final refit after a nested ENMeval search. Only the validated FC, RM and
/// iteration limit reach the pinned launcher; no command string is accepted.
pub(crate) fn train_selected(
    d: &TrainingData,
    xy: &[(f64, f64)],
    work: &Path,
    progress: &crate::project::Progress,
    fc: &str,
    options: &Parameters,
) -> Result<Maxent> {
    let rm = options.maxent_penalty;
    let input = EnmInput::new(d, fc, rm, &[])?;
    fit(
        d,
        xy,
        work,
        progress,
        Profile::Enm {
            fc,
            rm,
            input,
            categorical: &[],
            add_presences: true,
            iterations: Some(options.maxent_iterations),
        },
    )
}

enum Profile<'a> {
    Standard(&'a Parameters),
    Enm {
        fc: &'a str,
        rm: f64,
        input: EnmInput,
        categorical: &'a [usize],
        add_presences: bool,
        iterations: Option<usize>,
    },
}

impl Profile<'_> {
    fn configure(&self, cmd: &mut Command) {
        match self {
            Profile::Standard(p) => {
                cmd.arg("threshold=false")
                    .arg(format!("betamultiplier={}", p.maxent_penalty))
                    .arg(format!("maximumiterations={}", p.maxent_iterations));
            }
            Profile::Enm {
                fc,
                rm,
                categorical,
                add_presences,
                iterations,
                ..
            } => {
                if let Some(n) = iterations {
                    cmd.arg(format!("maximumiterations={n}"));
                }
                cmd.args([
                    "removeduplicates=false",
                    "autofeature=false",
                    "prefixes=false",
                ]);
                for (c, name) in [
                    ('L', "linear"),
                    ('Q', "quadratic"),
                    ('H', "hinge"),
                    ('P', "product"),
                    ('T', "threshold"),
                ] {
                    cmd.arg(format!("{name}={}", fc.contains(c)));
                }
                for j in *categorical {
                    cmd.arg(format!("togglelayertype=v{j}"));
                }
                cmd.arg(format!("addsamplestobackground={add_presences}"))
                    .arg(format!("betamultiplier={rm}"));
            }
        }
    }
}

fn importance(file: &Path, n: usize) -> Result<Vec<VariableImportance>> {
    let mut csv = csv::Reader::from_path(file)?;
    let header = csv.headers()?.clone();
    let row = csv.records().next().ok_or("SDMFLOW_MAXENT_IMPORTANCE")??;
    let value = |key: &str| -> Result<f64> {
        let j = header
            .iter()
            .position(|s| s == key)
            .ok_or("SDMFLOW_MAXENT_IMPORTANCE")?;
        Ok(row[j].parse()?)
    };
    (0..n)
        .map(|j| {
            Ok(VariableImportance {
                variable: j,
                contribution: value(&format!("v{j} contribution"))?,
                permutation_importance: value(&format!("v{j} permutation importance"))?,
            })
        })
        .collect()
}

pub(crate) fn component() -> Result<std::path::PathBuf> {
    let exe = std::env::current_exe()?;
    let base = exe
        .parent()
        .ok_or("需要安装 Maxent 离线组件")?
        .join("Maxent");
    for (name, expected) in [
        (
            "maxent.jar",
            "4c856e55412f70c5597b03cf9aaaf27e0782e0921f937262273b68bdcb8fee5e",
        ),
        (
            "LocalPreferences.class",
            "e8967a0002bff472114539c2ba31daf7a471ba61d6a3e33cf1cfc6a9983f504b",
        ),
        (
            "LocalPreferences$Node.class",
            "8516d386f18f3a4cbc88800ec5687ccae4f4bb540e896d6dfe3224ab3753f54a",
        ),
        #[cfg(not(target_os = "linux"))]
        (
            "runtime/bin/java.exe",
            "780196e053dbbcedd94682aa755d6af037a8fe844ae7e687f4ec10c109cbbcd0",
        ),
    ] {
        let file = base.join(name);
        if !file.is_file() {
            return Err("缺少 Maxent 离线组件，请安装含该组件的版本".into());
        }
        if checksum(&file)? != expected {
            return Err(format!("SDMFLOW_MAXENT_INTEGRITY: {name}").into());
        }
    }
    if !java(&base).is_file() {
        return Err("SDMFLOW_MAXENT_RUNTIME 缺少随镜像提供的 Java 运行时".into());
    }
    Ok(base)
}

fn fit(
    d: &TrainingData,
    xy: &[(f64, f64)],
    work: &Path,
    progress: &crate::project::Progress,
    profile: Profile<'_>,
) -> Result<Maxent> {
    if progress.cancelled() {
        return Err("SDMFLOW_CANCELLED".into());
    }
    let base = component()?;
    if xy.len() != d.features.len()
        || matches!(&profile, Profile::Enm { .. })
            && xy.iter().any(|&(x, y)| !x.is_finite() || !y.is_finite())
    {
        return Err("SDMFLOW_MAXENT_XY".into());
    }
    let dir = tempfile::Builder::new()
        .prefix("maxent-")
        .tempdir_in(work)?;
    let output = dir.path().join("output");
    fs::create_dir(&output)?;
    for (name, class) in [("samples.csv", 1.), ("background.csv", 0.)] {
        let mut w = csv::Writer::from_path(dir.path().join(name))?;
        let mut header = vec!["species".to_string(), "longitude".into(), "latitude".into()];
        header.extend((0..d.n_features()).map(|i| format!("v{i}")));
        w.write_record(header)?;
        for (i, coord) in xy.iter().enumerate() {
            if d.labels[i] != class {
                continue;
            }
            let mut r = vec!["target".into(), coord.0.to_string(), coord.1.to_string()];
            for (j, &x) in d.features[i].iter().enumerate() {
                let v = match &profile {
                    Profile::Standard(_) => x,
                    Profile::Enm { input, .. } => input.java_value(j, x)?,
                };
                if matches!(&profile, Profile::Enm { .. })
                    && (v == -9999. || !(v as f32).is_finite())
                {
                    return Err(
                        "SDMFLOW_MAXENT_NODATA: 预测因子值等于 Java 缺失标记或超过浮点范围".into(),
                    );
                }
                r.push(v.to_string());
            }
            w.write_record(r)?;
        }
        w.flush()?;
    }
    let java = java(&base);
    let mut cmd = Command::new(java);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let classpath = std::env::join_paths([base.clone(), base.join("maxent.jar")])?;
    cmd.current_dir(dir.path())
        .env_remove("JAVA_TOOL_OPTIONS")
        .env_remove("_JAVA_OPTIONS")
        .env_remove("JDK_JAVA_OPTIONS")
        .env_remove("CLASSPATH")
        .args([
            "-XX:-UsePerfData",
            "-Djava.awt.headless=true",
            "-Djava.util.prefs.PreferencesFactory=LocalPreferences",
            "-Duser.home=.",
            "-Djava.io.tmpdir=.",
            "-Xmx512m",
            "-cp",
        ])
        .arg(classpath)
        .args([
            "density.MaxEnt",
            "samplesfile=samples.csv",
            "environmentallayers=background.csv",
            "outputdirectory=output",
            "autorun",
            "nowarnings",
            "noaskoverwrite",
            "nopictures",
            "nojackknife",
            "noresponsecurves",
            "outputformat=cloglog",
            "visible=false",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(fs::File::create(
            dir.path().join("process.log"),
        )?));
    profile.configure(&mut cmd);
    let mut child = cmd.spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                let msg = fs::read_to_string(dir.path().join("process.log")).unwrap_or_default();
                return Err(format!(
                    "SDMFLOW_MAXENT_EXIT: {} {}",
                    status,
                    msg.chars().take(220).collect::<String>()
                )
                .into());
            }
            break;
        }
        let cancelled = progress.cancelled();
        if cancelled || start.elapsed() > Duration::from_secs(1800) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(if cancelled {
                "SDMFLOW_CANCELLED"
            } else {
                "SDMFLOW_MAXENT_TIMEOUT"
            }
            .into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let source = fs::read_to_string(output.join("target.lambdas"))?;
    Ok(match profile {
        Profile::Standard(_) => Maxent::parse(&source, d.n_features())?,
        Profile::Enm { input, .. } => Maxent::parse_enm(
            &source,
            input,
            importance(&output.join("maxentResults.csv"), d.n_features())?,
        )?,
    })
}
