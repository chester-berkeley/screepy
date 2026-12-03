use std::process::Command;
use std::rc::Rc;

use anyhow::{Context, Result, bail};
use gtk4::{gio, glib};

use crate::app::App;
use crate::geom::Rect;
use crate::shot::{Kind, ResultKind, ShotResult};
use crate::ui::overlay::Overlay;
use crate::{clipboard, files, notify, qr};

pub fn languages(app: &App) -> String {
    let langs = app.config.borrow().ocr.languages.join("+");
    if langs.is_empty() {
        "eng".into()
    } else {
        langs
    }
}

pub fn recognise(path: &std::path::Path, langs: &str) -> Result<String> {
    let out = Command::new("tesseract")
        .arg(path)
        .args(["stdout", "--oem", "1", "--psm", "3", "-l", langs])
        .output()
        .context("tesseract is not installed")?;
    if !out.status.success() {
        bail!(
            "tesseract failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

pub fn open(overlay: &Overlay, area: Rect) {
    let Some(c) = overlay.crop_of(&area) else {
        return;
    };
    let img = overlay.frame().crop(c);
    let app: Rc<App> = overlay.app();
    let shot_area = crate::shot::Area {
        output: overlay.output().name.clone(),
        rect: area,
    };
    overlay.close();
    let langs = languages(&app);
    glib::spawn_future_local(async move {
        let t = app.t;
        let job = gio::spawn_blocking(move || -> Result<(std::path::PathBuf, String)> {
            let path = qr::scratch_image(&img, "screepy-ocr-")?;
            let text = recognise(&path, &langs)?;
            if !text.is_empty() {
                clipboard::copy_text(&text)?;
            }
            Ok((path, text))
        })
        .await;
        match job {
            Ok(Ok((path, text))) => {
                let mut r = ShotResult::new(ResultKind::Text);
                r.empty = text.is_empty();
                r.dims = if r.empty {
                    t.no_text.to_owned()
                } else {
                    (t.lines)(text.lines().count(), text.chars().count())
                };
                r.image = Some(path);
                r.body = text;
                r.what = format!("{} · {}", t.kind(Kind::Text), files::clock());
                r.area = Some(shot_area);
                app.card.show(&app, r);
            }
            _ => notify::send(t.app, t.text_failed, ""),
        }
    });
}
