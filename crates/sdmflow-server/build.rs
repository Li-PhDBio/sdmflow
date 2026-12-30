use std::{env, fs, path::Path};

fn main() {
    let dir = Path::new("../../web");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).expect("web assets") {
        let file = entry.expect("read asset").path();
        let mime = match file.extension().and_then(|s| s.to_str()) {
            Some("html") => "text/html; charset=utf-8",
            Some("css") => "text/css; charset=utf-8",
            Some("js") => "text/javascript; charset=utf-8",
            Some("svg") => "image/svg+xml",
            Some("png") => "image/png",
            _ => continue,
        };
        let name = file.file_name().unwrap().to_str().unwrap();
        let path = file.canonicalize().expect("canonical path");
        files.push(format!(
            "({name:?},{mime:?},include_bytes!({path:?}).as_slice()),"
        ));
    }
    files.sort();
    let source = format!("&[{}]", files.join("\n"));
    fs::write(
        Path::new(&env::var("OUT_DIR").unwrap()).join("assets.rs"),
        source,
    )
    .unwrap();
}
