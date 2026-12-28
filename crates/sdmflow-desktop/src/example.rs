//! 随程序携带的公开数据。每次只创建新副本，默认数据永远只读。
use crate::{project::Project, Result};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

macro_rules! asset {
    ($name:literal) => {
        (
            $name,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../examples/abies-alba/",
                $name
            ))
            .as_slice(),
        )
    };
}
mod worldclim;
const ASSETS: &[(&str, &[u8])] = &[
    asset!("climate/bio01.tif"),
    asset!("climate/bio07.tif"),
    asset!("climate/bio12.tif"),
    asset!("observations.csv"),
    asset!("project.json"),
    asset!("README.md"),
    asset!("sources/gbif.csv"),
    asset!("sources/provenance.json"),
];
const MANIFEST: &str = include_str!("../../../examples/abies-alba/SHA256SUMS");

fn save(dir: &Path) -> Result<()> {
    let mut entries = MANIFEST.lines();
    fs::create_dir(dir.join("climate"))?;
    fs::create_dir(dir.join("sources"))?;
    for &(name, bytes) in ASSETS {
        let digest = format!("{:x}", Sha256::digest(bytes));
        let (expected, key) = entries
            .next()
            .and_then(|s| s.split_once("  "))
            .ok_or("SDMFLOW_SAMPLE_MANIFEST")?;
        if key != name || expected != digest {
            return Err(format!("SDMFLOW_SAMPLE_CHECKSUM: {name}").into());
        }
        let file = dir.join(name);
        fs::File::create_new(&file)?.write_all(bytes)?;
        if fs::read(&file)? != bytes {
            return Err(format!("SDMFLOW_SAMPLE_WRITE: {name}").into());
        }
    }
    if entries.next().is_some() {
        return Err("SDMFLOW_SAMPLE_MANIFEST".into());
    }
    fs::File::create_new(dir.join("SHA256SUMS"))?.write_all(MANIFEST.as_bytes())?;
    Project::load(&dir.join("project.json"))?;
    Ok(())
}

/// 命令行按用户给出的新目录名导出，完整校验通过前不发布目录。
pub fn export(target: &Path) -> Result<()> {
    export_variant(target, None)
}
pub fn export_variant(target: &Path, local: Option<&Path>) -> Result<()> {
    if target.try_exists()? {
        return Err("SDMFLOW_SAMPLE_EXISTS: 请选择尚不存在的目录".into());
    }
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let stage = tempfile::Builder::new()
        .prefix(".partial-example-")
        .tempdir_in(parent)?;
    if let Some(src) = local {
        worldclim::save(stage.path(), src)?
    } else {
        save(stage.path())?;
    }
    if target.try_exists()? {
        return Err("SDMFLOW_SAMPLE_EXISTS".into());
    }
    publish(stage.path(), target)
}
fn publish(stage: &Path, target: &Path) -> Result<()> {
    match fs::rename(stage, target) {
        Ok(()) => Ok(()),
        // 另一进程可能恰好在最后一次检查之后先发布成功。
        Err(_) if target.try_exists().unwrap_or(false) => {
            Err("SDMFLOW_SAMPLE_EXISTS: 请选择尚不存在的目录".into())
        }
        Err(e) => Err(e.into()),
    }
}

/// 桌面选择的是父目录。用户可重复选择同一位置且不覆盖已有工程。
pub fn open_copy(parent: &Path, local: Option<&Path>) -> Result<PathBuf> {
    let slot = tempfile::Builder::new()
        .prefix("Sdmflow-Abies-alba-")
        .tempdir_in(parent)?;
    if let Some(src) = local {
        worldclim::save(slot.path(), src)?
    } else {
        save(slot.path())?;
    }
    Ok(slot.keep().join("project.json"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_winner_is_preserved_and_has_the_same_error_as_an_existing_target() {
        let temp = tempfile::tempdir().unwrap();
        let stage = temp.path().join("pending");
        let winner = temp.path().join("winner");
        fs::create_dir(&stage).unwrap();
        fs::create_dir(&winner).unwrap();
        fs::write(winner.join("project.json"), "kept").unwrap();
        assert!(publish(&stage, &winner)
            .unwrap_err()
            .to_string()
            .contains("SDMFLOW_SAMPLE_EXISTS"));
        assert_eq!(
            fs::read_to_string(winner.join("project.json")).unwrap(),
            "kept"
        );
    }
    #[test]
    fn repeated_copies_have_separate_files_and_no_link_to_original_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let first = open_copy(dir.path(), None).unwrap();
        let before = Project::load(&first).unwrap();
        fs::write(&before.observations, "keep me").unwrap();
        let other = open_copy(dir.path(), None).unwrap();
        assert_ne!(first, other);
        let fresh = Project::load(&other).unwrap();
        assert_eq!(fs::read(&before.observations).unwrap(), b"keep me");
        assert_eq!(fs::read(fresh.observations).unwrap(), ASSETS[3].1);
        let sources: serde_json::Value = serde_json::from_slice(ASSETS[7].1).unwrap();
        assert_eq!(sources["climate"], "CHELSA 2.1");
        assert_eq!(sources["speciesKey"], 2685484);
        assert_eq!(sources["counts"]["retained"], 234);
        assert_eq!(sources["counts"]["total"], 1466);
        assert_eq!(sources["counts"]["available_cells"], 5176);
    }
}
