use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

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

// ---- languages

pub fn parse_list_langs(out: &str) -> Vec<String> {
    out.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.contains(' ') && !l.ends_with(':'))
        .map(String::from)
        .collect()
}

fn installed_langs() -> Option<&'static [String]> {
    static LANGS: OnceLock<Option<Vec<String>>> = OnceLock::new();
    LANGS
        .get_or_init(|| {
            let out = Command::new("tesseract")
                .arg("--list-langs")
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .ok()?;
            let langs = parse_list_langs(&String::from_utf8_lossy(&out.stdout));
            (out.status.success() && !langs.is_empty()).then_some(langs)
        })
        .as_deref()
}

pub fn pick_langs(wanted: &str, installed: &[String]) -> (String, Vec<String>) {
    let has = |l: &str| installed.iter().any(|i| i == l);
    let (kept, missing): (Vec<&str>, Vec<&str>) = wanted
        .split('+')
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .partition(|l| has(l));
    let missing = missing.into_iter().map(String::from).collect();
    if !kept.is_empty() {
        return (kept.join("+"), missing);
    }
    let fallback = if has("eng") {
        "eng"
    } else {
        installed
            .iter()
            .map(String::as_str)
            .find(|l| *l != "osd" && *l != "equ")
            .unwrap_or("eng")
    };
    (fallback.into(), missing)
}

fn resolve_langs(wanted: &str) -> String {
    static WARNED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let Some(installed) = installed_langs() else {
        return wanted.into();
    };
    let (langs, missing) = pick_langs(wanted, installed);
    let mut warned = WARNED.lock().unwrap_or_else(PoisonError::into_inner);
    for l in missing {
        if !warned.contains(&l) {
            eprintln!("screepy: OCR language `{l}` is not installed for tesseract, using {langs}");
            warned.push(l);
        }
    }
    langs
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
        .map_err(|e| crate::tools::spawn_error("tesseract", e))?;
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
    let tsv = tesseract(&path, &resolve_langs(langs), job);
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

    fn langs(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn list_langs_output_is_parsed() {
        let out = "List of available languages in \"/usr/share/tessdata/\" (3):\neng\nosd\ntur\n";
        assert_eq!(parse_list_langs(out), langs(&["eng", "osd", "tur"]));
    }

    #[test]
    fn installed_languages_are_kept() {
        let (l, missing) = pick_langs("tur+eng", &langs(&["eng", "osd", "tur"]));
        assert_eq!(l, "tur+eng");
        assert!(missing.is_empty());
    }

    #[test]
    fn missing_languages_are_dropped() {
        let (l, missing) = pick_langs("tur+eng", &langs(&["eng", "osd"]));
        assert_eq!(l, "eng");
        assert_eq!(missing, ["tur"]);
    }

    #[test]
    fn nothing_installed_falls_back() {
        let (l, missing) = pick_langs("tur", &langs(&["eng", "osd"]));
        assert_eq!((l.as_str(), missing), ("eng", langs(&["tur"])));
        let (l, _) = pick_langs("tur", &langs(&["osd", "deu"]));
        assert_eq!(l, "deu");
    }

    #[test]
    fn light_crops_stay() {
        let img = RgbaImage::from_pixel(4, 4, Rgba([240, 240, 240, 255]));
        let (g, _) = prepare(&img);
        assert!(mean(&g) > 200.0);
    }
}
