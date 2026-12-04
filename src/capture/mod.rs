mod grim;
mod pixels;
mod wayland;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::Result;
use image::RgbaImage;

use crate::compositor::Compositor;
use crate::geom::PixelRect;

#[derive(Clone)]
pub struct Frame {
    pub output: String,
    pub image: Arc<RgbaImage>,
}

impl Frame {
    pub fn width(&self) -> u32 {
        self.image.width()
    }

    pub fn height(&self) -> u32 {
        self.image.height()
    }

    pub fn crop(&self, r: PixelRect) -> RgbaImage {
        let x = r.x.min(self.width().saturating_sub(1));
        let y = r.y.min(self.height().saturating_sub(1));
        let w = r.w.min(self.width() - x).max(1);
        let h = r.h.min(self.height() - y).max(1);
        image::imageops::crop_imm(self.image.as_ref(), x, y, w, h).to_image()
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let x = x.min(self.width().saturating_sub(1));
        let y = y.min(self.height().saturating_sub(1));
        self.image.get_pixel(x, y).0
    }
}

static CAPTURE: Mutex<()> = Mutex::new(());

fn capture_lock() -> MutexGuard<'static, ()> {
    CAPTURE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn native_or_grim(output: &str) -> Result<RgbaImage> {
    wayland::grab(output).or_else(|e| {
        eprintln!("screepy: native capture failed ({e:#}), using grim");
        grim::grab(output)
    })
}

pub fn grab_unparked(output: &str) -> Result<RgbaImage> {
    let _guard = capture_lock();
    native_or_grim(output)
}

pub fn grab_output(output: &str, compositor: &dyn Compositor) -> Result<Frame> {
    let _guard = capture_lock();
    let parked = compositor.park_pointer(output);
    let result = native_or_grim(output);
    if let Some(p) = parked {
        compositor.unpark_pointer(p);
    }
    Ok(Frame {
        output: output.to_owned(),
        image: Arc::new(result?),
    })
}
