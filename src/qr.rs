use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;

use anyhow::{Context, Result};
use gtk4::{gio, glib};
use image::RgbaImage;

use crate::app::App;
use crate::shot::{Area, ResultKind, ShotResult};
use crate::{clipboard, files, notify};

pub fn scan_image(path: &std::path::Path) -> Result<String> {
    let out = Command::new("zbarimg")
        .args(["-q", "--raw", "-Sdisable", "-Sqrcode.enable"])
        .arg(path)
        .output()
        .context("zbarimg is not installed")?;
    Ok(String::from_utf8_lossy(&out.stdout)
        .trim_end_matches('\n')
        .to_owned())
}

pub fn scratch_image(img: &RgbaImage, prefix: &str) -> Result<PathBuf> {
    let dir = files::runtime_dir();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().starts_with(prefix) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let path = dir.join(format!("{prefix}{}.png", files::stamp()));
    files::write_png(&path, img)?;
    Ok(path)
}

pub fn scan(app: &Rc<App>, img: RgbaImage, area: Area) {
    let app = app.clone();
    glib::spawn_future_local(async move {
        let t = app.t;
        let job = gio::spawn_blocking(move || -> Result<(PathBuf, String)> {
            let path = scratch_image(&img, "screepy-scan-")?;
            let text = scan_image(&path)?;
            if !text.is_empty() {
                clipboard::copy_secret(&text)?;
            }
            Ok((path, text))
        })
        .await;
        match job {
            Ok(Ok((path, text))) => {
                let mut r = ShotResult::new(ResultKind::Qr);
                r.empty = text.is_empty();
                r.dims = (if r.empty { t.no_qr } else { t.qr_code }).to_owned();
                r.image = Some(path);
                r.body = text;
                r.what = format!("{} · {}", t.kind(crate::shot::Kind::Qr), files::clock());
                r.area = Some(area);
                app.card.show(&app, r);
            }
            _ => notify::send(t.app, t.qr_failed, ""),
        }
    });
}
