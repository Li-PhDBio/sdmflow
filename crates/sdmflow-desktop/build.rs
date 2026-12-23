use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

fn sources(dir: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            sources(&path, files)?;
        } else if kind.is_file() && path.extension().is_some_and(|x| x == "rs") {
            files.push(path);
        }
    }
    Ok(())
}

fn main() -> io::Result<()> {
    // Track directories too, so Cargo also sees newly added model modules.
    let mut files = vec![];
    for dir in ["src", "../sdmflow-engine/src"] {
        println!("cargo:rerun-if-changed={dir}");
        sources(Path::new(dir), &mut files)?;
    }
    for file in [
        "build.rs",
        "Cargo.toml",
        "../sdmflow-engine/Cargo.toml",
        "../../Cargo.toml",
        "../../Cargo.lock",
    ] {
        println!("cargo:rerun-if-changed={file}");
        files.push(PathBuf::from(file));
    }
    files.sort();
    let mut code = String::from("&[\n");
    for path in files {
        let name = path.to_str().expect("UTF-8 source path").replace('\\', "/");
        code.push_str(&format!("({name:?},include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"),\"/\",{name:?})).as_slice()),\n"));
    }
    code.push(']');
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("cache_inputs.rs"),
        code,
    )
}
