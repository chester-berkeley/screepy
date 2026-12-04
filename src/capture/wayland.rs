use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::os::fd::{AsFd, OwnedFd};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use image::RgbaImage;
use rustix::event::{PollFd, PollFlags};
use wayland_client::backend::WaylandError;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_buffer, wl_output, wl_registry, wl_shm, wl_shm_pool};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::ext::image_capture_source::v1::client::{
    ext_image_capture_source_v1, ext_output_image_capture_source_manager_v1 as ext_source,
};
use wayland_protocols::ext::image_copy_capture::v1::client::{
    ext_image_copy_capture_frame_v1 as ext_frame, ext_image_copy_capture_manager_v1 as ext_manager,
    ext_image_copy_capture_session_v1 as ext_session,
};
use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1 as wlr_frame, zwlr_screencopy_manager_v1 as wlr_manager,
};

use super::pixels::{Layout, to_rgba, untransform};

#[derive(Default)]
struct State {
    names: Vec<(wl_output::WlOutput, Option<String>, wl_output::Transform)>,
    size: Option<(u32, u32)>,
    formats: Vec<wl_shm::Format>,
    session_done: bool,
    stopped: bool,
    wlr_offers: Vec<(wl_shm::Format, u32, u32, u32)>,
    wlr_done: bool,
    y_invert: bool,
    transform: Option<wl_output::Transform>,
    ready: bool,
    failed: bool,
}

struct Shm {
    shm: wl_shm::WlShm,
}

struct Globals {
    shm: Shm,
    ext: Option<(
        ext_source::ExtOutputImageCaptureSourceManagerV1,
        ext_manager::ExtImageCopyCaptureManagerV1,
    )>,
    wlr: Option<wlr_manager::ZwlrScreencopyManagerV1>,
}

struct Buffer {
    file: File,
    buffer: wl_buffer::WlBuffer,
    layout: Layout,
}

const PREFERRED: [wl_shm::Format; 4] = [
    wl_shm::Format::Xrgb8888,
    wl_shm::Format::Argb8888,
    wl_shm::Format::Xbgr8888,
    wl_shm::Format::Abgr8888,
];

pub fn grab(output: &str) -> Result<RgbaImage> {
    let conn = Connection::connect_to_env().context("no wayland connection")?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let qh = queue.handle();
    let mut state = State::default();

    for g in globals.contents().clone_list() {
        if g.interface == wl_output::WlOutput::interface().name && g.version >= 4 {
            let o: wl_output::WlOutput = globals.registry().bind(g.name, 4, &qh, ());
            state.names.push((o, None, wl_output::Transform::Normal));
        }
    }
    let shm = Shm {
        shm: globals.bind(&qh, 1..=1, ())?,
    };
    let ext = match (globals.bind(&qh, 1..=1, ()), globals.bind(&qh, 1..=1, ())) {
        (Ok(s), Ok(m)) => Some((s, m)),
        _ => None,
    };
    let wlr = globals.bind(&qh, 1..=3, ()).ok();
    let g = Globals { shm, ext, wlr };
    queue.roundtrip(&mut state)?;

    let target = state
        .names
        .iter()
        .find(|(_, n, _)| n.as_deref() == Some(output))
        .map(|(o, _, _)| o.clone())
        .ok_or_else(|| anyhow!("output {output} not found"))?;

    let mut last = anyhow!("no screen capture protocol available");
    if g.ext.is_some() {
        match grab_ext(&g, &target, &mut queue, &mut state) {
            Ok(img) => return Ok(img),
            Err(e) => last = e,
        }
    }
    if g.wlr.is_some() {
        state = State {
            names: std::mem::take(&mut state.names),
            ..State::default()
        };
        match grab_wlr(&g, &target, &mut queue, &mut state) {
            Ok(img) => return Ok(img),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn make_buffer(shm: &Shm, qh: &QueueHandle<State>, layout: Layout) -> Result<Buffer> {
    let size = layout.stride as u64 * u64::from(layout.height);
    let fd: OwnedFd = rustix::fs::memfd_create("screepy-frame", rustix::fs::MemfdFlags::CLOEXEC)?;
    rustix::fs::ftruncate(&fd, size)?;
    let pool = shm
        .shm
        .create_pool(fd.as_fd(), i32::try_from(size)?, qh, ());
    let buffer = pool.create_buffer(
        0,
        i32::try_from(layout.width)?,
        i32::try_from(layout.height)?,
        i32::try_from(layout.stride)?,
        layout.format,
        qh,
        (),
    );
    pool.destroy();
    Ok(Buffer {
        file: File::from(fd),
        buffer,
        layout,
    })
}

fn read_buffer(mut buf: Buffer) -> Result<RgbaImage> {
    let mut data = vec![0u8; buf.layout.stride as usize * buf.layout.height as usize];
    buf.file.seek(SeekFrom::Start(0))?;
    buf.file.read_exact(&mut data)?;
    buf.buffer.destroy();
    to_rgba(&data, &buf.layout)
}

const WAIT: Duration = Duration::from_secs(2);

fn wait<F: Fn(&State) -> bool>(
    queue: &mut EventQueue<State>,
    state: &mut State,
    until: F,
) -> Result<()> {
    let deadline = Instant::now() + WAIT;
    loop {
        queue.dispatch_pending(state)?;
        if until(state) {
            return Ok(());
        }
        queue.flush()?;
        let Some(guard) = queue.prepare_read() else {
            continue;
        };
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            bail!("the compositor did not deliver the frame in time");
        }
        let timeout = rustix::event::Timespec {
            tv_sec: i64::try_from(left.as_secs()).unwrap_or(i64::MAX),
            tv_nsec: i64::from(left.subsec_nanos()),
        };
        let ready = {
            let fd = guard.connection_fd();
            let mut fds = [PollFd::new(&fd, PollFlags::IN | PollFlags::ERR)];
            match rustix::event::poll(&mut fds, Some(&timeout)) {
                Ok(n) => n > 0,
                Err(rustix::io::Errno::INTR) => false,
                Err(e) => return Err(e.into()),
            }
        };
        if ready {
            match guard.read() {
                Ok(_) => {}
                Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e.into()),
            }
        }
    }
}

fn grab_ext(
    g: &Globals,
    output: &wl_output::WlOutput,
    queue: &mut EventQueue<State>,
    state: &mut State,
) -> Result<RgbaImage> {
    let Some((sources, manager)) = &g.ext else {
        bail!("ext-image-copy-capture unavailable");
    };
    let qh = queue.handle();
    let source = sources.create_source(output, &qh, ());
    let session = manager.create_session(&source, ext_manager::Options::empty(), &qh, ());
    wait(queue, state, |s| s.session_done || s.stopped)?;
    if state.stopped {
        bail!("capture session stopped");
    }
    let (w, h) = state.size.ok_or_else(|| anyhow!("no buffer size"))?;
    let format = PREFERRED
        .into_iter()
        .find(|f| state.formats.contains(f))
        .ok_or_else(|| anyhow!("no supported shm format"))?;
    let buf = make_buffer(
        &g.shm,
        &qh,
        Layout {
            format,
            width: w,
            height: h,
            stride: w * 4,
            y_invert: false,
        },
    )?;
    let frame = session.create_frame(&qh, ());
    frame.attach_buffer(&buf.buffer);
    frame.damage_buffer(0, 0, i32::try_from(w)?, i32::try_from(h)?);
    frame.capture();
    wait(queue, state, |s| s.ready || s.failed)?;
    frame.destroy();
    session.destroy();
    source.destroy();
    if state.failed {
        bail!("ext-image-copy-capture failed");
    }
    let transform = state.transform.unwrap_or(wl_output::Transform::Normal);
    Ok(untransform(read_buffer(buf)?, transform))
}

fn grab_wlr(
    g: &Globals,
    output: &wl_output::WlOutput,
    queue: &mut EventQueue<State>,
    state: &mut State,
) -> Result<RgbaImage> {
    let Some(manager) = &g.wlr else {
        bail!("wlr-screencopy unavailable");
    };
    let qh = queue.handle();
    let frame = manager.capture_output(0, output, &qh, ());
    let v3 = frame.version() >= 3;
    wait(queue, state, |s| {
        s.failed
            || if v3 {
                s.wlr_done
            } else {
                !s.wlr_offers.is_empty()
            }
    })?;
    if state.failed {
        bail!("wlr-screencopy failed");
    }
    let (format, w, h, stride) = PREFERRED
        .into_iter()
        .find_map(|f| state.wlr_offers.iter().find(|o| o.0 == f).copied())
        .ok_or_else(|| anyhow!("no supported shm format"))?;
    let buf = make_buffer(
        &g.shm,
        &qh,
        Layout {
            format,
            width: w,
            height: h,
            stride,
            y_invert: false,
        },
    )?;
    frame.copy(&buf.buffer);
    wait(queue, state, |s| s.ready || s.failed)?;
    frame.destroy();
    if state.failed {
        bail!("wlr-screencopy copy failed");
    }
    let mut buf = buf;
    buf.layout.y_invert = state.y_invert;
    let transform = state
        .names
        .iter()
        .find(|(o, _, _)| o == output)
        .map_or(wl_output::Transform::Normal, |e| e.2);
    Ok(untransform(read_buffer(buf)?, transform))
}

// ---- dispatch

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(
        state: &mut Self,
        proxy: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(entry) = state.names.iter_mut().find(|(o, _, _)| o == proxy) else {
            return;
        };
        match event {
            wl_output::Event::Name { name } => entry.1 = Some(name),
            wl_output::Event::Geometry {
                transform: WEnum::Value(t),
                ..
            } => entry.2 = t,
            _ => {}
        }
    }
}

impl Dispatch<ext_session::ExtImageCopyCaptureSessionV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ext_session::ExtImageCopyCaptureSessionV1,
        event: ext_session::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_session::Event::BufferSize { width, height } => state.size = Some((width, height)),
            ext_session::Event::ShmFormat {
                format: WEnum::Value(f),
            } => state.formats.push(f),
            ext_session::Event::Done => state.session_done = true,
            ext_session::Event::Stopped => state.stopped = true,
            _ => {}
        }
    }
}

impl Dispatch<ext_frame::ExtImageCopyCaptureFrameV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ext_frame::ExtImageCopyCaptureFrameV1,
        event: ext_frame::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_frame::Event::Transform {
                transform: WEnum::Value(t),
            } => state.transform = Some(t),
            ext_frame::Event::Ready => state.ready = true,
            ext_frame::Event::Failed { .. } => state.failed = true,
            _ => {}
        }
    }
}

impl Dispatch<wlr_frame::ZwlrScreencopyFrameV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &wlr_frame::ZwlrScreencopyFrameV1,
        event: wlr_frame::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wlr_frame::Event::Buffer {
                format: WEnum::Value(f),
                width,
                height,
                stride,
            } => {
                state.wlr_offers.push((f, width, height, stride));
            }
            wlr_frame::Event::Flags {
                flags: WEnum::Value(f),
            } => {
                state.y_invert = f.contains(wlr_frame::Flags::YInvert);
            }
            wlr_frame::Event::BufferDone => state.wlr_done = true,
            wlr_frame::Event::Ready { .. } => state.ready = true,
            wlr_frame::Event::Failed => state.failed = true,
            _ => {}
        }
    }
}

delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
delegate_noop!(State: ignore wl_buffer::WlBuffer);
delegate_noop!(State: ext_source::ExtOutputImageCaptureSourceManagerV1);
delegate_noop!(State: ext_image_capture_source_v1::ExtImageCaptureSourceV1);
delegate_noop!(State: ext_manager::ExtImageCopyCaptureManagerV1);
delegate_noop!(State: wlr_manager::ZwlrScreencopyManagerV1);
