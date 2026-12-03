use gtk4::gdk;

use super::Overlay;
use crate::geom::Point;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointerEvent {
    Press { at: Point, button: u32, clicks: i32 },
    Motion { at: Point, pressed: bool },
    Release { at: Point, button: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chrome {
    pub handles: bool,
    pub guides: bool,
    pub loupe: bool,
    pub size_pill: bool,
}

impl Default for Chrome {
    fn default() -> Self {
        Self {
            handles: true,
            guides: false,
            loupe: false,
            size_pill: true,
        }
    }
}

pub trait OverlayLayer {
    fn key(&self, _overlay: &Overlay, _key: gdk::Key, _mods: gdk::ModifierType) -> bool {
        false
    }

    fn snapshot(&self, _overlay: &Overlay, _snapshot: &gtk4::Snapshot) {}

    fn wants_pointer(&self, _overlay: &Overlay, _at: Point) -> bool {
        false
    }

    fn pointer(&self, _overlay: &Overlay, _event: PointerEvent) {}

    fn chrome(&self) -> Chrome {
        Chrome::default()
    }

    fn confirm(&self, _overlay: &Overlay) -> bool {
        false
    }

    fn selection_changed(&self, _overlay: &Overlay) {}

    fn detach(&self, _overlay: &Overlay) {}
}
