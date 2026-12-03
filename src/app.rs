use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use gtk4::{gdk, gio, glib, prelude::*};

use crate::compositor::{self, Compositor};
use crate::config::{self, Config};
use crate::i18n::{self, Strings};
use crate::ipc::{self, Command, Reply};
use crate::pins::Pins;
use crate::record::Recorder;
use crate::result_card::ResultCard;
use crate::scroll::Scroller;
use crate::shot::Kind;
use crate::theme::{self, Theme};
use crate::ui::overlay::Overlay;
use crate::{capture, clipboard, deliver, notify, ui};

pub const APP_ID: &str = "dev.screepy.Screepy";

#[derive(Clone, Copy, Debug, Default)]
pub struct Prefs {
    pub delay: usize,
    pub audio: bool,
}

pub struct App {
    pub gtk: gtk4::Application,
    pub config: RefCell<Config>,
    pub theme: RefCell<Theme>,
    pub t: &'static Strings,
    pub compositor: Arc<dyn Compositor>,
    pub prefs: Cell<Prefs>,
    pub card: ResultCard,
    pub pins: Pins,
    pub recorder: Recorder,
    pub scroller: Scroller,
    overlay: RefCell<Option<Overlay>>,
    freezing: Cell<bool>,
    system_dark: Cell<bool>,
}

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

pub fn current() -> Option<Rc<App>> {
    APP.with(|a| a.borrow().clone())
}

impl App {
    fn new(gtk: gtk4::Application) -> Rc<App> {
        let config = Config::load();
        let theme = Theme::resolve(&config, true);
        Rc::new(App {
            gtk,
            config: RefCell::new(config),
            theme: RefCell::new(theme),
            t: i18n::t(),
            compositor: Arc::from(compositor::detect()),
            prefs: Cell::new(Prefs {
                delay: 0,
                audio: true,
            }),
            card: ResultCard::new(),
            pins: Pins::new(),
            recorder: Recorder::new(),
            scroller: Scroller::new(),
            overlay: RefCell::new(None),
            freezing: Cell::new(false),
            system_dark: Cell::new(true),
        })
    }

    pub fn refresh_theme(&self) {
        let theme = Theme::resolve(&self.config.borrow(), self.system_dark.get());
        theme::install(&theme);
        self.theme.replace(theme);
        if let Some(o) = self.overlay() {
            o.queue_draw();
        }
    }

    pub fn reload_config(&self) -> anyhow::Result<()> {
        let config = Config::try_load()?;
        self.config.replace(config);
        self.refresh_theme();
        for key in &self.theme.borrow().ignored {
            eprintln!("screepy: ignoring theme override {key}");
        }
        Ok(())
    }

    pub fn overlay(&self) -> Option<Overlay> {
        self.overlay.borrow().clone()
    }

    pub(crate) fn overlay_closed(&self, o: &Overlay) {
        let mut slot = self.overlay.borrow_mut();
        if slot.as_ref().is_some_and(|cur| cur.window() == o.window()) {
            *slot = None;
        }
    }

    pub fn focused_monitor(&self) -> Option<gdk::Monitor> {
        self.compositor
            .focused_output()
            .and_then(|n| ui::monitor_named(&n))
            .or_else(|| ui::monitors().into_iter().next())
    }

    // ---- commands

    pub fn open(self: &Rc<Self>, kind: Kind) {
        if self.recorder.busy() {
            self.recorder.stop(self);
            return;
        }
        if self.scroller.busy() {
            self.scroller.finish(self);
            return;
        }
        if self.overlay.borrow().is_some() || self.freezing.get() {
            return;
        }
        let cfg = self.config.borrow();
        if kind == Kind::Text && !cfg.ocr.enable {
            notify::send(self.t.app, self.t.ocr_off, "");
            return;
        }
        if kind == Kind::Qr && !cfg.qr.enable {
            notify::send(self.t.app, self.t.qr_off, "");
            return;
        }
        drop(cfg);
        let Some(monitor) = self.focused_monitor() else {
            notify::send(self.t.app, self.t.failed, "");
            return;
        };
        let info = ui::output_info(&monitor);
        self.freezing.set(true);
        let app = self.clone();
        glib::spawn_future_local(async move {
            let comp = app.compositor.clone();
            let out = info.clone();
            let job = gio::spawn_blocking(move || {
                let frame = capture::grab_output(&out.name, comp.as_ref())?;
                let windows = comp.windows(&out);
                anyhow::Ok((frame, windows))
            })
            .await;
            app.freezing.set(false);
            match job {
                Ok(Ok((frame, windows))) => {
                    let o = Overlay::open(&app, kind, frame, info, &monitor, windows);
                    app.overlay.replace(Some(o));
                }
                Ok(Err(e)) => {
                    eprintln!("screepy: {e:#}");
                    notify::send(app.t.app, app.t.failed, "");
                }
                Err(_) => notify::send(app.t.app, app.t.failed, ""),
            }
        });
    }

    pub fn screen(self: &Rc<Self>) {
        if self.overlay.borrow().is_some()
            || self.freezing.get()
            || self.recorder.busy()
            || self.scroller.busy()
        {
            return;
        }
        deliver::screen(self);
    }

    pub fn dispatch(self: &Rc<Self>, cmd: Command) -> Reply {
        match cmd {
            Command::Open { kind } => self.open(kind),
            Command::Screen => self.screen(),
            Command::Stop => {
                if self.scroller.busy() {
                    self.scroller.finish(self);
                } else {
                    self.recorder.stop(self);
                }
            }
            Command::Cancel => {
                self.scroller.cancel(self);
                if let Some(o) = self.overlay() {
                    o.cancel();
                }
            }
            Command::Capture => {
                if let Some(o) = self.overlay() {
                    o.capture_now();
                }
            }
            Command::Mode { mode } => {
                if let Some(o) = self.overlay() {
                    o.set_mode(mode);
                }
            }
            Command::Pin { path } => {
                if let Err(e) = self.pins.add(self, &path, None) {
                    return Reply::err(e.to_string());
                }
            }
            Command::UnpinAll => self.pins.close_all(self),
            Command::RestoreClipboard => clipboard::restore(),
            Command::Reload => {
                if let Err(e) = self.reload_config() {
                    return Reply::err(format!("{e:#}"));
                }
            }
            Command::Ping => {}
            Command::Quit => {
                ipc::remove_socket();
                self.gtk.quit();
            }
        }
        Reply::ok()
    }
}

fn dispatch(cmd: Command) -> Reply {
    match current() {
        Some(app) => app.dispatch(cmd),
        None => Reply::err("the daemon is starting"),
    }
}

pub fn run_daemon() -> glib::ExitCode {
    let gtk = gtk4::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    gtk.connect_startup(|g| {
        let app = App::new(g.clone());
        APP.with(|a| a.replace(Some(app.clone())));
        app.refresh_theme();
        let weak = Rc::downgrade(&app);
        theme::watch_system(move |dark| {
            if let Some(app) = weak.upgrade() {
                app.system_dark.set(dark);
                app.refresh_theme();
            }
        });
        let weak = Rc::downgrade(&app);
        config::watch(move || {
            if let Some(app) = weak.upgrade()
                && let Err(e) = app.reload_config()
            {
                eprintln!("screepy: {e:#}");
                notify::send(app.t.app, app.t.config_invalid, &format!("{e:#}"));
            }
        });
        if let Err(e) = ipc::listen(dispatch) {
            eprintln!("screepy: {e:#}");
            g.quit();
            return;
        }
        std::mem::forget(g.hold());
    });
    gtk.connect_activate(|_| {});
    gtk.connect_shutdown(|_| {
        ipc::remove_socket();
        APP.with(|a| a.replace(None));
    });
    gtk.run_with_args(&[] as &[&str])
}
