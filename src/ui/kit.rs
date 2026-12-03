use std::cell::Cell;

use gtk4::{cairo, gdk, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use image::RgbaImage;

use crate::geom::Rect;

// ---- css shared by pins and the result card

const CSS: &str = r#"
.screepy .thumbcard {
  background-color: @raised; border: 1px solid @edge; border-radius: 12px; padding: 6px;
  box-shadow: 0 6px 22px -2px @shadow, inset 0 1px 0 @lift;
}
.screepy .thumbcard .dims { color: @bright; font-weight: 600; }
.screepy .thumbcard .what { color: @dim; }
.screepy .thumbcard .body { color: @text; font-family: "JetBrains Mono", monospace; font-size: 11px; }
.screepy .thumbcard .status { color: @dim; font-size: 11px; }
.screepy .thumbcard .status.empty { color: @hot; }
.screepy .toolbar.bare { background: none; border: none; box-shadow: none; padding: 0; }
popover.screepy-menu { background: none; padding: 0; }
popover.screepy-menu > contents {
  background-color: @bar; border: 1px solid @barEdge; border-radius: 10px; padding: 6px;
  box-shadow: none; color: @text;
}
popover.screepy-menu.saving > contents { padding: 12px; }
popover.screepy-menu label { font-family: "Inter", sans-serif; font-size: 12px; color: @text; }
popover.screepy-menu button.entry {
  min-height: 28px; padding: 0 10px; margin: 0; border: none; border-radius: 6px;
  background: transparent; box-shadow: none; outline: none;
}
popover.screepy-menu button.entry:hover { background-color: @hover; }
popover.screepy-menu button.entry:hover label.name { color: @bright; }
popover.screepy-menu button.entry.danger:hover label.name { color: @hot; }
popover.screepy-menu label.hint { color: @dim; font-size: 11px; }
popover.screepy-menu label.dim { color: @dim; }
popover.screepy-menu label.title { color: @bright; font-weight: 600; }
popover.screepy-menu .dot { background-color: @accent; border-radius: 3px; min-width: 6px; min-height: 6px; }
popover.screepy-menu .rule { background-color: @edge; min-height: 1px; margin: 4px 0; }
popover.screepy-menu button.chip {
  min-height: 26px; min-width: 36px; padding: 0 6px; border: none; border-radius: 6px;
  background: transparent; box-shadow: none; outline: none;
}
popover.screepy-menu button.chip.wide { min-height: 30px; padding: 0 12px; }
popover.screepy-menu button.chip label { color: @dim; font-weight: 500; }
popover.screepy-menu button.chip:hover { background-color: @hover; }
popover.screepy-menu button.chip.on { background-color: @sel; }
popover.screepy-menu button.chip.on label { color: @bright; font-weight: 600; }
popover.screepy-menu entry {
  min-height: 30px; border-radius: 6px; background-color: @ground; color: @text;
  border: 1px solid @rule; box-shadow: none; outline: none;
  font-family: "JetBrains Mono", monospace; font-size: 11px;
}
popover.screepy-menu entry:focus-within { border-color: @accent; }
popover.screepy-menu entry selection { background-color: alpha(@accent, 0.45); color: @bright; }
"#;

thread_local! {
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
}

pub fn install_css() {
    if INSTALLED.with(|i| i.replace(true)) {
        return;
    }
    let Some(display) = gdk::Display::default() else {
        return;
    };
    let provider = gtk4::CssProvider::new();
    provider.load_from_string(CSS);
    gtk4::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION + 2,
    );
}

// ---- layer surfaces

pub fn layer_window(
    app: &gtk4::Application,
    monitor: &gdk::Monitor,
    namespace: &str,
) -> gtk4::Window {
    install_css();
    let window = gtk4::Window::new();
    window.set_application(Some(app));
    window.add_css_class("screepy");
    window.set_decorated(false);
    window.init_layer_shell();
    window.set_layer(Layer::Overlay);
    window.set_namespace(Some(namespace));
    for e in [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom] {
        window.set_anchor(e, true);
    }
    window.set_exclusive_zone(-1);
    window.set_keyboard_mode(KeyboardMode::None);
    window.set_monitor(Some(monitor));
    let g = monitor.geometry();
    window.set_default_size(g.width(), g.height());
    window
}

pub fn input_region(rects: &[Rect]) -> cairo::Region {
    let region = cairo::Region::create();
    for r in rects {
        let x = r.x.floor();
        let y = r.y.floor();
        let w = (r.x + r.w).ceil() - x;
        let h = (r.y + r.h).ceil() - y;
        if w >= 1.0 && h >= 1.0 {
            let _ = region.union_rectangle(&cairo::RectangleInt::new(
                x as i32, y as i32, w as i32, h as i32,
            ));
        }
    }
    region
}

pub fn set_input(window: &gtk4::Window, rects: &[Rect]) {
    if let Some(surface) = window.surface() {
        surface.set_input_region(Some(&input_region(rects)));
    }
}

// ---- textures

pub fn texture(img: &RgbaImage) -> gdk::Texture {
    let bytes = glib::Bytes::from(img.as_raw().as_slice());
    gdk::MemoryTexture::new(
        img.width() as i32,
        img.height() as i32,
        gdk::MemoryFormat::R8g8b8a8,
        &bytes,
        img.width() as usize * 4,
    )
    .upcast()
}
