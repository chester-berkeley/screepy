use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{DynamicImage, ImageEncoder, RgbaImage};

use crate::config::Config;
use crate::i18n::Strings;

fn folder(base: Option<PathBuf>, fallback: &str, name: &str) -> Result<PathBuf> {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let base = base
        .filter(|d| *d != home)
        .unwrap_or_else(|| home.join(fallback));
    let dir = base.join(name);
    std::fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    Ok(dir)
}

pub fn pictures(config: &Config, t: &Strings) -> Result<PathBuf> {
    folder(
        dirs::picture_dir(),
        "Pictures",
        config.folders.pictures.as_deref().unwrap_or(t.pictures_dir),
    )
}

pub fn videos(config: &Config, t: &Strings) -> Result<PathBuf> {
    folder(
        dirs::video_dir(),
        "Videos",
        config.folders.videos.as_deref().unwrap_or(t.videos_dir),
    )
}

pub fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

pub fn stamp() -> String {
    chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string()
}

pub fn clock() -> String {
    chrono::Local::now().format("%H:%M").to_string()
}

pub fn unique(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|i| dir.join(format!("{stem}-{i}.{ext}")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

pub fn encode_png(img: &RgbaImage) -> Result<Vec<u8>> {
    let rgb = DynamicImage::ImageRgba8(img.clone()).into_rgb8();
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive)
        .write_image(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            image::ExtendedColorType::Rgb8,
        )?;
    Ok(out)
}

pub fn write_png(path: &Path, img: &RgbaImage) -> Result<Vec<u8>> {
    let bytes = encode_png(img)?;
    let tmp = path.with_extension("png.part");
    {
        let mut f = BufWriter::new(
            File::create(&tmp).with_context(|| format!("cannot write {}", tmp.display()))?,
        );
        std::io::Write::write_all(&mut f, &bytes)?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(bytes)
}

pub fn file_uri(path: &Path) -> String {
    let mut s = String::from("file://");
    for b in path.to_string_lossy().bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_escapes() {
        assert_eq!(
            file_uri(Path::new("/a b/ç.png")),
            "file:///a%20b/%C3%A7.png"
        );
    }

    #[test]
    fn png_is_opaque_rgb() {
        let img = RgbaImage::from_pixel(3, 2, image::Rgba([10, 20, 30, 0]));
        let bytes = encode_png(&img).unwrap();
        let back = image::load_from_memory(&bytes).unwrap();
        assert_eq!(back.color(), image::ColorType::Rgb8);
        assert_eq!(back.to_rgb8().get_pixel(2, 1).0, [10, 20, 30]);
    }
}
