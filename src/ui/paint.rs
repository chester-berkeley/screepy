use std::cell::RefCell;

use gtk4::{glib, prelude::*, subclass::prelude::*};

type DrawFn = Box<dyn Fn(&PaintArea, &gtk4::Snapshot, f64, f64)>;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct PaintArea {
        pub draw: RefCell<Option<DrawFn>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for PaintArea {
        const NAME: &'static str = "ScreepyPaintArea";
        type Type = super::PaintArea;
        type ParentType = gtk4::Widget;
    }

    impl ObjectImpl for PaintArea {}

    impl WidgetImpl for PaintArea {
        fn snapshot(&self, snapshot: &gtk4::Snapshot) {
            let obj = self.obj();
            if let Some(f) = self.draw.borrow().as_ref() {
                f(
                    &obj,
                    snapshot,
                    f64::from(obj.width()),
                    f64::from(obj.height()),
                );
            }
        }
    }
}

glib::wrapper! {
    pub struct PaintArea(ObjectSubclass<imp::PaintArea>)
        @extends gtk4::Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

impl Default for PaintArea {
    fn default() -> Self {
        Self::new()
    }
}

impl PaintArea {
    pub fn new() -> Self {
        glib::Object::new()
    }

    pub fn set_draw<F: Fn(&PaintArea, &gtk4::Snapshot, f64, f64) + 'static>(&self, f: F) {
        self.imp().draw.replace(Some(Box::new(f)));
        self.queue_draw();
    }
}
