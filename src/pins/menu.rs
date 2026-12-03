use std::rc::{Rc, Weak};

use gtk4::{gdk, glib, prelude::*};

use super::layer::{Pin, PinLayer, save_copy};
use crate::desk;
use crate::geom::Point;

const LIST_WIDTH: i32 = 220;
const SAVE_WIDTH: i32 = 336;
const OPACITIES: [u32; 4] = [100, 75, 50, 25];

pub struct Menu {
    pub uid: u64,
    popover: gtk4::Popover,
}

pub fn close(layer: &PinLayer) {
    let taken = layer.menu.borrow_mut().take();
    if let Some(m) = taken {
        m.popover.popdown();
        m.popover.unparent();
    }
}

type Act = Rc<dyn Fn(&dyn Fn(&PinLayer, &Rc<Pin>))>;

fn actor(layer: &Rc<PinLayer>, pin: &Rc<Pin>) -> Act {
    let (w, p): (Weak<PinLayer>, Weak<Pin>) = (Rc::downgrade(layer), Rc::downgrade(pin));
    Rc::new(move |f| {
        let (Some(l), Some(p)) = (w.upgrade(), p.upgrade()) else {
            return;
        };
        close(&l);
        f(&l, &p);
        l.refresh();
    })
}

fn entry(text: &str, hint: &str, on: bool, danger: bool) -> gtk4::Button {
    let b = gtk4::Button::new();
    b.add_css_class("entry");
    if danger {
        b.add_css_class("danger");
    }
    b.set_focusable(false);
    b.set_cursor_from_name(Some("pointer"));
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    let name = gtk4::Label::new(Some(text));
    name.add_css_class("name");
    name.set_hexpand(true);
    name.set_xalign(0.0);
    row.append(&name);
    if on {
        let dot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        dot.add_css_class("dot");
        dot.set_valign(gtk4::Align::Center);
        dot.set_margin_end(2);
        row.append(&dot);
    } else if !hint.is_empty() {
        let h = gtk4::Label::new(Some(hint));
        h.add_css_class("hint");
        row.append(&h);
    }
    b.set_child(Some(&row));
    b
}

fn chip(text: &str, on: bool) -> gtk4::Button {
    let b = gtk4::Button::with_label(text);
    b.add_css_class("chip");
    if on {
        b.add_css_class("on");
    }
    b.set_focusable(false);
    b.set_cursor_from_name(Some("pointer"));
    b
}

fn rule() -> gtk4::Box {
    let r = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    r.add_css_class("rule");
    r
}

fn list(layer: &Rc<PinLayer>, pin: &Rc<Pin>) -> gtk4::Box {
    let Some(app) = layer.app() else {
        return gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    };
    let m = &app.t.menu;
    let act = actor(layer, pin);
    let col = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    col.set_size_request(LIST_WIDTH, -1);

    let add = |b: &gtk4::Button, f: fn(&PinLayer, &Rc<Pin>)| {
        let act = act.clone();
        b.connect_clicked(move |_| act(&f));
        col.append(b);
    };
    add(&entry(m.copy, "ctrl+c", false, false), |l, p| l.copy(p));
    add(&entry(m.save_as, "ctrl+s", false, false), |l, p| {
        l.save_as(p)
    });
    add(&entry(m.open, "o", false, false), |l, p| l.open(p));
    add(&entry(m.folder, "", false, false), |l, p| l.reveal(p));
    col.append(&rule());

    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 2);
    row.set_margin_start(10);
    row.set_margin_end(2);
    let label = gtk4::Label::new(Some(m.opacity));
    label.add_css_class("dim");
    label.set_hexpand(true);
    label.set_xalign(0.0);
    row.append(&label);
    let current = (pin.op.get() * 100.0).round() as u32;
    let chips: Vec<gtk4::Button> = OPACITIES
        .iter()
        .map(|v| chip(&v.to_string(), *v == current))
        .collect();
    for (i, c) in chips.iter().enumerate() {
        let (w, p) = (Rc::downgrade(layer), Rc::downgrade(pin));
        let all = chips.clone();
        let value = OPACITIES[i];
        c.connect_clicked(move |_| {
            if let (Some(l), Some(p)) = (w.upgrade(), p.upgrade()) {
                l.set_opacity(&p, f64::from(value) / 100.0);
            }
            for (j, other) in all.iter().enumerate() {
                if j == i {
                    other.add_css_class("on");
                } else {
                    other.remove_css_class("on");
                }
            }
        });
        row.append(c);
    }
    col.append(&row);

    let through = entry(m.through, "t", pin.through.get(), false);
    through.set_margin_top(2);
    add(&through, |l, p| l.set_through(p, !p.through.get()));
    col.append(&rule());
    add(&entry(m.close, "esc", false, false), |l, p| l.close(p));
    if layer.pin_count() > 1 {
        add(&entry(m.close_all, "", false, true), |l, _| {
            if let Some(app) = l.app() {
                app.pins.close_all(&app);
            }
        });
    }
    col
}

fn save_body(layer: &Rc<PinLayer>, pin: &Rc<Pin>) -> (gtk4::Box, gtk4::Entry) {
    let col = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    col.set_size_request(SAVE_WIDTH, -1);
    let field = gtk4::Entry::new();
    let Some(app) = layer.app() else {
        return (col, field);
    };
    let t = app.t;
    let title = gtk4::Label::new(Some(t.menu.save_as));
    title.add_css_class("title");
    title.set_xalign(0.0);
    col.append(&title);

    let path = pin.path.to_string_lossy().into_owned();
    field.set_text(&path);
    col.append(&field);

    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
    buttons.set_halign(gtk4::Align::End);
    let cancel = chip(t.cancel, false);
    cancel.add_css_class("wide");
    let save = chip(t.save, true);
    save.add_css_class("wide");
    buttons.append(&cancel);
    buttons.append(&save);
    col.append(&buttons);

    let w = Rc::downgrade(layer);
    cancel.connect_clicked(move |_| {
        if let Some(l) = w.upgrade() {
            close(&l);
            l.refresh();
        }
    });
    let (w, p) = (Rc::downgrade(layer), Rc::downgrade(pin));
    let commit = Rc::new(move |text: String| {
        let dst = desk::expand_home(&text);
        if dst.as_os_str().is_empty() {
            return;
        }
        let (Some(l), Some(p)) = (w.upgrade(), p.upgrade()) else {
            return;
        };
        close(&l);
        save_copy(&p.path, &dst);
        l.refresh();
    });
    let c = commit.clone();
    field.connect_activate(move |f| c(f.text().to_string()));
    let f = field.clone();
    save.connect_clicked(move |_| commit(f.text().to_string()));

    let (a, b) = desk::stem_range(&path);
    let f = field.clone();
    field.connect_map(move |_| {
        let f = f.clone();
        glib::idle_add_local_once(move || {
            f.grab_focus();
            f.select_region(a as i32, b as i32);
        });
    });
    (col, field)
}

pub fn open(layer: &Rc<PinLayer>, pin: &Rc<Pin>, at: Point, saving: bool) {
    close(layer);
    let pop = gtk4::Popover::new();
    pop.add_css_class("screepy-menu");
    if saving {
        pop.add_css_class("saving");
    }
    pop.set_has_arrow(false);
    pop.set_autohide(true);
    pop.set_position(gtk4::PositionType::Bottom);
    let (body, width, pad) = if saving {
        (save_body(layer, pin).0, SAVE_WIDTH, 13)
    } else {
        (list(layer, pin), LIST_WIDTH, 7)
    };
    pop.set_child(Some(&body));
    pop.set_parent(&layer.root);
    pop.set_pointing_to(Some(&gdk::Rectangle::new(at.x as i32, at.y as i32, 1, 1)));
    pop.set_offset(width / 2 + pad, 0);
    let w = Rc::downgrade(layer);
    pop.connect_closed(move |p| {
        let p = p.clone();
        let w = w.clone();
        glib::idle_add_local_once(move || {
            let Some(l) = w.upgrade() else { return };
            let mine = l.menu.borrow().as_ref().is_some_and(|m| m.popover == p);
            if mine {
                close(&l);
            }
            l.refresh();
        });
    });
    layer.menu.replace(Some(Menu {
        uid: pin.uid,
        popover: pop.clone(),
    }));
    layer.refresh();
    pop.popup();
}
