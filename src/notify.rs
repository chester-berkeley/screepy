use std::process::{Command, Stdio};

pub fn send(app: &str, summary: &str, body: &str) {
    let mut cmd = Command::new("notify-send");
    cmd.args(["-a", app, summary]);
    if !body.is_empty() {
        cmd.arg(body);
    }
    let spawned = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Ok(mut child) = spawned {
        std::thread::spawn(move || child.wait());
    }
}
