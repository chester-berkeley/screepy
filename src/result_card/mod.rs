use std::rc::Rc;

use crate::app::App;
use crate::notify;
use crate::shot::{ResultKind, ShotResult};

#[derive(Default)]
pub struct ResultCard;

impl ResultCard {
    pub fn new() -> Self {
        Self
    }

    pub fn show(&self, app: &Rc<App>, result: ShotResult) {
        let t = app.t;
        let summary = match (result.kind, result.empty) {
            (ResultKind::Photo, _) => t.photo_saved,
            (ResultKind::Copy, _) => t.photo_copied,
            (ResultKind::Video, _) => t.video_saved,
            (ResultKind::Gif, _) => t.gif_saved,
            (ResultKind::Text, false) => t.text_copied,
            (ResultKind::Text, true) => t.text_none,
            (ResultKind::Qr, false) => t.qr_copied,
            (ResultKind::Qr, true) => t.qr_none,
        };
        let app_name = if matches!(result.kind, ResultKind::Video | ResultKind::Gif) {
            t.app_rec
        } else {
            t.app
        };
        notify::send(app_name, summary, &result.dims);
    }

    pub fn hide(&self) {}
}
