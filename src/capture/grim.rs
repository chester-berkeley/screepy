use std::process::Command;

use anyhow::{Result, bail};
use image::RgbaImage;

pub fn grab(output: &str) -> Result<RgbaImage> {
    let out = Command::new("grim")
        .args(["-t", "png", "-l", "0", "-o", output, "-"])
        .output()
        .map_err(|e| crate::tools::spawn_error("grim", e))?;
    if !out.status.success() {
        bail!(
            "grim failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    let img = image::load_from_memory_with_format(&out.stdout, image::ImageFormat::Png)?;
    let mut rgba = img.to_rgba8();
    for p in rgba.pixels_mut() {
        p.0[3] = 255;
    }
    Ok(rgba)
}
