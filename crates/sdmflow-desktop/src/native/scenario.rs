//! User-facing scenario names must stay unique on a case-insensitive filesystem.
use super::*;
use sdmflow_desktop::project::validate_scenario_name;
use std::collections::BTreeMap;

fn normalized(paths: &[PathBuf]) -> Vec<String> {
    let mut keys = paths
        .iter()
        .map(|p| {
            std::path::absolute(p)
                .unwrap_or_else(|_| p.clone())
                .to_string_lossy()
                .replace('/', "\\")
                .to_uppercase()
        })
        .collect::<Vec<_>>();
    keys.sort_unstable();
    keys
}

fn component(dir: &Path) -> String {
    dir.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn shorten(label: &str, limit: usize) -> &str {
    let mut end = label.len().min(limit);
    while !label.is_char_boundary(end) {
        end -= 1;
    }
    &label[..end]
}

pub(super) fn next_name(
    existing: &BTreeMap<String, Vec<PathBuf>>,
    files: &[PathBuf],
) -> Result<String, String> {
    let dir = files
        .first()
        .and_then(|p| p.parent())
        .ok_or("请选择投影情景文件。")?;
    let mut leaf = component(dir);
    if leaf.is_empty() {
        leaf = "scenario".to_string();
    }
    validate_scenario_name(&leaf).map_err(|error| format!("不能将“{leaf}”用作情景名。{error}"))?;
    let incoming = normalized(files);
    for (name, old) in existing {
        if old.len() == files.len() && normalized(old) == incoming {
            return Err(format!("已添加相同图层，原情景“{name}”保持不变。"));
        }
    }
    if existing.len() >= 64 {
        return Err("最多可添加 64 个投影情景。".into());
    }
    let available = |candidate: &str| {
        let key = candidate.to_uppercase();
        !existing.keys().any(|k| k.to_uppercase() == key)
    };
    if available(&leaf) {
        return Ok(leaf);
    }
    let prefix = dir.parent().map(component).unwrap_or_default();
    // Reserve a suffix before truncating UTF-8. Earlier entries are never renamed.
    for n in 1..=existing.len() + 1 {
        let suffix = if prefix.is_empty() {
            format!("_{}", n + 1)
        } else if n == 1 {
            String::new()
        } else {
            format!("_{n}")
        };
        let room = 96 - suffix.len();
        let candidate = if prefix.is_empty() {
            format!("{}{suffix}", shorten(&leaf, room))
        } else {
            let tail = shorten(&leaf, room - 1 - prefix.len().min(32));
            let head = shorten(&prefix, room - 1 - tail.len());
            format!("{head}_{tail}{suffix}")
        };
        if available(&candidate) {
            validate_scenario_name(&candidate)?;
            return Ok(candidate);
        }
    }
    Err("无法生成唯一情景名，请换用其他目录名。".into())
}

#[cfg(test)]
pub(super) unsafe fn exercise_window(hwnd: HWND, original: &Project) {
    let layers = |path: &str| {
        vec![
            Path::new(path).join("bio01.tif"),
            Path::new(path).join("bio07.tif"),
        ]
    };
    let initial = layers("ssp126/2041-2060");
    load_files(hwnd, 8, initial.clone()).unwrap();
    load_files(hwnd, 8, layers("ssp585/2041-2060")).unwrap();
    let before = read_form(hwnd).unwrap().scenarios;
    assert_eq!(before["2041-2060"], initial);
    assert_eq!(before["ssp585_2041-2060"], layers("ssp585/2041-2060"));
    let mut same = layers("SSP126/2041-2060");
    same.reverse();
    let output = PathBuf::from("retained-results");
    APP.with(|a| {
        let mut s = a.borrow_mut();
        s.output = Some(output.clone());
        s.result = Some(Summary {
            presences: 1,
            background: 1,
            metrics: Default::default(),
            width: 0,
            height: 0,
            preview: vec![],
        });
    });
    assert!(load_files(hwnd, 8, same).unwrap_err().contains("已添加"));
    assert!(load_files(hwnd, 8, layers("ssp126/FOLDS")).is_err());
    assert_eq!(read_form(hwnd).unwrap().scenarios, before);
    APP.with(|a| {
        let s = a.borrow();
        assert_eq!(s.output.as_ref(), Some(&output));
        assert!(s.result.is_some());
    });
    load_files(hwnd, 8, layers("第三组/ssp585/2041-2060")).unwrap();
    let after = read_form(hwnd).unwrap().scenarios;
    assert_eq!(
        after["ssp585_2041-2060_2"],
        layers("第三组/ssp585/2041-2060")
    );
    APP.with(|a| {
        let mut s = a.borrow_mut();
        assert!(s.output.is_none() && s.result.is_none());
        s.form = original.clone();
        s.status.clear();
    });
    update(hwnd);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_paths_do_not_become_reserved_output_names() {
        let existing = Default::default();
        for name in [
            "folds",
            "ENSEMBLES",
            "Current",
            "Maxent",
            "ThirdParty",
            "CON",
            "lpt1",
        ] {
            assert!(
                next_name(&existing, &[Path::new(name).join("t.tif")]).is_err(),
                "{name}"
            );
        }
        for name in ["combined_2050", "community", "sdmflow"] {
            assert_eq!(
                next_name(&existing, &[Path::new(name).join("a.tif")]).unwrap(),
                name
            );
        }
        assert_eq!(
            next_name(&existing, &["ssp 585/未来 气候/var.tif".into()]).unwrap(),
            "未来_气候"
        );
    }

    #[test]
    fn aliases_and_long_unicode_names_survive_collisions() {
        let mut existing = BTreeMap::new();
        existing.insert("FUTURE".to_owned(), vec!["ssp126/future/old.tif".into()]);
        existing.insert(
            "SSP_585_FUTURE".to_owned(),
            vec!["other/future/old.tif".into()],
        );
        let files = vec![PathBuf::from("ssp 585/future/a.tif")];
        assert_eq!(next_name(&existing, &files).unwrap(), "ssp_585_future_2");
        assert!(next_name(&existing, &[PathBuf::from("SSP126/./FUTURE/old.tif")]).is_err());
        let name = "情景".repeat(16);
        existing.insert(name.clone(), files);
        let other = Path::new("未来").join(name).join("bio.tif");
        let key = next_name(&existing, &[other]).unwrap();
        assert!(key.starts_with("未来_") && key.len() <= 96);
        assert!(sdmflow_desktop::project::validate_scenario_name(&key).is_ok());
    }
}
