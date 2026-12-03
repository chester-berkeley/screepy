use std::cell::RefCell;

use gtk4::{gdk, glib, graphene, gsk, pango, prelude::*};
use image::RgbaImage;

use super::mark::{Mark, Shape, Tool, pale};
use crate::capture::Frame;
use crate::geom::{PixelRect, Point, Rect};
use crate::theme::{Color, Theme};
use crate::ui::draw;

// ---- pixelate

pub fn blocks(w: f64, h: f64, px: f64) -> (u32, u32) {
    let px = px.max(1.0);
    (
        ((w / px).ceil() as u32).max(1),
        ((h / px).ceil() as u32).max(1),
    )
}

pub fn pixelate(img: &RgbaImage, x: f64, y: f64, w: f64, h: f64, nx: u32, ny: u32) -> RgbaImage {
    let (iw, ih) = (img.width(), img.height());
    let mut out = RgbaImage::new(nx.max(1), ny.max(1));
    if iw == 0 || ih == 0 {
        return out;
    }
    let span = |start: f64, len: f64, n: u32, i: u32, max: u32| {
        let a = start + len * f64::from(i) / f64::from(n);
        let b = start + len * f64::from(i + 1) / f64::from(n);
        let lo = (a.floor().max(0.0) as u32).min(max - 1);
        let hi = (b.ceil().max(0.0) as u32).clamp(lo + 1, max);
        (lo, hi)
    };
    for j in 0..out.height() {
        let (y0, y1) = span(y, h, ny, j, ih);
        for i in 0..out.width() {
            let (x0, x1) = span(x, w, nx, i, iw);
            let mut sum = [0u64; 3];
            let mut n = 0u64;
            for yy in y0..y1 {
                for xx in x0..x1 {
                    let p = img.get_pixel(xx, yy).0;
                    sum[0] += u64::from(p[0]);
                    sum[1] += u64::from(p[1]);
                    sum[2] += u64::from(p[2]);
                    n += 1;
                }
            }
            let n = n.max(1);
            out.put_pixel(
                i,
                j,
                image::Rgba([
                    (sum[0] / n) as u8,
                    (sum[1] / n) as u8,
                    (sum[2] / n) as u8,
                    255,
                ]),
            );
        }
    }
    out
}

fn texture_of(img: &RgbaImage) -> gdk::Texture {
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

#[derive(Default)]
pub struct BlurCache {
    items: RefCell<Vec<([u64; 5], gdk::Texture)>>,
}

impl BlurCache {
    fn get(&self, frame: &Frame, k: f64, r: &Rect, px: f64) -> gdk::Texture {
        let key = [
            r.x.to_bits(),
            r.y.to_bits(),
            r.w.to_bits(),
            r.h.to_bits(),
            (px * k).to_bits(),
        ];
        if let Some((_, t)) = self.items.borrow().iter().find(|(kk, _)| *kk == key) {
            return t.clone();
        }
        let (nx, ny) = blocks(r.w, r.h, px);
        let img = pixelate(&frame.image, r.x * k, r.y * k, r.w * k, r.h * k, nx, ny);
        let tex = texture_of(&img);
        let mut items = self.items.borrow_mut();
        if items.len() > 64 {
            items.remove(0);
        }
        items.push((key, tex.clone()));
        tex
    }
}

// ---- marks

pub struct Painter<'a> {
    pub widget: &'a gtk4::Widget,
    pub theme: &'a Theme,
    pub frame: &'a Frame,
    pub k: f64,
    pub blur: &'a BlurCache,
}

fn pt(p: Point) -> graphene::Point {
    graphene::Point::new(p.x as f32, p.y as f32)
}

fn polyline(pts: &[Point]) -> gsk::Path {
    let b = gsk::PathBuilder::new();
    if let Some(first) = pts.first() {
        b.move_to(first.x as f32, first.y as f32);
        if pts.len() == 1 {
            b.line_to(first.x as f32, first.y as f32);
        }
        for p in &pts[1..] {
            b.line_to(p.x as f32, p.y as f32);
        }
    }
    b.to_path()
}

fn stroke(width: f64, cap: gsk::LineCap, join: gsk::LineJoin) -> gsk::Stroke {
    let s = gsk::Stroke::new(width as f32);
    s.set_line_cap(cap);
    s.set_line_join(join);
    s
}

pub fn text_layout(widget: &gtk4::Widget, theme: &Theme, text: &str, size: f64) -> pango::Layout {
    draw::layout(widget, text, &theme.family, size, pango::Weight::Semibold)
}

impl Painter<'_> {
    pub fn mark(&self, s: &gtk4::Snapshot, m: &Mark) {
        let c = m.color.rgba();
        let ink = |i: usize| self.theme.inks.get(i).copied().unwrap_or(m.color);
        match (&m.shape, m.tool) {
            (Shape::Path(pts), Tool::Highlighter) => {
                s.push_opacity(0.42);
                let st = stroke(m.width, gsk::LineCap::Square, gsk::LineJoin::Round);
                s.append_stroke(&polyline(pts), &st, &c);
                s.pop();
            }
            (Shape::Path(pts), _) => {
                let st = stroke(m.width, gsk::LineCap::Round, gsk::LineJoin::Round);
                s.append_stroke(&polyline(pts), &st, &c);
            }
            (Shape::Span(a, b), Tool::Arrow) => self.arrow(s, *a, *b, m.width, &c),
            (Shape::Span(a, b), Tool::Rect) => {
                let r = Rect::from_points(*a, *b);
                let w = m.width;
                let outer = Rect::new(r.x - w / 2.0, r.y - w / 2.0, r.w + w, r.h + w);
                draw::border(s, &outer, w.min(4.0), w, m.color);
            }
            (Shape::Span(a, b), Tool::Ellipse) => {
                let r = Rect::from_points(*a, *b);
                let rr = gsk::RoundedRect::new(
                    draw::rect(r.x, r.y, r.w, r.h),
                    graphene::Size::new((r.w / 2.0) as f32, (r.h / 2.0) as f32),
                    graphene::Size::new((r.w / 2.0) as f32, (r.h / 2.0) as f32),
                    graphene::Size::new((r.w / 2.0) as f32, (r.h / 2.0) as f32),
                    graphene::Size::new((r.w / 2.0) as f32, (r.h / 2.0) as f32),
                );
                let b = gsk::PathBuilder::new();
                b.add_rounded_rect(&rr);
                let st = stroke(m.width, gsk::LineCap::Butt, gsk::LineJoin::Miter);
                s.append_stroke(&b.to_path(), &st, &c);
            }
            (Shape::Span(a, b), Tool::Blur) => {
                let r = Rect::from_points(*a, *b);
                if r.w >= 1.0 && r.h >= 1.0 {
                    let tex = self.blur.get(self.frame, self.k, &r, m.width);
                    draw::texture_nearest(s, &tex, &r);
                }
            }
            (Shape::Span(a, b), _) => {
                let st = stroke(m.width, gsk::LineCap::Round, gsk::LineJoin::Round);
                s.append_stroke(&polyline(&[*a, *b]), &st, &c);
            }
            (Shape::Step { at, r, n }, _) => {
                let disc = Rect::new(at.x - r, at.y - r, r * 2.0, r * 2.0);
                draw::fill_rounded(s, &disc, *r, m.color);
                let light = pale(m.color);
                let edge = if light {
                    ink(6).with_alpha(0.2)
                } else {
                    ink(5).with_alpha(0.9)
                };
                draw::border(s, &disc, *r, (r / 8.0).max(1.5), edge);
                let l = draw::layout(
                    self.widget,
                    &n.to_string(),
                    &self.theme.family,
                    r * 1.15,
                    pango::Weight::Bold,
                );
                let attrs = pango::AttrList::new();
                attrs.insert(pango::AttrFontFeatures::new("tnum 1"));
                l.set_attributes(Some(&attrs));
                let (tw, th) = draw::pixel_size(&l);
                draw::text(
                    s,
                    &l,
                    at.x - tw / 2.0,
                    at.y - th / 2.0,
                    if light { ink(6) } else { ink(5) },
                );
            }
            (Shape::Text { at, text, size, .. }, _) => {
                let l = text_layout(self.widget, self.theme, text, *size);
                let outline = if pale(m.color) {
                    ink(6).with_alpha(0.6)
                } else {
                    ink(5).with_alpha(0.8)
                };
                s.save();
                s.translate(&pt(*at));
                let b = gsk::PathBuilder::new();
                b.add_layout(&l);
                let st = stroke(2.0, gsk::LineCap::Round, gsk::LineJoin::Round);
                s.append_stroke(&b.to_path(), &st, &outline.rgba());
                s.append_layout(&l, &c);
                s.restore();
            }
        }
    }

    fn arrow(&self, s: &gtk4::Snapshot, a: Point, b: Point, w: f64, c: &gdk::RGBA) {
        let ang = (b.y - a.y).atan2(b.x - a.x);
        let hl = w * 3.2 + 7.0;
        let back = (hl * 0.8).min((b.x - a.x).hypot(b.y - a.y));
        let base = Point::new(b.x - ang.cos() * back, b.y - ang.sin() * back);
        let st = stroke(w, gsk::LineCap::Round, gsk::LineJoin::Round);
        s.append_stroke(&polyline(&[a, base]), &st, c);
        let l = Point::new(b.x - (ang - 0.42).cos() * hl, b.y - (ang - 0.42).sin() * hl);
        let r = Point::new(b.x - (ang + 0.42).cos() * hl, b.y - (ang + 0.42).sin() * hl);
        let head = gsk::PathBuilder::new();
        head.move_to(b.x as f32, b.y as f32);
        head.line_to(l.x as f32, l.y as f32);
        head.line_to(r.x as f32, r.y as f32);
        head.close();
        let head = head.to_path();
        s.append_fill(&head, gsk::FillRule::Winding, c);
        let edge = stroke(1.0, gsk::LineCap::Round, gsk::LineJoin::Round);
        s.append_stroke(&head, &edge, c);
    }

    pub fn marks<'m>(
        &self,
        s: &gtk4::Snapshot,
        page: &Rect,
        marks: impl Iterator<Item = &'m Mark>,
    ) {
        s.push_clip(&draw::rect(page.x, page.y, page.w, page.h));
        for m in marks {
            self.mark(s, m);
        }
        s.pop();
    }
}

// ---- flatten at device resolution

pub fn flatten(
    painter: &Painter,
    renderer: &gsk::Renderer,
    texture: &gdk::Texture,
    view: (f64, f64),
    crop: PixelRect,
    marks: &[Mark],
) -> Option<RgbaImage> {
    let (fw, fh) = (painter.frame.width(), painter.frame.height());
    let s = gtk4::Snapshot::new();
    s.append_texture(texture, &draw::rect(0.0, 0.0, f64::from(fw), f64::from(fh)));
    s.save();
    s.scale(
        (f64::from(fw) / view.0.max(1.0)) as f32,
        (f64::from(fh) / view.1.max(1.0)) as f32,
    );
    let page = Rect::new(
        f64::from(crop.x) / painter.k,
        f64::from(crop.y) / painter.k,
        f64::from(crop.w) / painter.k,
        f64::from(crop.h) / painter.k,
    );
    painter.marks(&s, &page, marks.iter());
    s.restore();
    let node = s.to_node()?;
    let viewport = draw::rect(
        f64::from(crop.x),
        f64::from(crop.y),
        f64::from(crop.w),
        f64::from(crop.h),
    );
    let tex = renderer.render_texture(&node, Some(&viewport));
    let mut dl = gdk::TextureDownloader::new(&tex);
    dl.set_format(gdk::MemoryFormat::R8g8b8a8);
    let (bytes, stride) = dl.download_bytes();
    let (w, h) = (tex.width() as u32, tex.height() as u32);
    let row = w as usize * 4;
    let mut raw = Vec::with_capacity(row * h as usize);
    for y in 0..h as usize {
        raw.extend_from_slice(bytes.get(y * stride..y * stride + row)?);
    }
    let mut img = RgbaImage::from_raw(w, h, raw)?;
    for p in img.pixels_mut() {
        p.0[3] = 255;
    }
    Some(img)
}

pub fn outline(s: &gtk4::Snapshot, b: &Rect, c: Color) {
    draw::border(
        s,
        &Rect::new(b.x - 4.0, b.y - 4.0, b.w + 8.0, b.h + 8.0),
        3.0,
        1.0,
        c,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_counts_round_up() {
        assert_eq!(blocks(100.0, 30.0, 10.0), (10, 3));
        assert_eq!(blocks(101.0, 1.0, 10.0), (11, 1));
        assert_eq!(blocks(0.0, 0.0, 6.0), (1, 1));
    }

    #[test]
    fn pixelate_averages_each_block() {
        let mut img = RgbaImage::new(4, 2);
        for (x, _, p) in img.enumerate_pixels_mut() {
            let v = if x < 2 { 0 } else { 200 };
            *p = image::Rgba([v, v, v, 255]);
        }
        let out = pixelate(&img, 0.0, 0.0, 4.0, 2.0, 2, 1);
        assert_eq!(out.dimensions(), (2, 1));
        assert_eq!(out.get_pixel(0, 0).0, [0, 0, 0, 255]);
        assert_eq!(out.get_pixel(1, 0).0, [200, 200, 200, 255]);
        let one = pixelate(&img, 0.0, 0.0, 4.0, 2.0, 1, 1);
        assert_eq!(one.get_pixel(0, 0).0, [100, 100, 100, 255]);
    }

    #[test]
    fn pixelate_clamps_outside_rects() {
        let img = RgbaImage::from_pixel(3, 3, image::Rgba([9, 8, 7, 255]));
        let out = pixelate(&img, -5.0, 2.5, 20.0, 9.0, 3, 2);
        assert!(out.pixels().all(|p| p.0 == [9, 8, 7, 255]));
    }
}
