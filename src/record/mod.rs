use std::rc::Rc;

use crate::app::App;
use crate::compositor::OutputInfo;
use crate::geom::{PixelRect, Rect};
use crate::notify;
use crate::shot::Kind;

#[derive(Clone, Debug)]
pub struct RecordRequest {
    pub kind: Kind,
    pub output: OutputInfo,
    pub area: Rect,
    pub crop: PixelRect,
    pub k: f64,
    pub full: bool,
    pub delay: u32,
    pub audio: bool,
}

#[derive(Default)]
pub struct Recorder;

impl Recorder {
    pub fn new() -> Self {
        Self
    }

    pub fn busy(&self) -> bool {
        false
    }

    pub fn start(&self, app: &Rc<App>, _req: RecordRequest) {
        notify::send(app.t.app_rec, app.t.unavailable, "");
    }

    pub fn stop(&self, _app: &Rc<App>) {}
}
