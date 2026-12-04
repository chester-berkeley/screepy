use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context, Result, bail};
use image::imageops::{self, FilterType};
use image::{GrayImage, RgbaImage};
use rustix::process::Signal;

use super::model::Doc;
use crate::{files, qr, record};

pub const IMAGE_PREFIX: &str = "screepy-text-";

#[derive(Default)]
struct Slot {
    cancelled: bool,
    child: Option<Child>,
}

#[derive(Clone, Default)]
pub struct Job(Arc<Mutex<Slot>>);

fn stop(child: Option<Child>) {
    if let Some(mut c) = child {
        let _ = c.kill();
        let _ = c.wait();
    }
}

impl Job {
    fn with<T>(&self, f: impl FnOnce(&mut Slot) -> T) -> T {
        f(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn kill(&self) {
        stop(self.with(|s| {
            s.cancelled = true;
            s.child.take()
        }));
    }

    fn put(&self, child: Child) {
        stop(self.with(|s| {
            if s.cancelled {
                Some(child)
            } else {
                s.child = Some(child);
                None
            }
        }));
    }

    fn take(&self) -> Option<Child> {
        self.with(|s| s.child.take())
    }
}

pub struct Outcome {
    pub doc: Doc,
    pub image: PathBuf,
}

// ---- preprocessing

pub fn upscale_for(w: u32, h: u32) -> u32 {
    let px = u64::from(w) * u64::from(h);
    if px <= 300_000 {
        3
    } else if px <= 4_000_000 {
        2
    } else {
        1
    }
}

pub fn mean(img: &GrayImage) -> f64 {
    let n = img.as_raw().len();
    if n == 0 {
        return 255.0;
    }
    img.as_raw().iter().map(|&v| u64::from(v)).sum::<u64>() as f64 / n as f64
}

pub fn prepare(img: &RgbaImage) -> (GrayImage, u32) {
    let mut grey = imageops::grayscale(img);
    if mean(&grey) < 110.0 {
        imageops::invert(&mut grey);
    }
    let s = upscale_for(img.width(), img.height());
    if s > 1 {
        grey = imageops::resize(
            &grey,
            img.width() * s,
            img.height() * s,
            FilterType::Lanczos3,
        );
    }
    (grey, s)
}

// ---- tesseract

fn tesseract(path: &Path, langs: &str, job: &Job) -> Result<Option<String>> {
    let mut child = record::child::tie(&mut Command::new("tesseract"), Signal::TERM)
        .arg(path)
        .args(["stdout", "--oem", "1", "--psm", "3", "-l", langs])
        .args(["--dpi", "300", "tsv"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("tesseract is not installed")?;
    let mut out = child.stdout.take().context("tesseract has no output")?;
    job.put(child);
    let mut tsv = String::new();
    let read = out.read_to_string(&mut tsv);
    let Some(mut child) = job.take() else {
        return Ok(None);
    };
    let status = child.wait()?;
    read?;
    if !status.success() {
        bail!("tesseract failed");
    }
    Ok(Some(tsv))
}

pub fn run(img: &RgbaImage, langs: &str, job: &Job) -> Result<Option<Outcome>> {
    if img.width() == 0 || img.height() == 0 {
        bail!("empty area");
    }
    let image = qr::scratch_image(img, IMAGE_PREFIX)?;
    let (work, s) = prepare(img);
    let path = files::runtime_dir().join(format!(
        "screepy-ocrwork-{}-{}.png",
        std::process::id(),
        files::stamp()
    ));
    work.save(&path)
        .context("could not write the scratch image")?;
    let tsv = tesseract(&path, langs, job);
    let _ = std::fs::remove_file(&path);
    Ok(tsv?.map(|tsv| Outcome {
        doc: Doc::from_tsv(&tsv, f64::from(s)),
        image,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn upscale_steps() {
        assert_eq!(upscale_for(500, 600), 3);
        assert_eq!(upscale_for(1000, 1000), 2);
        assert_eq!(upscale_for(2000, 2000), 2);
        assert_eq!(upscale_for(3840, 2160), 1);
    }

    #[test]
    fn dark_crops_are_inverted_and_upscaled() {
        let img = RgbaImage::from_pixel(10, 4, Rgba([20, 20, 20, 255]));
        let (g, s) = prepare(&img);
        assert_eq!(s, 3);
        assert_eq!(g.dimensions(), (30, 12));
        assert!(mean(&g) > 200.0);
    }

    #[test]
    fn light_crops_stay() {
        let img = RgbaImage::from_pixel(4, 4, Rgba([240, 240, 240, 255]));
        let (g, _) = prepare(&img);
        assert!(mean(&g) > 200.0);
    }
}
