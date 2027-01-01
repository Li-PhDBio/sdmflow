//! Virtual paths are the only interface between the browser and storage.
use crate::error::{Fault, Result};
use sdmflow_desktop::project::Project;
use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Inputs {
    Training,
    Projection,
    EnmProjection,
    Enmeval,
    Biomod,
    Geography,
}

#[derive(Clone, Debug)]
pub struct Store {
    pub root: PathBuf,
    pub data: Option<PathBuf>,
}

pub fn id() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("OS random source unavailable");
    u128::from_le_bytes(bytes).to_string()
}
pub fn key(s: &str) -> Result<&str> {
    if s.is_empty()
        || s.len() > 64
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(Fault::bad("SDMFLOW_ID", "标识格式错误"));
    }
    Ok(s)
}
pub fn segment(s: &str) -> Result<&str> {
    if s.trim().is_empty()
        || s.starts_with('.')
        || s.len() > 180
        || s.chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
    {
        return Err(Fault::bad("SDMFLOW_PATH", "请使用数据目录中的非隐藏路径"));
    }
    Ok(s)
}
pub fn resolve(base: &Path, relative: &str) -> Result<PathBuf> {
    if relative.len() > 3072 {
        return Err(Fault::bad("SDMFLOW_PATH", "路径过长"));
    }
    let mut path = base.to_owned();
    for name in relative.split('/') {
        path.push(segment(name)?);
        if path.symlink_metadata()?.file_type().is_symlink() {
            return Err(Fault::bad("SDMFLOW_SYMLINK", "不能读取符号链接"));
        }
    }
    Ok(path)
}

pub fn write_json(path: &Path, data: &impl Serialize) -> Result<()> {
    let mut temp = NamedTempFile::new_in(path.parent().ok_or_else(Fault::missing)?)?;
    serde_json::to_writer(&mut temp, data)?;
    temp.as_file().sync_data()?;
    temp.persist(path).map_err(|e| e.error)?;
    Ok(())
}
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let file = fs::File::open(path)?;
    if file.metadata()?.len() > 32 * 1024 * 1024 {
        return Err(Fault::bad(
            "SDMFLOW_METADATA_LIMIT",
            "元数据过大，请下载原始文件复核",
        ));
    }
    Ok(serde_json::from_reader(std::io::BufReader::new(file))?)
}
pub fn supported(path: &Path) -> bool {
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    matches!(ext.as_str(), "csv" | "tif" | "tiff")
}
impl Store {
    pub fn new(root: PathBuf, data: Option<PathBuf>) -> Result<Self> {
        fs::create_dir_all(&root)?;
        let root = root.canonicalize()?;
        let data = data.map(fs::canonicalize).transpose()?;
        if let Some(base) = &data
            && (!base.is_dir() || root.starts_with(base) || base.starts_with(&root))
        {
            return Err(Fault::bad(
                "SDMFLOW_DATA_ROOT",
                "数据目录与工作目录必须分开",
            ));
        }
        for sub in [
            "derived",
            "uploads",
            "examples",
            "projects",
            "jobs",
            "results",
            "temporary",
        ] {
            let path = root.join(sub);
            fs::create_dir_all(&path)?;
            if path.is_symlink() {
                return Err(Fault::bad("SDMFLOW_PATH", "工作目录不得是符号链接"));
            }
        }
        Ok(Self { root, data })
    }

    pub fn token(&self) -> Result<String> {
        let path = self.root.join("access-token");
        if !path.try_exists()? {
            let mut file = fs::File::create_new(&path)?;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
            writeln!(file, "{}{}", id(), id())?;
            file.sync_all()?;
        }
        if path.is_symlink() {
            return Err(Fault::bad("SDMFLOW_AUTH", "访问密钥文件不应为链接"));
        }
        let text = fs::read_to_string(path)?.trim().to_owned();
        if text.len() < 24 || text.len() > 512 || !text.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Fault::bad(
                "SDMFLOW_AUTH",
                "密钥需为 24 至 512 个可见 ASCII 字符",
            ));
        }
        Ok(text)
    }

    pub fn input(&self, logical: &str) -> Result<PathBuf> {
        let (mount, path) = logical
            .split_once('/')
            .map_or((logical, None), |(m, p)| (m, Some(p)));
        let base = match mount {
            "data" => self.data.clone().ok_or_else(Fault::missing)?,
            "uploads" | "examples" | "derived" => self.root.join(mount),
            _ => {
                return Err(Fault::bad(
                    "SDMFLOW_INPUT",
                    "请选择服务器数据、上传文件或示例数据",
                ));
            }
        };
        match path {
            Some(rel) => resolve(&base, rel),
            None => Ok(base),
        }
    }

    pub fn input_file(&self, name: &str) -> Result<PathBuf> {
        let path = self.input(name)?;
        if !supported(&path) || !path.is_file() {
            return Err(Fault::bad("SDMFLOW_INPUT", "请选择 CSV 或 GeoTIFF 文件"));
        }
        Ok(path)
    }

    /// Map only the paths actually consumed by the selected operation.
    pub(crate) fn local(&self, config: &Project, inputs: Inputs) -> Result<Project> {
        let mut p = config.clone();
        if inputs != Inputs::Enmeval {
            p.enmeval = None
        }
        if inputs != Inputs::Biomod {
            p.biomod = None
        }
        if matches!(inputs, Inputs::Projection | Inputs::EnmProjection) {
            p.observations.clear();
            p.evaluation = None;
            p.priority_masks.clear();
            p.bias_layer = None;
            if inputs == Inputs::Projection {
                p.mask = None;
            }
            if !p.prediction_stacks.is_empty() {
                p.template = None;
                p.layers.clear();
                p.scenarios.clear();
            }
        } else {
            p.prediction_stacks.clear();
            p.projection_members.clear();
        }
        if matches!(inputs, Inputs::Geography | Inputs::Biomod) {
            p.evaluation = None;
            p.priority_masks.clear();
            p.bias_layer = None;
        }
        if inputs == Inputs::Geography {
            p.scenarios.clear()
        }
        for file in sdmflow_desktop::project::input_paths(&mut p) {
            if file.as_os_str().is_empty() {
                continue;
            }
            *file = self.input_file(&file.to_string_lossy())?;
        }
        Ok(p)
    }

    pub fn result(&self, id: &str) -> Result<PathBuf> {
        Ok(self.root.join("results").join(key(id)?))
    }
    pub fn job(&self, id: &str) -> Result<PathBuf> {
        Ok(self.root.join("jobs").join(format!("{}.json", key(id)?)))
    }
    pub fn project(&self, id: &str) -> Result<PathBuf> {
        Ok(self
            .root
            .join("projects")
            .join(format!("{}.json", key(id)?)))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_catalogued_inputs_are_resolved() {
        let d = tempfile::tempdir().unwrap();
        let data = d.path().join("data");
        std::fs::create_dir(&data).unwrap();
        std::fs::write(data.join("气候.tif"), b"a").unwrap();
        let store = Store::new(d.path().join("workspace"), Some(data.clone())).unwrap();
        assert_eq!(store.input("data/气候.tif").unwrap(), data.join("气候.tif"));
        for name in [
            "/etc/hosts",
            "data/../x",
            "runs/id/x.csv",
            "data/.key",
            "uploads/a//x.csv",
        ] {
            assert!(store.input(name).is_err(), "{name}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/tmp", data.join("other")).unwrap();
            assert!(store.input("data/other").is_err());
        }
    }
}

#[cfg(test)]
mod reuse_tests {
    use super::*;
    #[test]
    fn only_active_inputs_are_required() {
        let t = tempfile::tempdir().unwrap();
        let s = Store::new(t.path().join("work"), None).unwrap();
        let input = s.root.join("uploads/glm.csv");
        fs::write(&input, "GLM\n0.25\n").unwrap();
        let mut p = Project {
            observations: "data/moved.csv".into(),
            ..Default::default()
        };
        p.layers.push("data/old.tif".into());
        p.scenarios
            .insert("old".into(), vec!["data/obsolete.tif".into()]);
        p.prediction_stacks
            .insert("new".into(), vec!["uploads/glm.csv".into()]);
        let mapped = s.local(&p, Inputs::Projection).unwrap();
        assert!(mapped.layers.is_empty() && mapped.scenarios.is_empty());
        assert_eq!(mapped.prediction_stacks["new"][0], input);
        assert!(s.local(&p, Inputs::Training).is_err());
        p.observations = "uploads/glm.csv".into();
        p.layers.clear();
        p.scenarios.clear();
        p.prediction_stacks
            .insert("new".into(), vec!["data/old.tif".into()]);
        assert!(
            s.local(&p, Inputs::Training)
                .unwrap()
                .prediction_stacks
                .is_empty()
        );
        p.enmeval = Some(sdmflow_desktop::project::enmeval::Options {
            background_file: Some("data/deleted-bg.csv".into()),
            ..Default::default()
        });
        for kind in [Inputs::Training, Inputs::Geography, Inputs::Biomod] {
            assert!(s.local(&p, kind).unwrap().enmeval.is_none());
        }
        assert!(s.local(&p, Inputs::Enmeval).is_err());
    }
}

#[cfg(test)]
mod area_tests {
    use super::*;
    #[test]
    fn derived_masks_are_inputs_but_provenance_is_not() {
        let t = tempfile::tempdir().unwrap();
        let s = Store::new(t.path().join("work"), None).unwrap();
        let dir = s.root.join("derived/123");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("area.tif"), "x").unwrap();
        fs::write(dir.join("provenance.json"), "{}").unwrap();
        assert_eq!(
            s.input_file("derived/123/area.tif").unwrap(),
            dir.join("area.tif")
        );
        assert!(s.input_file("derived/123/provenance.json").is_err());
        assert!(s.input_file("derived/123/../../access-token").is_err());
    }
}
