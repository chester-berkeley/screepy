mod bar;
mod layer;
mod view;

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use gtk4::{gdk, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::app::App;
use crate::capture::Frame;
use crate::compositor::OutputInfo;
use crate::geom::{self, Handle, PixelRect, Point, Rect};
use crate::shot::{Area, DELAYS, Kind, Mode};
use crate::ui::paint::PaintArea;
use crate::{deliver, editor, ocr, qr, record, scroll};

pub use bar::{BarAction, BarState, CaptureBar};
pub use layer::{Chrome, OverlayLayer, PointerEvent};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Aim,
    Adjust,
}

enum Op {
    New(Point),
    Resize(Handle, Rect, Point),
    Layer,
}

struct State {
    kind: Kind,
    mode: Mode,
    delay: usize,
    audio: bool,
    drag: Rect,
    mouse: Point,
    phase: Phase,
    op: Option<Op>,
    last_press: Option<(Instant, Point, i32)>,
    what: Option<String>,
}

pub struct Inner {
    app: Rc<App>,
    window: gtk4::Window,
    stage: gtk4::Overlay,
    canvas: PaintArea,
    bar: CaptureBar,
    frame: Frame,
    texture: gdk::Texture,
    output: OutputInfo,
    windows: Vec<Rect>,
    kinds: Vec<Kind>,
    st: RefCell<State>,
    layer: RefCell<Option<Rc<dyn OverlayLayer>>>,
    closed: Cell<bool>,
    hovering: Cell<bool>,
}

#[derive(Clone)]
pub struct Overlay(Rc<Inner>);

#[derive(Clone)]
pub struct WeakOverlay(Weak<Inner>);

impl WeakOverlay {
    pub fn upgrade(&self) -> Option<Overlay> {
        self.0.upgrade().map(Overlay)
    }
}

fn frame_texture(frame: &Frame) -> gdk::Texture {
    let img = frame.image.as_ref();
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

impl Overlay {
    pub fn open(
        app: &Rc<App>,
        kind: Kind,
        frame: Frame,
        output: OutputInfo,
        monitor: &gdk::Monitor,
        windows: Vec<Rect>,
    ) -> Overlay {
        let window = gtk4::Window::new();
        window.set_application(Some(&app.gtk));
        window.add_css_class("screepy");
        window.set_decorated(false);
        window.init_layer_shell();
        window.set_layer(Layer::Overlay);
        window.set_namespace(Some("screepy"));
        for e in [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom] {
            window.set_anchor(e, true);
        }
        window.set_exclusive_zone(-1);
        window.set_keyboard_mode(KeyboardMode::Exclusive);
        window.set_monitor(Some(monitor));

        let stage = gtk4::Overlay::new();
        let canvas = PaintArea::new();
        canvas.set_hexpand(true);
        canvas.set_vexpand(true);
        canvas.set_cursor_from_name(Some("crosshair"));
        stage.set_child(Some(&canvas));
        window.set_child(Some(&stage));

        let config = app.config.borrow();
        let kinds: Vec<Kind> = Kind::ALL
            .into_iter()
            .filter(|k| match k {
                Kind::Text => config.ocr.enable,
                Kind::Qr => config.qr.enable,
                _ => true,
            })
            .collect();
        drop(config);
        let prefs = app.prefs.get();

        let slot: Rc<RefCell<Option<WeakOverlay>>> = Rc::new(RefCell::new(None));
        let s = slot.clone();
        let on_bar: Rc<dyn Fn(BarAction)> = Rc::new(move |a| {
            if let Some(o) = s.borrow().as_ref().and_then(WeakOverlay::upgrade) {
                o.bar_action(a);
            }
        });
        let bar = CaptureBar::new(app.t, &kinds, app.compositor.has_windows(), on_bar);
        stage.add_overlay(&bar.root);

        let inner = Rc::new(Inner {
            app: app.clone(),
            window,
            stage,
            canvas,
            bar,
            texture: frame_texture(&frame),
            frame,
            output,
            windows,
            kinds,
            st: RefCell::new(State {
                kind,
                mode: Mode::Region,
                delay: prefs.delay,
                audio: prefs.audio,
                drag: Rect::default(),
                mouse: Point::new(-1000.0, -1000.0),
                phase: Phase::Aim,
                op: None,
                last_press: None,
                what: None,
            }),
            layer: RefCell::new(None),
            closed: Cell::new(false),
            hovering: Cell::new(false),
        });
        let o = Overlay(inner);
        slot.replace(Some(o.downgrade()));
        o.wire();
        o.sync_bar();
        o.0.window.present();
        o
    }

    pub fn downgrade(&self) -> WeakOverlay {
        WeakOverlay(Rc::downgrade(&self.0))
    }

    fn wire(&self) {
        let weak = self.downgrade();
        self.0.canvas.set_draw(move |w, s, width, height| {
            if let Some(o) = weak.upgrade() {
                view::paint(&o, w, s, width, height);
            }
        });

        let legacy = gtk4::EventControllerLegacy::new();
        let weak = self.downgrade();
        legacy.connect_event(move |_, ev| {
            let Some(o) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            o.pointer_event(ev)
        });
        self.0.canvas.add_controller(legacy);

        let hover = gtk4::EventControllerMotion::new();
        let weak = self.downgrade();
        hover.connect_enter(move |_, x, y| {
            let Some(o) = weak.upgrade() else {
                return;
            };
            o.0.hovering.set(true);
            if o.0.st.borrow().op.is_none() {
                let p = o.clamp(x, y);
                o.motion(p);
            }
        });
        let weak = self.downgrade();
        hover.connect_leave(move |_| {
            if let Some(o) = weak.upgrade() {
                o.0.hovering.set(false);
                o.queue_draw();
            }
        });
        self.0.canvas.add_controller(hover);

        let keys = gtk4::EventControllerKey::new();
        let weak = self.downgrade();
        keys.connect_key_pressed(move |_, key, _, mods| match weak.upgrade() {
            Some(o) if o.key(key, mods) => glib::Propagation::Stop,
            _ => glib::Propagation::Proceed,
        });
        self.0.window.add_controller(keys);

        let weak = self.downgrade();
        self.0.window.connect_close_request(move |_| {
            if let Some(o) = weak.upgrade() {
                o.close();
            }
            glib::Propagation::Proceed
        });
    }

    // ---- accessors for feature layers

    pub fn app(&self) -> Rc<App> {
        self.0.app.clone()
    }

    pub fn frame(&self) -> &Frame {
        &self.0.frame
    }

    pub fn texture(&self) -> &gdk::Texture {
        &self.0.texture
    }

    pub fn output(&self) -> &OutputInfo {
        &self.0.output
    }

    pub fn window(&self) -> &gtk4::Window {
        &self.0.window
    }

    pub fn stage(&self) -> &gtk4::Overlay {
        &self.0.stage
    }

    pub fn canvas(&self) -> &PaintArea {
        &self.0.canvas
    }

    pub fn kind(&self) -> Kind {
        self.0.st.borrow().kind
    }

    pub fn mode(&self) -> Mode {
        self.0.st.borrow().mode
    }

    pub fn phase(&self) -> Phase {
        self.0.st.borrow().phase
    }

    pub fn mouse(&self) -> Point {
        self.0.st.borrow().mouse
    }

    pub fn pixel_hex(&self) -> String {
        view::loupe_hex(self)
    }

    pub fn is_closed(&self) -> bool {
        self.0.closed.get()
    }

    pub fn view_size(&self) -> (f64, f64) {
        let w = f64::from(self.0.canvas.width());
        let h = f64::from(self.0.canvas.height());
        if w > 0.0 && h > 0.0 {
            (w, h)
        } else {
            (self.0.output.width, self.0.output.height)
        }
    }

    pub fn view_rect(&self) -> Rect {
        let (w, h) = self.view_size();
        Rect::new(0.0, 0.0, w, h)
    }

    pub fn k(&self) -> f64 {
        f64::from(self.0.frame.width()) / self.view_size().0.max(1.0)
    }

    pub fn hover_window(&self) -> Option<Rect> {
        let m = self.mouse();
        self.0.windows.iter().find(|w| w.contains(m)).copied()
    }

    pub fn selection(&self) -> Rect {
        let (mode, drag, phase) = {
            let st = self.0.st.borrow();
            (st.mode, st.drag, st.phase)
        };
        if phase == Phase::Adjust {
            return drag;
        }
        match mode {
            Mode::Screen => self.view_rect(),
            Mode::Window => self.hover_window().unwrap_or_default(),
            Mode::Region => drag,
        }
    }

    pub fn set_selection(&self, r: Rect) {
        self.0.st.borrow_mut().drag = r.clamp_to(&self.view_rect());
        self.queue_draw();
    }

    pub fn crop_of(&self, r: &Rect) -> Option<PixelRect> {
        let (w, h) = self.view_size();
        geom::crop(r, w, h, self.0.frame.width(), self.0.frame.height())
    }

    pub fn crop(&self) -> Option<PixelRect> {
        self.crop_of(&self.selection())
    }

    pub fn area(&self) -> Area {
        Area {
            output: self.0.output.name.clone(),
            rect: self.selection(),
        }
    }

    pub fn what(&self) -> String {
        {
            let st = self.0.st.borrow();
            if st.phase == Phase::Adjust
                && let Some(w) = &st.what
            {
                return w.clone();
            }
        }
        let mode = self.mode();
        format!(
            "{} · {}",
            self.0.app.t.modes[mode.index()],
            crate::files::clock()
        )
    }

    pub fn hovering(&self) -> bool {
        self.0.hovering.get()
    }

    pub fn queue_draw(&self) {
        self.0.canvas.queue_draw();
    }

    pub fn layer(&self) -> Option<Rc<dyn OverlayLayer>> {
        self.0.layer.borrow().clone()
    }

    pub fn set_layer(&self, layer: Option<Rc<dyn OverlayLayer>>) {
        let old = self.0.layer.replace(layer);
        if let Some(old) = old {
            old.detach(self);
        }
        self.sync_bar();
        self.queue_draw();
    }

    pub fn replace_layer(
        &self,
        layer: Option<Rc<dyn OverlayLayer>>,
    ) -> Option<Rc<dyn OverlayLayer>> {
        let old = self.0.layer.replace(layer);
        self.sync_bar();
        self.queue_draw();
        old
    }

    pub fn set_chrome_visible(&self, on: bool) {
        self.0.bar.root.set_visible(on);
    }

    // ---- closing and delivery

    pub fn close(&self) {
        if self.0.closed.replace(true) {
            return;
        }
        if let Some(layer) = self.0.layer.take() {
            layer.detach(self);
        }
        let mut prefs = self.0.app.prefs.get();
        {
            let st = self.0.st.borrow();
            prefs.delay = st.delay;
            prefs.audio = st.audio;
        }
        self.0.app.prefs.set(prefs);
        self.0.window.set_visible(false);
        self.0.window.destroy();
        self.0.app.overlay_closed(self);
    }

    pub fn cancel(&self) {
        self.close();
    }

    pub fn deliver_photo(&self, img: image::RgbaImage, copy_only: bool) {
        let app = self.app();
        let what = self.what();
        let area = Some(self.area());
        self.close();
        deliver::photo(&app, img, copy_only, what, area);
    }

    // ---- actions

    fn sync_bar(&self) {
        let (kind, mode, delay, audio, phase) = {
            let st = self.0.st.borrow();
            (st.kind, st.mode, st.delay, st.audio, st.phase)
        };
        self.0.bar.sync(BarState {
            kind,
            mode,
            delay,
            audio,
        });
        let layered = self.0.layer.borrow().is_some();
        self.0.bar.root.set_visible(phase == Phase::Aim && !layered);
    }

    fn bar_action(&self, a: BarAction) {
        {
            let mut st = self.0.st.borrow_mut();
            match a {
                BarAction::Kind(k) => st.kind = k,
                BarAction::Mode(m) => st.mode = m,
                BarAction::Delay => st.delay = (st.delay + 1) % DELAYS.len(),
                BarAction::Audio => st.audio = !st.audio,
            }
        }
        self.sync_bar();
        self.queue_draw();
    }

    pub fn set_mode(&self, m: Mode) {
        let m = if m == Mode::Window && !self.0.app.compositor.has_windows() {
            Mode::Region
        } else {
            m
        };
        self.0.st.borrow_mut().mode = m;
        self.sync_bar();
        self.queue_draw();
    }

    pub fn capture_now(&self) {
        if let Some(layer) = self.layer() {
            layer.confirm(self);
            return;
        }
        if self.phase() == Phase::Adjust {
            self.confirm();
        } else {
            self.fire(true);
        }
    }

    pub fn confirm(&self) {
        let Some(c) = self.crop() else {
            return;
        };
        let img = self.0.frame.crop(c);
        self.deliver_photo(img, false);
    }

    fn fire(&self, quick: bool) {
        if self.0.layer.borrow().is_some() {
            return;
        }
        let (kind, mode, delay) = {
            let st = self.0.st.borrow();
            (st.kind, st.mode, DELAYS[st.delay % DELAYS.len()])
        };
        if mode == Mode::Window && self.hover_window().is_none() {
            return;
        }
        let sel = self.selection();
        let r = if sel.usable() { sel } else { self.view_rect() };
        let Some(c) = self.crop_of(&r) else {
            return;
        };
        let app = self.app();
        match kind {
            Kind::Video | Kind::Gif => {
                let req = record::RecordRequest {
                    kind,
                    output: self.0.output.clone(),
                    area: r,
                    crop: c,
                    k: self.k(),
                    full: mode == Mode::Screen,
                    delay,
                    audio: self.0.st.borrow().audio,
                };
                self.close();
                app.recorder.start(&app, req);
            }
            Kind::Scroll => {
                let req = scroll::ScrollRequest {
                    output: self.0.output.clone(),
                    area: r,
                    crop: c,
                    k: self.k(),
                };
                self.close();
                app.scroller.start(&app, req);
            }
            Kind::Photo if !quick && delay == 0 => {
                let what = self.what();
                {
                    let mut st = self.0.st.borrow_mut();
                    st.what = Some(what);
                    st.drag = r;
                    st.mode = Mode::Region;
                    st.phase = Phase::Adjust;
                }
                self.sync_bar();
                self.queue_draw();
                editor::begin(self);
            }
            Kind::Text => ocr::open(self, r),
            Kind::Qr => {
                let img = self.0.frame.crop(c);
                let area = Area {
                    output: self.0.output.name.clone(),
                    rect: r,
                };
                self.close();
                qr::scan(&app, img, area);
            }
            Kind::Photo if delay == 0 => {
                {
                    let mut st = self.0.st.borrow_mut();
                    st.drag = r;
                }
                self.confirm();
            }
            Kind::Photo => {
                let what = self.what();
                let area = Area {
                    output: self.0.output.name.clone(),
                    rect: r,
                };
                let output = self.0.output.name.clone();
                self.close();
                deliver::delayed_photo(&app, output, c, delay, what, area);
            }
        }
    }

    // ---- input

    fn key(&self, key: gdk::Key, mods: gdk::ModifierType) -> bool {
        if let Some(layer) = self.layer()
            && layer.key(self, key, mods)
        {
            return true;
        }
        let phase = self.phase();
        let has_windows = self.0.app.compositor.has_windows();
        match key {
            gdk::Key::Escape => self.cancel(),
            gdk::Key::Return | gdk::Key::KP_Enter => {
                if self.0.layer.borrow().is_some() {
                    return false;
                }
                if phase == Phase::Adjust {
                    self.confirm()
                } else {
                    self.fire(false)
                }
            }
            _ if phase != Phase::Aim || self.0.layer.borrow().is_some() => return false,
            gdk::Key::space if has_windows => self.set_mode(Mode::Window),
            gdk::Key::Tab => {
                let m = self.mode().cycle(1, has_windows);
                self.set_mode(m);
            }
            gdk::Key::ISO_Left_Tab => {
                let m = self.mode().cycle(-1, has_windows);
                self.set_mode(m);
            }
            gdk::Key::t | gdk::Key::T if self.kind().takes_delay() => {
                self.bar_action(BarAction::Delay)
            }
            gdk::Key::r | gdk::Key::R => {
                let k = self.kind();
                let i = self.0.kinds.iter().position(|x| *x == k).unwrap_or(0);
                let next = self.0.kinds[(i + 1) % self.0.kinds.len()];
                self.bar_action(BarAction::Kind(next));
            }
            gdk::Key::a | gdk::Key::A if self.kind() == Kind::Video => {
                self.bar_action(BarAction::Audio)
            }
            _ => return false,
        }
        true
    }

    fn clamp(&self, x: f64, y: f64) -> Point {
        let (w, h) = self.view_size();
        Point::new(x.clamp(0.0, w), y.clamp(0.0, h))
    }

    fn pointer_event(&self, ev: &gdk::Event) -> glib::Propagation {
        let Some((x, y)) = ev.position() else {
            return glib::Propagation::Proceed;
        };
        let p = self.clamp(x, y);
        match ev.event_type() {
            gdk::EventType::MotionNotify => {
                self.0.hovering.set(true);
                self.motion(p);
            }
            gdk::EventType::ButtonPress => {
                let button = ev
                    .downcast_ref::<gdk::ButtonEvent>()
                    .map_or(1, |b| b.button());
                self.press(p, button);
            }
            gdk::EventType::ButtonRelease => {
                let button = ev
                    .downcast_ref::<gdk::ButtonEvent>()
                    .map_or(1, |b| b.button());
                self.release(p, button);
            }
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    }

    fn clicks(&self, p: Point) -> i32 {
        let now = Instant::now();
        let mut st = self.0.st.borrow_mut();
        let n = match st.last_press {
            Some((t, q, n))
                if now.duration_since(t) < Duration::from_millis(400)
                    && (q.x - p.x).abs() < 5.0
                    && (q.y - p.y).abs() < 5.0 =>
            {
                n + 1
            }
            _ => 1,
        };
        st.last_press = Some((now, p, n));
        n
    }

    fn press(&self, p: Point, button: u32) {
        let clicks = self.clicks(p);
        self.0.st.borrow_mut().mouse = p;
        if let Some(layer) = self.layer()
            && layer.wants_pointer(self, p)
        {
            self.0.st.borrow_mut().op = Some(Op::Layer);
            layer.pointer(
                self,
                PointerEvent::Press {
                    at: p,
                    button,
                    clicks,
                },
            );
            return;
        }
        if button != 1 {
            return;
        }
        let (phase, mode) = {
            let st = self.0.st.borrow();
            (st.phase, st.mode)
        };
        if phase == Phase::Adjust {
            if let Some(h) = geom::hit_handle(
                &self.selection(),
                p,
                self.0.app.theme.borrow().m.handle_size,
            ) {
                let sel = self.selection();
                self.0.st.borrow_mut().op = Some(Op::Resize(h, sel, p));
                return;
            }
            if self.0.layer.borrow().is_some() {
                return;
            }
            let mut st = self.0.st.borrow_mut();
            st.phase = Phase::Aim;
            st.mode = Mode::Region;
            st.what = None;
            drop(st);
            self.sync_bar();
        } else if mode != Mode::Region {
            self.fire(false);
            return;
        }
        let mut st = self.0.st.borrow_mut();
        st.op = Some(Op::New(p));
        st.drag = Rect::new(p.x, p.y, 0.0, 0.0);
        drop(st);
        self.queue_draw();
    }

    fn motion(&self, p: Point) {
        let layer = self.layer();
        let bounds = self.view_rect();
        let mut forward = false;
        {
            let mut st = self.0.st.borrow_mut();
            st.mouse = p;
            match st.op {
                Some(Op::New(from)) => st.drag = Rect::from_points(from, p),
                Some(Op::Resize(h, start, origin)) => {
                    st.drag = geom::drag_handle(h, &start, p.x - origin.x, p.y - origin.y, &bounds);
                }
                Some(Op::Layer) => forward = true,
                None => {}
            }
        }
        let pressed = self.0.st.borrow().op.is_some();
        if let Some(layer) = &layer
            && (forward || (!pressed && layer.wants_pointer(self, p)))
        {
            layer.pointer(self, PointerEvent::Motion { at: p, pressed });
        }
        self.update_cursor(p, layer.as_ref());
        self.queue_draw();
    }

    fn update_cursor(&self, p: Point, layer: Option<&Rc<dyn OverlayLayer>>) {
        if layer.is_some_and(|l| l.wants_pointer(self, p)) {
            return;
        }
        let name = if self.phase() == Phase::Adjust {
            geom::hit_handle(
                &self.selection(),
                p,
                self.0.app.theme.borrow().m.handle_size,
            )
            .map_or("crosshair", Handle::cursor)
        } else {
            "crosshair"
        };
        self.0.canvas.set_cursor_from_name(Some(name));
    }

    fn release(&self, p: Point, button: u32) {
        let op = self.0.st.borrow_mut().op.take();
        match op {
            Some(Op::Layer) => {
                if let Some(layer) = self.layer() {
                    layer.pointer(self, PointerEvent::Release { at: p, button });
                }
            }
            Some(Op::New(_)) => {
                let (phase, mode, drag) = {
                    let st = self.0.st.borrow();
                    (st.phase, st.mode, st.drag)
                };
                if phase == Phase::Aim && mode == Mode::Region && drag.usable() {
                    self.fire(false);
                } else if !drag.usable() {
                    self.0.st.borrow_mut().drag = Rect::default();
                }
            }
            Some(Op::Resize(..)) => {
                if let Some(layer) = self.layer() {
                    layer.selection_changed(self);
                }
            }
            None => {}
        }
        self.queue_draw();
    }
}
