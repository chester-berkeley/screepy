use gtk4::{gdk, graphene, gsk, pango, prelude::*};

use crate::geom::{Handle, Rect};
use crate::theme::{Color, Theme};

pub fn rect(x: f64, y: f64, w: f64, h: f64) -> graphene::Rect {
    graphene::Rect::new(x as f32, y as f32, w.max(0.0) as f32, h.max(0.0) as f32)
}

pub fn rounded(x: f64, y: f64, w: f64, h: f64, r: f64) -> gsk::RoundedRect {
    gsk::RoundedRect::from_rect(rect(x, y, w, h), r as f32)
}

pub fn fill(s: &gtk4::Snapshot, r: &Rect, c: Color) {
    s.append_color(&c.rgba(), &rect(r.x, r.y, r.w, r.h));
}

pub fn fill_rounded(s: &gtk4::Snapshot, r: &Rect, radius: f64, c: Color) {
    s.push_rounded_clip(&rounded(r.x, r.y, r.w, r.h, radius));
    s.append_color(&c.rgba(), &rect(r.x, r.y, r.w, r.h));
    s.pop();
}

pub fn border(s: &gtk4::Snapshot, r: &Rect, radius: f64, width: f64, c: Color) {
    let w = width as f32;
    let col = c.rgba();
    s.append_border(
        &rounded(r.x, r.y, r.w, r.h, radius),
        &[w, w, w, w],
        &[col, col, col, col],
    );
}

pub fn shadow(s: &gtk4::Snapshot, r: &Rect, radius: f64, t: &Theme, depth: f64) {
    s.append_outset_shadow(
        &rounded(r.x, r.y, r.w, r.h, radius),
        &t.rgba("shadow"),
        0.0,
        (t.m.shadow_y * depth) as f32,
        -2.0,
        (t.m.shadow_blur * depth) as f32,
    );
}

pub fn panel(
    s: &gtk4::Snapshot,
    r: &Rect,
    radius: f64,
    fill_c: Color,
    edge: Color,
    t: &Theme,
    depth: f64,
) {
    if depth > 0.0 {
        shadow(s, r, radius, t, depth);
    }
    fill_rounded(s, r, radius, fill_c);
    border(s, r, radius, 1.0, edge);
}

pub fn scrim(s: &gtk4::Snapshot, w: f64, h: f64, hole: &Rect, c: Color) {
    let l = hole.x.clamp(0.0, w);
    let t = hole.y.clamp(0.0, h);
    let r = hole.right().clamp(l, w);
    let b = hole.bottom().clamp(t, h);
    fill(s, &Rect::new(0.0, 0.0, w, t), c);
    fill(s, &Rect::new(0.0, b, w, h - b), c);
    fill(s, &Rect::new(0.0, t, l, b - t), c);
    fill(s, &Rect::new(r, t, w - r, b - t), c);
}

pub fn selection_frame(s: &gtk4::Snapshot, r: &Rect, handles: bool, t: &Theme) {
    border(
        s,
        &Rect::new(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 2.0),
        0.0,
        1.0,
        t.c("frame"),
    );
    if !handles {
        return;
    }
    let k = t.m.handle_size;
    for h in Handle::KNOBS {
        let p = h.spot(r);
        let knob = Rect::new((p.x - k / 2.0).round(), (p.y - k / 2.0).round(), k, k);
        fill_rounded(s, &knob, 2.0, t.c("handle"));
        border(s, &knob, 2.0, 1.0, t.c("handleEdge"));
    }
}

pub fn layout(
    widget: &impl IsA<gtk4::Widget>,
    text: &str,
    family: &str,
    px: f64,
    weight: pango::Weight,
) -> pango::Layout {
    let l = widget.as_ref().create_pango_layout(Some(text));
    let mut fd = pango::FontDescription::new();
    fd.set_family(family);
    fd.set_absolute_size(px * f64::from(pango::SCALE));
    fd.set_weight(weight);
    l.set_font_description(Some(&fd));
    l
}

pub fn text(s: &gtk4::Snapshot, l: &pango::Layout, x: f64, y: f64, c: Color) {
    s.save();
    s.translate(&graphene::Point::new(x as f32, y as f32));
    s.append_layout(l, &c.rgba());
    s.restore();
}

pub fn pixel_size(l: &pango::Layout) -> (f64, f64) {
    let (w, h) = l.pixel_size();
    (f64::from(w), f64::from(h))
}

pub fn pill_size(widget: &impl IsA<gtk4::Widget>, label: &str, t: &Theme) -> (f64, f64) {
    let l = layout(
        widget,
        label,
        &t.family,
        t.m.size_sm,
        pango::Weight::Semibold,
    );
    let (w, _) = pixel_size(&l);
    (w + 16.0, 22.0)
}

pub fn pill(
    s: &gtk4::Snapshot,
    widget: &impl IsA<gtk4::Widget>,
    label: &str,
    x: f64,
    y: f64,
    t: &Theme,
    opacity: f64,
) {
    let l = layout(
        widget,
        label,
        &t.family,
        t.m.size_sm,
        pango::Weight::Semibold,
    );
    let (tw, th) = pixel_size(&l);
    let r = Rect::new(x, y, tw + 16.0, 22.0);
    s.push_opacity(opacity);
    fill_rounded(s, &r, 11.0, t.c("pill"));
    text(s, &l, x + 8.0, y + (22.0 - th) / 2.0, t.c("pillText"));
    s.pop();
}

pub fn texture_nearest(s: &gtk4::Snapshot, tex: &gdk::Texture, r: &Rect) {
    s.append_scaled_texture(tex, gsk::ScalingFilter::Nearest, &rect(r.x, r.y, r.w, r.h));
}
