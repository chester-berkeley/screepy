use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk4::glib;

pub type Ease = fn(f64) -> f64;

pub fn out_cubic(t: f64) -> f64 {
    1.0 - (1.0 - t).powi(3)
}

pub fn in_cubic(t: f64) -> f64 {
    t.powi(3)
}

pub fn out_quad(t: f64) -> f64 {
    1.0 - (1.0 - t).powi(2)
}

pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

#[derive(Clone, Default)]
pub struct Anim(Rc<RefCell<Option<glib::SourceId>>>);

impl Anim {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn running(&self) -> bool {
        self.0.borrow().is_some()
    }

    pub fn stop(&self) {
        if let Some(id) = self.0.borrow_mut().take() {
            id.remove();
        }
    }

    pub fn start<S, D>(&self, ms: u32, ease: Ease, step: S, done: D)
    where
        S: Fn(f64) + 'static,
        D: FnOnce() + 'static,
    {
        self.stop();
        let begin = Instant::now();
        let total = Duration::from_millis(u64::from(ms.max(1)));
        let slot = self.0.clone();
        let done = Cell::new(Some(done));
        step(ease(0.0));
        let id = glib::timeout_add_local(Duration::from_millis(8), move || {
            let p = (begin.elapsed().as_secs_f64() / total.as_secs_f64()).min(1.0);
            step(ease(p));
            if p < 1.0 {
                return glib::ControlFlow::Continue;
            }
            slot.borrow_mut().take();
            if let Some(f) = done.take() {
                f();
            }
            glib::ControlFlow::Break
        });
        self.0.replace(Some(id));
    }
}

#[derive(Clone, Default)]
pub struct Timer(Rc<RefCell<Option<glib::SourceId>>>);

impl Timer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn stop(&self) {
        if let Some(id) = self.0.borrow_mut().take() {
            id.remove();
        }
    }

    pub fn running(&self) -> bool {
        self.0.borrow().is_some()
    }

    pub fn start<F: FnOnce() + 'static>(&self, ms: u32, f: F) {
        self.stop();
        let slot = self.0.clone();
        let id = glib::timeout_add_local_once(Duration::from_millis(u64::from(ms)), move || {
            slot.borrow_mut().take();
            f();
        });
        self.0.replace(Some(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easings_hit_ends() {
        for e in [out_cubic as Ease, in_cubic, out_quad] {
            assert!(e(0.0).abs() < 1e-9);
            assert!((e(1.0) - 1.0).abs() < 1e-9);
        }
        assert!(out_cubic(0.5) > 0.5);
        assert!(in_cubic(0.5) < 0.5);
        assert_eq!(lerp(2.0, 4.0, 0.5), 3.0);
    }
}
