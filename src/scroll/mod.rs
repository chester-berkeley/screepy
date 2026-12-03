use std::rc::Rc;

use crate::app::App;
use crate::compositor::OutputInfo;
use crate::geom::{PixelRect, Rect};
use crate::notify;

#[derive(Clone, Debug)]
pub struct ScrollRequest {
    pub output: OutputInfo,
    pub area: Rect,
    pub crop: PixelRect,
    pub k: f64,
}

#[derive(Default)]
pub struct Scroller;

impl Scroller {
    pub fn new() -> Self {
        Self
    }

    pub fn busy(&self) -> bool {
        false
    }

    pub fn start(&self, app: &Rc<App>, _req: ScrollRequest) {
        notify::send(app.t.app, app.t.unavailable, "");
    }

    pub fn finish(&self, _app: &Rc<App>) {}

    pub fn cancel(&self, _app: &Rc<App>) {}
}
