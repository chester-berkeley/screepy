use std::path::Path;
use std::rc::Rc;

use anyhow::{Result, anyhow};

use crate::app::App;
use crate::shot::Area;

#[derive(Default)]
pub struct Pins;

impl Pins {
    pub fn new() -> Self {
        Self
    }

    pub fn add(&self, app: &Rc<App>, _path: &Path, _origin: Option<Area>) -> Result<()> {
        Err(anyhow!(app.t.unavailable))
    }

    pub fn close_all(&self, _app: &Rc<App>) {}

    pub fn count(&self) -> usize {
        0
    }
}
