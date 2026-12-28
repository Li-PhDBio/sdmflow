//! 只读取单波段 GDAL_METADATA 中的物理量变换，地理坐标的 ModelPixelScale 不参与。
use super::{Path, Result};
use std::io::Read;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Transform {
    pub scale: f64,
    pub offset: f64,
}
impl Transform {
    pub fn read(path: &Path, metadata: Option<&str>) -> Result<Self> {
        let mut side = path.as_os_str().to_owned();
        side.push(".aux.xml");
        match std::fs::File::open(&side) {
            Ok(f) => {
                let mut raw = String::new();
                f.take(1_048_577).read_to_string(&mut raw)?;
                let doc = parse(&raw)?;
                if doc.descendants().any(|n| {
                    n.is_element()
                        && (matches!(n.tag_name().name(), "Scale" | "Offset")
                            || matches!(n.attribute("role"), Some("scale" | "offset")))
                }) {
                    return Err("SDMFLOW_GDAL_SIDECAR: 外置 .aux.xml 带有比例或偏移，请先将物理值写入独立 GeoTIFF".into());
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        Self::from_tag(metadata)
    }
    fn from_tag(xml: Option<&str>) -> Result<Self> {
        let (mut scale, mut offset) = (None, None);
        if let Some(xml) = xml {
            let doc = parse(xml.trim_matches('\0').trim())?;
            if !doc.root_element().has_tag_name("GDALMetadata") {
                return Err("SDMFLOW_GDAL_METADATA".into());
            }
            for item in doc.descendants().filter(|n| n.has_tag_name("Item")) {
                let role = item
                    .attribute("role")
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                let name = item
                    .attribute("name")
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                let kind = if role.is_empty() && item.attribute("sample") == Some("0") {
                    name.as_str()
                } else {
                    role.as_str()
                };
                let field = match kind {
                    "scale" => &mut scale,
                    "offset" => &mut offset,
                    _ => continue,
                };
                if field.is_some()
                    || item.attribute("sample").is_some_and(|n| n != "0")
                    || item.children().any(|n| n.is_element())
                {
                    return Err("SDMFLOW_GDAL_SCALE: 重复、跨波段或格式异常的缩放项".into());
                }
                *field = Some(
                    item.text()
                        .and_then(|v| v.trim().parse::<f64>().ok())
                        .filter(|v| v.is_finite())
                        .ok_or("SDMFLOW_GDAL_SCALE: 比例与偏移必须为有限值")?,
                );
            }
        }
        Ok(Self {
            scale: scale.unwrap_or(1.),
            offset: offset.unwrap_or(0.),
        })
    }
    pub fn value(&self, raw: f64, nodata: Option<f64>) -> Result<f64> {
        if !raw.is_finite() || Some(raw) == nodata {
            return Ok(f64::NAN);
        }
        let x = raw * self.scale + self.offset;
        if !x.is_finite() {
            return Err("SDMFLOW_GDAL_SCALE_OVERFLOW".into());
        }
        Ok(x)
    }
}
fn parse(xml: &str) -> Result<roxmltree::Document<'_>> {
    if xml.len() > 1_048_576 {
        return Err("SDMFLOW_GDAL_METADATA_SIZE".into());
    }
    let options = roxmltree::ParsingOptions {
        allow_dtd: false,
        nodes_limit: 20_000,
    };
    roxmltree::Document::parse_with_options(xml, options)
        .map_err(|e| format!("SDMFLOW_GDAL_METADATA: {e}").into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_offset_and_nodata() {
        let t=Transform::from_tag(Some("<GDALMetadata><Item role='scale' sample='0'>-0.5</Item><Item role='offset'>2.1</Item></GDALMetadata>")).unwrap();
        assert!((t.value(4., None).unwrap() - 0.1).abs() < 1e-12);
        assert!(t.value(4., Some(4.)).unwrap().is_nan());
        assert!(Transform::from_tag(Some(
            "<GDALMetadata><Item role='scale'>1</Item><Item role='scale'>2</Item></GDALMetadata>"
        ))
        .is_err());
        assert!(
            Transform::from_tag(Some("<!DOCTYPE x [<!ENTITY x '2'>]><GDALMetadata/>")).is_err()
        );
    }
}
