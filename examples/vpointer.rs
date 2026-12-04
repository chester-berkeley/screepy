use std::time::{Duration, Instant};

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_pointer, wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1 as manager, zwlr_virtual_pointer_v1 as vp,
};

const BTN_LEFT: u32 = 0x110;

struct State;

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

delegate_noop!(State: ignore wl_seat::WlSeat);
delegate_noop!(State: manager::ZwlrVirtualPointerManagerV1);
delegate_noop!(State: vp::ZwlrVirtualPointerV1);

fn usage() -> ! {
    eprintln!(
        "usage: vpointer <layout-w> <layout-h> move X Y | click|rclick|mclick|dclick X Y | scroll|scrollup X Y N | drag X1 Y1 X2 Y2 | hover X Y SECONDS | hold SECONDS"
    );
    std::process::exit(64)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<u32> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let verb = std::env::args().nth(3).unwrap_or_default();
    if args.len() < 3 {
        usage();
    }
    let (w, h) = (args[0], args[1]);
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let qh = queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=1, ())?;
    let mgr: manager::ZwlrVirtualPointerManagerV1 = globals.bind(&qh, 1..=1, ())?;
    let p = mgr.create_virtual_pointer(Some(&seat), &qh, ());
    let start = Instant::now();
    let now = || start.elapsed().as_millis() as u32;
    let mut state = State;
    let mut go = |x: u32,
                  y: u32,
                  queue: &mut wayland_client::EventQueue<State>|
     -> Result<(), Box<dyn std::error::Error>> {
        p.motion_absolute(now(), x, y, w, h);
        p.frame();
        queue.roundtrip(&mut state)?;
        std::thread::sleep(Duration::from_millis(16));
        Ok(())
    };
    match (verb.as_str(), &args[2..]) {
        ("move", [x, y]) => go(*x, *y, &mut queue)?,
        ("click", [x, y]) => {
            go(*x, *y, &mut queue)?;
            p.button(now(), BTN_LEFT, wl_pointer::ButtonState::Pressed);
            p.frame();
            p.button(now(), BTN_LEFT, wl_pointer::ButtonState::Released);
            p.frame();
        }
        ("drag", [x1, y1, x2, y2]) => {
            go(*x1, *y1, &mut queue)?;
            p.button(now(), BTN_LEFT, wl_pointer::ButtonState::Pressed);
            p.frame();
            for i in 1..=20 {
                let x = *x1 as i64 + (*x2 as i64 - *x1 as i64) * i / 20;
                let y = *y1 as i64 + (*y2 as i64 - *y1 as i64) * i / 20;
                go(x as u32, y as u32, &mut queue)?;
            }
            p.button(now(), BTN_LEFT, wl_pointer::ButtonState::Released);
            p.frame();
        }
        ("rclick" | "mclick" | "dclick", [x, y]) => {
            go(*x, *y, &mut queue)?;
            let (btn, times) = match verb.as_str() {
                "rclick" => (BTN_LEFT + 1, 1),
                "mclick" => (BTN_LEFT + 2, 1),
                _ => (BTN_LEFT, 2),
            };
            for _ in 0..times {
                p.button(now(), btn, wl_pointer::ButtonState::Pressed);
                p.frame();
                p.button(now(), btn, wl_pointer::ButtonState::Released);
                p.frame();
                queue.roundtrip(&mut state)?;
                std::thread::sleep(Duration::from_millis(40));
            }
        }
        ("scroll" | "scrollup", [x, y, n]) => {
            go(*x, *y, &mut queue)?;
            let sign = if verb == "scroll" { 1.0 } else { -1.0 };
            for _ in 0..*n {
                p.axis_source(wl_pointer::AxisSource::Wheel);
                p.axis_discrete(
                    now(),
                    wl_pointer::Axis::VerticalScroll,
                    sign * 15.0,
                    sign as i32,
                );
                p.frame();
                queue.roundtrip(&mut state)?;
                std::thread::sleep(Duration::from_millis(30));
            }
        }
        ("hover", [x, y, secs]) => {
            for i in (0..=10).rev() {
                go(*x, y.saturating_sub(i * 6), &mut queue)?;
            }
            std::thread::sleep(Duration::from_secs(u64::from(*secs)));
        }
        ("hold", [secs]) => {
            go(w / 2, h / 2, &mut queue)?;
            std::thread::sleep(Duration::from_secs(u64::from(*secs)));
        }
        _ => usage(),
    }
    queue.roundtrip(&mut state)?;
    p.destroy();
    queue.roundtrip(&mut state)?;
    Ok(())
}
