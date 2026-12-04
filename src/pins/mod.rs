mod layer;
pub mod load;
mod menu;
pub mod place;

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use gtk4::{gdk, glib, prelude::*};

use crate::app::App;
use crate::shot::Area;
use crate::ui;

use layer::PinLayer;

const SETTLE_MAX: Duration = Duration::from_millis(250);

#[derive(Default)]
pub struct Pins {
    layers: RefCell<Vec<Rc<PinLayer>>>,
    serial: Cell<u64>,
}

impl Pins {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&self, app: &Rc<App>, path: &Path, origin: Option<Area>) -> Result<()> {
        if !path.is_file() {
            return Err(anyhow!("{}: {}", app.t.pin_failed, path.display()));
        }
        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        if let Err(e) = load::probe(&path) {
            return Err(anyhow!("{}: {e}", app.t.pin_failed));
        }
        let monitor = origin
            .as_ref()
            .and_then(|a| ui::monitor_named(&a.output))
            .or_else(|| app.focused_monitor())
            .ok_or_else(|| anyhow!(app.t.pin_failed))?;
        let name = monitor
            .connector()
            .map(|s| s.to_string())
            .unwrap_or_default();
        let area = origin
            .filter(|a| a.output == name && a.rect.usable())
            .map(|a| a.rect);
        let layer = self.layer_for(app, &monitor, &name);
        self.serial.set(self.serial.get() + 1);
        layer.add(self.serial.get(), path, area);
        Ok(())
    }

    fn layer_for(&self, app: &Rc<App>, monitor: &gtk4::gdk::Monitor, name: &str) -> Rc<PinLayer> {
        if let Some(l) = self.layers.borrow().iter().find(|l| l.output == name) {
            return l.clone();
        }
        let l = PinLayer::new(app, monitor, name);
        self.layers.borrow_mut().push(l.clone());
        l
    }

    pub(crate) fn drop_layer(&self, output: &str) {
        self.layers.borrow_mut().retain(|l| l.output != output);
    }

    pub fn close_all(&self, _app: &Rc<App>) {
        let layers: Vec<_> = self.layers.borrow().clone();
        for l in layers {
            l.close_all();
        }
    }

    pub async fn settle(&self) {
        let layers: Vec<_> = self.layers.borrow().clone();
        let waits: Vec<_> = layers
            .into_iter()
            .filter_map(|l| l.vanish().map(|w| (l, w)))
            .collect();
        if waits.is_empty() {
            return;
        }
        let start = Instant::now();
        while waits.iter().any(|(_, w)| !w.done()) && start.elapsed() < SETTLE_MAX {
            glib::timeout_future(Duration::from_millis(4)).await;
        }
        for (l, w) in waits {
            w.finish();
            l.drop_closed();
        }
        if let Some(d) = gdk::Display::default() {
            d.flush();
            d.sync();
        }
    }

    pub fn count(&self) -> usize {
        self.layers.borrow().iter().map(|l| l.len()).sum()
    }
}
