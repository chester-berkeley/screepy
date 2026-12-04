use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Command as Process, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};

use super::{Command, Reply, socket_path};

fn connect() -> Option<UnixStream> {
    UnixStream::connect(socket_path()).ok()
}

fn spawn_daemon() -> Result<UnixStream> {
    let exe = std::env::current_exe().context("cannot locate the screepy binary")?;
    Process::new(exe)
        .arg("daemon")
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("cannot start the screepy daemon")?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        if let Some(s) = connect() {
            return Ok(s);
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    Err(anyhow!("the screepy daemon did not start"))
}

pub fn send(cmd: &Command) -> Result<Reply> {
    let mut stream = match connect() {
        Some(s) => s,
        None if matches!(
            cmd,
            Command::Quit | Command::Ping | Command::Cancel | Command::Stop | Command::Reload
        ) =>
        {
            return Err(anyhow!("the screepy daemon is not running"));
        }
        None => spawn_daemon()?,
    };
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    let mut line = serde_json::to_string(cmd)?;
    line.push('\n');
    stream.write_all(line.as_bytes())?;
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer)?;
    if answer.trim().is_empty() {
        return Ok(Reply::ok());
    }
    Ok(serde_json::from_str(answer.trim())?)
}
