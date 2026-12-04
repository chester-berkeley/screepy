use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use anyhow::Result;
use gtk4::{gio, glib};
use image::RgbaImage;

use crate::app::App;
use crate::capture;
use crate::config::Config;
use crate::files;
use crate::geom::PixelRect;
use crate::i18n::Strings;
use crate::notify;
use crate::shot::{Area, ResultKind, ShotResult};
use crate::{clipboard, ui};

fn clear_clips(keep: &std::path::Path) {
    let Ok(dir) = std::fs::read_dir(files::runtime_dir()) else {
        return;
    };
    for e in dir.flatten() {
        let p = e.path();
        let name = e.file_name();
        if name.to_string_lossy().starts_with("screepy-clip-") && p != keep {
            let _ = std::fs::remove_file(p);
        }
    }
}

pub fn store_photo(
    img: &RgbaImage,
    copy_only: bool,
    config: &Config,
    t: &Strings,
) -> Result<PathBuf> {
    let path = if copy_only {
        let stem = format!("screepy-clip-{}", files::stamp());
        files::reserve(&files::runtime_dir(), &stem, "png")?
    } else {
        files::reserve(&files::pictures(config, t)?, &files::stamp(), "png")?
    };
    let bytes = files::write_png(&path, img).inspect_err(|_| {
        let _ = std::fs::remove_file(&path);
    })?;
    if copy_only {
        clear_clips(&path);
    }
    if !copy_only {
        clipboard::snapshot("image/png", &bytes);
    }
    clipboard::copy_png(bytes)?;
    Ok(path)
}

pub fn photo(app: &Rc<App>, img: RgbaImage, copy_only: bool, what: String, area: Option<Area>) {
    let config = app.config.borrow().clone();
    let t = app.t;
    let dims = format!("{} × {}", img.width(), img.height());
    let app = app.clone();
    glib::spawn_future_local(async move {
        let saved = gio::spawn_blocking(move || store_photo(&img, copy_only, &config, t)).await;
        match saved {
            Ok(Ok(path)) => {
                let mut r = ShotResult::new(if copy_only {
                    ResultKind::Copy
                } else {
                    ResultKind::Photo
                });
                r.image = Some(path.clone());
                r.file = Some(path);
                r.what = what;
                r.dims = dims;
                r.area = area;
                app.card.show(&app, r);
            }
            Ok(Err(e)) => {
                eprintln!("screepy: {e:#}");
                notify::send(t.app, t.save_failed, "");
            }
            Err(_) => notify::send(t.app, t.save_failed, ""),
        }
    });
}

pub fn grab(
    app: &Rc<App>,
    output: String,
) -> impl std::future::Future<Output = Result<capture::Frame>> {
    let comp = app.compositor.clone();
    async move {
        gio::spawn_blocking(move || capture::grab_output(&output, comp.as_ref()))
            .await
            .unwrap_or_else(|_| Err(anyhow::anyhow!("capture thread failed")))
    }
}

pub fn delayed_photo(
    app: &Rc<App>,
    output: String,
    crop: PixelRect,
    delay: u32,
    what: String,
    area: Area,
) {
    let app = app.clone();
    glib::spawn_future_local(async move {
        glib::timeout_future_seconds(delay).await;
        app.pins.settle().await;
        let job = gio::spawn_blocking(move || {
            let image = capture::grab_unparked(&output)?;
            anyhow::Ok(capture::Frame {
                output,
                image: Arc::new(image),
            })
        })
        .await
        .unwrap_or_else(|_| Err(anyhow::anyhow!("capture thread failed")));
        match job {
            Ok(frame) => photo(&app, frame.crop(crop), false, what, Some(area)),
            Err(e) => {
                eprintln!("screepy: {e:#}");
                notify::send(app.t.app, app.t.failed, "");
            }
        }
    });
}

pub fn screen(app: &Rc<App>) {
    let Some(monitor) = app.focused_monitor() else {
        notify::send(app.t.app, app.t.failed, "");
        return;
    };
    let info = ui::output_info(&monitor);
    let what = format!("{} · {}", app.t.modes[2], files::clock());
    let app = app.clone();
    app.set_capturing(true);
    glib::spawn_future_local(async move {
        app.pins.settle().await;
        let grabbed = grab(&app, info.name.clone()).await;
        app.set_capturing(false);
        match grabbed {
            Ok(frame) => {
                let img = frame.image.as_ref().clone();
                let area = Area {
                    output: info.name.clone(),
                    rect: crate::geom::Rect::new(0.0, 0.0, info.width, info.height),
                };
                photo(&app, img, false, what, Some(area));
            }
            Err(e) => {
                eprintln!("screepy: {e:#}");
                notify::send(app.t.app, app.t.failed, "");
            }
        }
    });
}
