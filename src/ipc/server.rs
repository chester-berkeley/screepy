use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::mpsc;
use std::time::Duration;

use anyhow::{Result, anyhow};

use super::{Command, Reply, socket_path};

pub fn listen<F>(handler: F) -> Result<()>
where
    F: Fn(Command) -> Reply + Clone + Send + 'static,
{
    let path = socket_path();
    if UnixStream::connect(&path).is_ok() {
        return Err(anyhow!("a screepy daemon is already running"));
    }
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path)?;
    std::thread::Builder::new()
        .name("screepy-ipc".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let handler = handler.clone();
                let _ = serve(stream, handler);
            }
        })?;
    Ok(())
}

fn serve<F>(stream: UnixStream, handler: F) -> Result<()>
where
    F: Fn(Command) -> Reply + Send + 'static,
{
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line)?;
    let reply = match serde_json::from_str::<Command>(line.trim()) {
        Ok(cmd) => {
            let (tx, rx) = mpsc::channel();
            gtk4::glib::MainContext::default().invoke(move || {
                let _ = tx.send(handler(cmd));
            });
            rx.recv_timeout(Duration::from_secs(10))
                .unwrap_or_else(|_| Reply::err("the daemon did not answer"))
        }
        Err(e) => Reply::err(format!("bad request: {e}")),
    };
    let mut out = serde_json::to_string(&reply)?;
    out.push('\n');
    (&stream).write_all(out.as_bytes())?;
    Ok(())
}

pub fn remove_socket() {
    let _ = std::fs::remove_file(socket_path());
}
