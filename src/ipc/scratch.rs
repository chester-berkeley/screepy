use std::fs::File;
use std::path::Path;

use rustix::fs::FlockOperation;

const SCRATCH: [(&str, &str); 6] = [
    ("screepy-pin-", ".png"),
    ("screepy-text-", ".png"),
    ("screepy-scan-", ".png"),
    ("screepy-ocrwork-", ".png"),
    ("screepy-rec-thumb-", ".png"),
    ("screepy-rec-", ".mp4"),
];

pub fn is_scratch(name: &str) -> bool {
    SCRATCH.iter().any(|(prefix, ext)| {
        name.len() > prefix.len() + ext.len() && name.starts_with(prefix) && name.ends_with(ext)
    })
}

fn is_daemon_lock(name: &str) -> bool {
    name.starts_with("screepy-") && name.ends_with(".sock.lock")
}

fn held(lock: &Path) -> bool {
    let Ok(file) = File::open(lock) else {
        return false;
    };
    matches!(
        rustix::fs::flock(&file, FlockOperation::NonBlockingLockShared),
        Err(rustix::io::Errno::WOULDBLOCK)
    )
}

pub fn other_daemon(dir: &Path, own_lock: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|e| {
        let path = e.path();
        path != own_lock && is_daemon_lock(&e.file_name().to_string_lossy()) && held(&path)
    })
}

pub fn sweep(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for e in entries.flatten() {
        if !is_scratch(&e.file_name().to_string_lossy()) {
            continue;
        }
        let path = e.path();
        let regular = std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_file());
        if regular && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

pub fn clean(dir: &Path, own_lock: &Path) -> usize {
    if other_daemon(dir, own_lock) {
        return 0;
    }
    sweep(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::server::{lock_path, try_lock};

    fn temp(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("screepy-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn matches_only_scratch_names() {
        assert!(is_scratch("screepy-pin-1733300000000.png"));
        assert!(is_scratch("screepy-text-2026-12-04_10-00-00.png"));
        assert!(is_scratch("screepy-rec-2026-12-04_10-00-00.mp4"));
        assert!(is_scratch("screepy-rec-thumb-2026-12-04_10-00-00.png"));
        assert!(!is_scratch("screepy-pin-.png"));
        assert!(!is_scratch("screepy-rec-a.png"));
        assert!(!is_scratch("screepy-wayland-1.sock"));
        assert!(!is_scratch("screepy-wayland-1.sock.lock"));
        assert!(!is_scratch("screepy-clip-2026-12-04_10-00-00.png"));
        assert!(!is_scratch("screepy-clip"));
        assert!(!is_scratch("other-pin-1.png"));
    }

    #[test]
    fn sweep_keeps_socket_lock_and_clipboard() {
        let dir = temp("sweep");
        let doomed = [
            "screepy-pin-1.png",
            "screepy-text-a.png",
            "screepy-scan-a.png",
            "screepy-ocrwork-1-a.png",
            "screepy-rec-thumb-a.png",
            "screepy-rec-a.mp4",
        ];
        let kept = [
            "screepy-wayland-1.sock",
            "screepy-wayland-1.sock.lock",
            "screepy-clip-a.png",
            "notes.png",
        ];
        for name in doomed.iter().chain(&kept) {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        std::fs::create_dir(dir.join("screepy-clip")).unwrap();
        std::fs::write(dir.join("screepy-clip").join("screepy-pin-1.png"), b"x").unwrap();
        std::fs::create_dir(dir.join("screepy-pin-dir.png")).unwrap();
        let target = dir.join("notes.png");
        std::os::unix::fs::symlink(&target, dir.join("screepy-pin-link.png")).unwrap();
        assert_eq!(sweep(&dir), doomed.len());
        for name in doomed {
            assert!(!dir.join(name).exists(), "{name} survived");
        }
        for name in kept {
            assert!(dir.join(name).exists(), "{name} removed");
        }
        assert!(dir.join("screepy-clip").join("screepy-pin-1.png").exists());
        assert!(dir.join("screepy-pin-dir.png").is_dir());
        assert!(dir.join("screepy-pin-link.png").symlink_metadata().is_ok());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn clean_waits_for_other_daemons() {
        let dir = temp("clean");
        let own = dir.join("screepy-wayland-1.sock");
        let other = dir.join("screepy-wayland-2.sock");
        let own_lock = try_lock(&own).unwrap();
        assert!(own_lock.is_some());
        std::fs::write(dir.join("screepy-pin-1.png"), b"x").unwrap();
        let other_lock = try_lock(&other).unwrap();
        assert!(other_lock.is_some());
        assert_eq!(clean(&dir, &lock_path(&own)), 0);
        assert!(dir.join("screepy-pin-1.png").exists());
        drop(other_lock);
        assert!(lock_path(&other).exists());
        assert_eq!(clean(&dir, &lock_path(&own)), 1);
        assert!(!dir.join("screepy-pin-1.png").exists());
        assert!(try_lock(&other).unwrap().is_some());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
