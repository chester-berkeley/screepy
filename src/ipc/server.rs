use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use rustix::fs::FlockOperation;

use super::{Command, Reply, socket_path};

struct Owned {
    _lock: File,
    socket: PathBuf,
}

static OWNED: Mutex<Option<Owned>> = Mutex::new(None);

pub fn lock_path(socket: &Path) -> PathBuf {
    let mut name = socket.as_os_str().to_owned();
    name.push(".lock");
    PathBuf::from(name)
}

pub fn try_lock(socket: &Path) -> Result<Option<File>> {
    let path = lock_path(socket);
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .with_context(|| format!("cannot open {}", path.display()))?;
    match rustix::fs::flock(&file, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(Some(file)),
        Err(rustix::io::Errno::WOULDBLOCK) => Ok(None),
        Err(e) => Err(e).with_context(|| format!("cannot lock {}", path.display())),
    }
}

pub fn listen<F>(handler: F) -> Result<()>
where
    F: Fn(Command) -> Reply + Clone + Send + 'static,
{
    let path = socket_path();
    let Some(lock) = try_lock(&path)? else {
        return Err(anyhow!("a screepy daemon is already running"));
    };
    if UnixStream::connect(&path).is_ok() {
        return Err(anyhow!("a screepy daemon is already running"));
    }
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path)?;
    if let Ok(mut slot) = OWNED.lock() {
        *slot = Some(Owned {
            _lock: lock,
            socket: path,
        });
    }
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
    let owned = OWNED.lock().ok().and_then(|mut slot| slot.take());
    if let Some(o) = owned {
        let _ = std::fs::remove_file(&o.socket);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_is_exclusive() {
        let dir = std::env::temp_dir().join(format!("screepy-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("s.sock");
        assert_eq!(lock_path(&sock), dir.join("s.sock.lock"));
        let first = try_lock(&sock).unwrap();
        assert!(first.is_some());
        assert!(try_lock(&sock).unwrap().is_none());
        drop(first);
        assert!(try_lock(&sock).unwrap().is_some());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
