use std::io;
use std::os::unix::process::CommandExt;
use std::process::Command;

use rustix::process::{Signal, getpid, getppid, set_parent_process_death_signal};

pub fn tie(cmd: &mut Command, signal: Signal) -> &mut Command {
    let parent = getpid();
    let hook = move || {
        set_parent_process_death_signal(Some(signal))?;
        if getppid() != Some(parent) {
            return Err(io::Error::other("the parent is gone"));
        }
        Ok(())
    };
    unsafe { cmd.pre_exec(hook) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;
    use std::process::Stdio;

    #[test]
    fn child_dies_with_the_spawning_thread() {
        let child = std::thread::spawn(|| {
            tie(
                Command::new("sleep").arg("30").stdin(Stdio::null()),
                Signal::TERM,
            )
            .spawn()
            .expect("sleep runs")
        })
        .join()
        .expect("spawner joins");
        let mut child = child;
        let status = child.wait().expect("sleep is reaped");
        assert_eq!(status.signal(), Some(Signal::TERM.as_raw()));
    }

    #[test]
    fn tied_child_runs_normally() {
        let status = tie(Command::new("true").stdin(Stdio::null()), Signal::INT)
            .status()
            .expect("true runs");
        assert!(status.success());
    }
}
