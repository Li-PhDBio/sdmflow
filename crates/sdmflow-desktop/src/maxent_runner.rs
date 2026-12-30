use crate::{checksum, Result};
use sdmflow_engine::{maxent::Maxent, model_trait::TrainingData, models::Fitted};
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
    options: &sdmflow_engine::options::Parameters,
) -> Result<Fitted> {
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
    if xy.len() != d.features.len() {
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
            r.extend(d.features[i].iter().map(f64::to_string));
            w.write_record(r)?;
        }
        w.flush()?;
    }
    let java = java(&base);
    if !java.is_file() {
        return Err("SDMFLOW_MAXENT_RUNTIME 缺少随镜像提供的 Java 运行时".into());
    }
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
            "threshold=false",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(fs::File::create(
            dir.path().join("process.log"),
        )?));
    cmd.arg(format!("betamultiplier={}", options.maxent_penalty))
        .arg(format!("maximumiterations={}", options.maxent_iterations));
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
    Ok(Fitted::Maxent(Maxent::parse(
        &fs::read_to_string(output.join("target.lambdas"))?,
        d.n_features(),
    )?))
}
