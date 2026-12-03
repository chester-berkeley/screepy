use super::{Backend, Compositor, OutputInfo};
use crate::geom::Rect;

pub struct Generic;

impl Compositor for Generic {
    fn backend(&self) -> Backend {
        Backend::Generic
    }

    fn focused_output(&self) -> Option<String> {
        None
    }

    fn windows(&self, _output: &OutputInfo) -> Vec<Rect> {
        Vec::new()
    }
}
