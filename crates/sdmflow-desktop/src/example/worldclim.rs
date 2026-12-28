//! 按需读取用户本机的 WorldClim 2.1 原始文件，安装包不携带 WorldClim 气候值。
use super::*;
use crate::{Gray32Float, Layer, Tag, TiffEncoder};
use std::io::BufWriter;

const REGION: &str = include_str!("../../../../examples/abies-alba/worldclim-import/boundary.txt");
const INFO: &str = include_str!("../../../../examples/abies-alba/worldclim-import/provenance.json");
const DOCS: [(&str, &[u8]); 4] = [
    (
        "observations.csv",
        asset!("worldclim-import/observations.csv").1,
    ),
    ("project.json", asset!("worldclim-import/project.json").1),
    ("README.md", asset!("worldclim-import/README.md").1),
    asset!("sources/gbif.csv"),
];

fn sha(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

fn crop(input: &Path, dest: &Path, expected: &str) -> Result<(f32, f32)> {
    let meta = input.metadata()?;
    if !meta.is_file() || meta.len() > 128 * 1024 * 1024 || sha(input)? != expected {
        return Err("图层校验失败，请使用官方 2.1 版、2.5 角分原始文件".into());
    }
    let mut src = Layer::open(input)?;
    let g = &src.grid;
    if (g.width, g.height) != (8640, 4320)
        || (g.x + 180.).abs() > 1e-7
        || (g.y - 90.).abs() > 1e-7
        || (g.dx - 1. / 24.).abs() > 1e-9
        || (g.dy - 1. / 24.).abs() > 1e-9
    {
        return Err("需要 WorldClim 2.1 全球 2.5 角分网格".into());
    }
    let mut out = BufWriter::new(fs::File::create_new(dest)?);
    let mut encoder = TiffEncoder::new(&mut out)?;
    let mut img = encoder.new_image::<Gray32Float>(60, 48)?;
    img.rows_per_strip(1)?;
    let d = img.encoder();
    d.write_tag(Tag::ModelPixelScaleTag, &[1. / 24., 1. / 24., 0.][..])?;
    d.write_tag(Tag::ModelTiepointTag, &[0., 0., 0., 12.5, 49., 0.][..])?;
    d.write_tag(
        Tag::GeoKeyDirectoryTag,
        &[
            1u16, 1, 0, 3, 1024, 0, 1, 2, 1025, 0, 1, 1, 2048, 0, 1, 4326,
        ][..],
    )?;
    d.write_tag(Tag::GdalNodata, "-9999")?;
    let mut limits = (f32::INFINITY, f32::NEG_INFINITY);
    let mut count = 0;
    for (y, mask) in REGION.lines().enumerate() {
        let values = src.row(984 + y as u32)?;
        let mut row = [-9999f32; 60];
        for (x, cell) in mask.bytes().enumerate() {
            if cell != b'1' {
                continue;
            }
            let v = values[4620 + x] as f32;
            if !v.is_finite() || v == -9999. {
                return Err("州界内存在无效值".into());
            }
            row[x] = v;
            limits.0 = limits.0.min(v);
            limits.1 = limits.1.max(v);
            count += 1;
        }
        img.write_strip(&row)?;
    }
    img.finish()?;
    drop(encoder);
    out.flush()?;
    if count != 821 || sha(input)? != expected {
        return Err("生成时原始图层发生改变或有效范围不符".into());
    }
    Ok(limits)
}
pub(super) fn save(dir: &Path, source: &Path) -> Result<()> {
    let mut info: serde_json::Value = serde_json::from_str(INFO)?;
    fs::create_dir(dir.join("climate"))?;
    fs::create_dir(dir.join("sources"))?;
    let mut manifest = String::new();
    for number in [1, 7, 12] {
        let input = format!("wc2.1_2.5m_bio_{number}.tif");
        let name = format!("bio{number:02}.tif");
        let details = &mut info["layers"][&name];
        let output = dir.join("climate").join(&name);
        let digest = details["file_sha256"]
            .as_str()
            .ok_or("SDMFLOW_WORLDCLIM_METADATA")?;
        let (lo, hi) = crop(&source.join(&input), &output, digest)
            .map_err(|e| format!("SDMFLOW_WORLDCLIM: {input} · {e}"))?;
        details["min"] = lo.into();
        details["max"] = hi.into();
        manifest += &format!("{}  climate/{name}\n", sha(&output)?);
    }
    let meta = serde_json::to_vec_pretty(&info)?;
    for (name, bytes) in DOCS
        .into_iter()
        .chain([("sources/provenance.json", meta.as_slice())])
    {
        let path = dir.join(name);
        fs::File::create_new(&path)?.write_all(bytes)?;
        manifest += &format!("{}  {name}\n", sha(&path)?);
    }
    fs::File::create_new(dir.join("SHA256SUMS"))?.write_all(manifest.as_bytes())?;
    Project::load(&dir.join("project.json"))?;
    Ok(())
}
#[test]
fn boundary_is_the_public_state_outline() {
    assert_eq!(REGION.lines().count(), 48);
    assert!(REGION
        .lines()
        .all(|row| row.len() == 60 && row.bytes().all(|b| matches!(b, b'0' | b'1'))));
    assert_eq!(REGION.bytes().filter(|&b| b == b'1').count(), 821);
}
