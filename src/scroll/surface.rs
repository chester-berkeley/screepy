use std::cell::RefCell;
use std::rc::Rc;

use gtk4::{gdk, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use image::RgbaImage;

use crate::app::App;
use crate::theme::Theme;
use crate::ui;

pub const PAD: i32 = 8;

pub fn layer_window(app: &Rc<App>, monitor: &gdk::Monitor, keyboard: KeyboardMode) -> gtk4::Window {
    let window = gtk4::Window::new();
    window.set_application(Some(&app.gtk));
    window.add_css_class("screepy");
    window.set_decorated(false);
    window.init_layer_shell();
    window.set_layer(Layer::Overlay);
    window.set_namespace(Some("screepy"));
    window.set_exclusive_zone(-1);
    window.set_keyboard_mode(keyboard);
    window.set_monitor(Some(monitor));
    window
}

pub fn fullscreen(window: &gtk4::Window) {
    for e in [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom] {
        window.set_anchor(e, true);
    }
}

pub fn click_through(window: &gtk4::Window) {
    let empty = |w: &gtk4::Window| {
        if let Some(s) = w.surface() {
            s.set_input_region(Some(&gtk4::cairo::Region::create()));
        }
    };
    window.connect_realize(empty);
    window.connect_map(empty);
}

pub fn texture(img: RgbaImage) -> gdk::Texture {
    let (w, h) = (img.width(), img.height());
    let bytes = glib::Bytes::from_owned(img.into_raw());
    gdk::MemoryTexture::new(
        w as i32,
        h as i32,
        gdk::MemoryFormat::R8g8b8a8,
        &bytes,
        w as usize * 4,
    )
    .upcast()
}

pub fn others(name: &str) -> Vec<gdk::Monitor> {
    ui::monitors()
        .into_iter()
        .filter(|m| m.connector().as_deref() != Some(name))
        .collect()
}

pub fn measure(w: &impl IsA<gtk4::Widget>) -> (f64, f64) {
    let (_, nw, _, _) = w.measure(gtk4::Orientation::Horizontal, -1);
    let (_, nh, _, _) = w.measure(gtk4::Orientation::Vertical, -1);
    (f64::from(nw), f64::from(nh))
}

thread_local! {
    static CSS: RefCell<Option<gtk4::CssProvider>> = const { RefCell::new(None) };
}

pub fn install_css(theme: &Theme) {
    let Some(display) = gdk::Display::default() else {
        return;
    };
    let css = format!(
        ".screepy .pill.hot {{ background-color: {}; }}\n\
         .screepy .clock {{ font-family: \"{}\"; font-size: {}px; font-weight: 600; color: {}; padding: 0 6px; }}\n",
        theme.c("hot").css(),
        theme.mono,
        theme.m.size,
        theme.c("text").css(),
    );
    let provider = gtk4::CssProvider::new();
    provider.load_from_string(&css);
    CSS.with(|slot| {
        if let Some(old) = slot.replace(Some(provider.clone())) {
            gtk4::style_context_remove_provider_for_display(&display, &old);
        }
    });
    gtk4::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk4::STYLE_PROVIDER_PRIORITY_USER,
    );
}
