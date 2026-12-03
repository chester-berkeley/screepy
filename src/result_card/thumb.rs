use std::path::Path;

use anyhow::Result;
use image::RgbaImage;
use image::imageops::{self, FilterType};

use crate::geom::PixelRect;
use crate::pins::load;

pub const MAX_W: f64 = 300.0;
pub const MAX_H: f64 = 172.0;
pub const MIN_SIDE: f64 = 48.0;

pub fn frame_size(sw: f64, sh: f64, max_w: f64, max_h: f64) -> (f64, f64) {
    let aspect = if sw > 0.0 && sh > 0.0 {
        (sw / sh).clamp(0.75, 3.2)
    } else {
        max_w / max_h
    };
    let fit = (max_w / aspect).min(max_h);
    (
        (fit * aspect).round().max(MIN_SIDE),
        fit.round().max(MIN_SIDE),
    )
}

pub fn visible_part(sw: u32, sh: u32, bw: f64, bh: f64) -> PixelRect {
    if sw == 0 || sh == 0 || bw <= 0.0 || bh <= 0.0 {
        return PixelRect::default();
    }
    let k = (bw / f64::from(sw)).max(bh / f64::from(sh));
    let w = ((bw / k).round() as u32).clamp(1, sw);
    let h = ((bh / k).round() as u32).clamp(1, sh);
    PixelRect {
        x: (sw - w) / 2,
        y: 0,
        w,
        h,
    }
}

pub struct Thumb {
    pub image: RgbaImage,
    pub source: (u32, u32),
}

pub fn make(path: &Path, density: f64) -> Result<Thumb> {
    let img = load::first_frame(path)?;
    let (sw, sh) = img.dimensions();
    let (bw, bh) = frame_size(f64::from(sw), f64::from(sh), MAX_W, MAX_H);
    let part = visible_part(sw, sh, bw, bh);
    let cropped = imageops::crop_imm(&img, part.x, part.y, part.w, part.h).to_image();
    let tw = (bw * density).round() as u32;
    let th = (bh * density).round() as u32;
    let image = if cropped.width() > tw && tw > 0 && th > 0 {
        imageops::resize(&cropped, tw, th, FilterType::Triangle)
    } else {
        cropped
    };
    Ok(Thumb {
        image,
        source: (sw, sh),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_follows_clamped_aspect() {
        assert_eq!(frame_size(1920.0, 1080.0, MAX_W, MAX_H), (300.0, 169.0));
        assert_eq!(frame_size(800.0, 8000.0, MAX_W, MAX_H), (129.0, 172.0));
        assert_eq!(frame_size(8000.0, 100.0, MAX_W, MAX_H), (300.0, 94.0));
        assert_eq!(frame_size(0.0, 0.0, MAX_W, MAX_H), (300.0, 172.0));
        assert_eq!(frame_size(10.0, 10.0, MAX_W, MAX_H), (172.0, 172.0));
    }

    #[test]
    fn tall_images_show_their_top() {
        let (bw, bh) = frame_size(800.0, 8000.0, MAX_W, MAX_H);
        let p = visible_part(800, 8000, bw, bh);
        assert_eq!((p.x, p.y, p.w), (0, 0, 800));
        assert!((f64::from(p.h) - 800.0 / 0.75).abs() <= 2.0);
    }

    #[test]
    fn wide_images_are_centred() {
        let (bw, bh) = frame_size(8000.0, 100.0, MAX_W, MAX_H);
        let p = visible_part(8000, 100, bw, bh);
        assert_eq!(p.h, 100);
        assert!((f64::from(p.w) - 319.0).abs() <= 2.0);
        assert_eq!(p.x, (8000 - p.w) / 2);
    }

    #[test]
    fn normal_images_are_whole() {
        let (bw, bh) = frame_size(1920.0, 1080.0, MAX_W, MAX_H);
        let p = visible_part(1920, 1080, bw, bh);
        assert!(p.x <= 2 && p.y == 0);
        assert!(p.w >= 1915 && p.h == 1080 || p.w == 1920 && p.h >= 1075);
    }
}
