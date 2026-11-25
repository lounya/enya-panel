use std::fs::{OpenOptions, Permissions};
use std::io::{ErrorKind, Seek, SeekFrom, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocketPaths {
    pub socket: PathBuf,
    pub lock: PathBuf,
}

impl SocketPaths {
    pub fn resolve(explicit: Option<&Path>) -> Self {
        Self::from_socket(enya_client::resolve_socket_path(explicit))
    }

    pub fn from_socket(socket: PathBuf) -> Self {
        let lock = enya_client::lock_path_for(&socket);
        Self { socket, lock }
    }

    pub fn ensure_parent(&self) -> Result<(), LifecycleError> {
        let parent = self
            .socket
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        ensure_dir_private(parent)
    }
}

fn ensure_dir_private(path: &Path) -> Result<(), LifecycleError> {
    if path.as_os_str().is_empty() {
        return Ok(());
    }
    match std::fs::create_dir(path) {
        Ok(()) => {
            std::fs::set_permissions(path, Permissions::from_mode(0o700))?;
            Ok(())
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            if let Some(parent) = path.parent() {
                ensure_dir_private(parent)?;
            }
            match std::fs::create_dir(path) {
                Ok(()) => {
                    std::fs::set_permissions(path, Permissions::from_mode(0o700))?;
                    Ok(())
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
                Err(error) => Err(error.into()),
            }
        }
        Err(error) => Err(error.into()),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum LifecycleError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid lock file: {0}")]
    Lock(String),
    #[error("socket path is not a socket: {0}")]
    NotSocket(PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockContent {
    pub pid: u32,
    pub start_time: u64,
}

#[derive(Debug)]
pub enum LockOutcome {
    Acquired(LockGuard),
    AlreadyRunning { pid: Option<u32> },
}

#[derive(Debug)]
pub struct LockGuard {
    file: std::fs::File,
}

impl LockGuard {
    pub fn release(self) {
        drop(self.file);
    }
}

pub fn acquire_lock(path: &Path) -> Result<LockOutcome, LifecycleError> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(|error| {
            if error.raw_os_error() == Some(libc::ELOOP) {
                LifecycleError::Lock("lock path is a symlink".into())
            } else {
                error.into()
            }
        })?;
    let locked = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if locked != 0 {
        let error = std::io::Error::last_os_error();
        if error.kind() == ErrorKind::WouldBlock {
            return Ok(LockOutcome::AlreadyRunning {
                pid: read_lock(path).ok().map(|content| content.pid),
            });
        }
        return Err(error.into());
    }
    file.set_permissions(Permissions::from_mode(0o600))?;
    let content = LockContent {
        pid: process::id(),
        start_time: self_start_time()?,
    };
    let encoded =
        serde_json::to_vec(&content).map_err(|error| LifecycleError::Lock(error.to_string()))?;
    file.set_len(0)?;
    file.seek(SeekFrom::Start(0))?;
    file.write_all(&encoded)?;
    file.write_all(b"\n")?;
    file.flush()?;
    Ok(LockOutcome::Acquired(LockGuard { file }))
}

fn self_start_time() -> Result<u64, LifecycleError> {
    process_start_time(process::id())
        .ok_or_else(|| LifecycleError::Lock("cannot read own start time".into()))
}

fn read_lock(path: &Path) -> Result<LockContent, LifecycleError> {
    let bytes = std::fs::read(path)?;
    serde_json::from_slice(&bytes).map_err(|error| LifecycleError::Lock(error.to_string()))
}

pub fn process_start_time(pid: u32) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    parse_proc_stat(&stat)
}

fn parse_proc_stat(stat: &str) -> Option<u64> {
    let close = stat.rfind(')')?;
    stat.get(close + 1..)?
        .split_whitespace()
        .nth(19)?
        .parse()
        .ok()
}

pub fn remove_socket(path: &Path) -> Result<(), LifecycleError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.file_type().is_socket() {
                std::fs::remove_file(path)?;
                Ok(())
            } else {
                Err(LifecycleError::NotSocket(path.to_path_buf()))
            }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;
    use std::sync::{Arc, Barrier, mpsc};

    fn mode_of(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn read_content(path: &Path) -> LockContent {
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }

    #[test]
    fn acquire_and_release_lock() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("enya-control.lock");
        let guard = match acquire_lock(&path).unwrap() {
            LockOutcome::Acquired(guard) => guard,
            other => panic!("expected lock, got {other:?}"),
        };
        assert!(path.exists());
        let content = read_content(&path);
        assert_eq!(content.pid, process::id());
        assert!(content.start_time > 0);
        guard.release();
        assert!(path.exists());
        assert!(matches!(
            acquire_lock(&path).unwrap(),
            LockOutcome::Acquired(_)
        ));
    }

    #[test]
    fn second_acquire_reports_live_pid() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("enya-control.lock");
        let _guard = match acquire_lock(&path).unwrap() {
            LockOutcome::Acquired(guard) => guard,
            other => panic!("expected lock, got {other:?}"),
        };
        match acquire_lock(&path).unwrap() {
            LockOutcome::AlreadyRunning { pid } => assert_eq!(pid, Some(process::id())),
            other => panic!("expected running, got {other:?}"),
        }
    }

    #[test]
    fn leftover_lock_file_is_acquired() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("enya-control.lock");
        std::fs::write(&path, r#"{"pid":4294967295,"start_time":1}"#).unwrap();
        assert!(matches!(
            acquire_lock(&path).unwrap(),
            LockOutcome::Acquired(_)
        ));
        assert_eq!(read_content(&path).pid, process::id());
    }

    #[test]
    fn corrupt_leftover_lock_is_acquired() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("enya-control.lock");
        std::fs::write(&path, "not json").unwrap();
        assert!(matches!(
            acquire_lock(&path).unwrap(),
            LockOutcome::Acquired(_)
        ));
        assert_eq!(read_content(&path).pid, process::id());
    }

    #[test]
    fn corrupt_content_of_held_lock_reports_no_pid() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("enya-control.lock");
        let _guard = match acquire_lock(&path).unwrap() {
            LockOutcome::Acquired(guard) => guard,
            other => panic!("expected lock, got {other:?}"),
        };
        std::fs::write(&path, "not json").unwrap();
        match acquire_lock(&path).unwrap() {
            LockOutcome::AlreadyRunning { pid } => assert_eq!(pid, None),
            other => panic!("expected running, got {other:?}"),
        }
    }

    #[test]
    fn lock_path_symlink_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        let path = dir.path().join("enya-control.lock");
        std::fs::write(&target, "keep me").unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
        assert!(matches!(acquire_lock(&path), Err(LifecycleError::Lock(_))));
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "keep me");
    }

    #[test]
    fn racing_acquires_leave_exactly_one_winner() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("enya-control.lock");
        std::fs::write(&path, "stale").unwrap();
        let barrier = Arc::new(Barrier::new(8));
        let (sender, receiver) = mpsc::channel();
        let mut handles = Vec::new();
        for _ in 0..8 {
            let path = path.clone();
            let barrier = barrier.clone();
            let sender = sender.clone();
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                sender.send(acquire_lock(&path).unwrap()).unwrap();
            }));
        }
        drop(sender);
        let outcomes: Vec<LockOutcome> = receiver.iter().collect();
        for handle in handles {
            handle.join().unwrap();
        }
        let winners = outcomes
            .iter()
            .filter(|outcome| matches!(outcome, LockOutcome::Acquired(_)))
            .count();
        assert_eq!(winners, 1);
    }

    #[test]
    fn acquire_forces_lock_file_to_0600() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("enya-control.lock");
        std::fs::write(&path, "").unwrap();
        std::fs::set_permissions(&path, Permissions::from_mode(0o644)).unwrap();
        assert_eq!(mode_of(&path), 0o644);
        let _guard = match acquire_lock(&path).unwrap() {
            LockOutcome::Acquired(guard) => guard,
            other => panic!("expected lock, got {other:?}"),
        };
        assert_eq!(mode_of(&path), 0o600);
    }

    #[test]
    fn parse_proc_stat_uses_last_paren() {
        let line = "123 (a ) b) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 4242";
        assert_eq!(parse_proc_stat(line), Some(4242));
    }

    #[test]
    fn process_start_time_of_self_is_some() {
        assert!(process_start_time(process::id()).is_some());
    }

    #[test]
    fn lock_path_is_next_to_socket() {
        let paths = SocketPaths::from_socket(PathBuf::from("/tmp/enya.sock"));
        assert_eq!(paths.lock, PathBuf::from("/tmp/enya-control.lock"));
    }

    #[test]
    fn ensure_parent_creates_private_dir() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("a").join("b").join("enya.sock");
        let paths = SocketPaths::from_socket(socket);
        paths.ensure_parent().unwrap();
        assert!(dir.path().join("a").join("b").is_dir());
        assert_eq!(mode_of(&dir.path().join("a").join("b")), 0o700);
    }

    #[test]
    fn ensure_parent_leaves_existing_dir_mode() {
        let dir = tempfile::tempdir().unwrap();
        let existing = dir.path().join("a");
        std::fs::create_dir(&existing).unwrap();
        std::fs::set_permissions(&existing, Permissions::from_mode(0o755)).unwrap();
        let paths = SocketPaths::from_socket(existing.join("enya.sock"));
        paths.ensure_parent().unwrap();
        assert_eq!(mode_of(&existing), 0o755);
    }

    #[test]
    fn remove_socket_ignores_missing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing.sock");
        assert!(remove_socket(&path).is_ok());
    }

    #[test]
    fn remove_socket_removes_an_actual_socket() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("enya.sock");
        let listener = UnixListener::bind(&path).unwrap();
        drop(listener);
        assert!(remove_socket(&path).is_ok());
        assert!(!path.exists());
    }

    #[test]
    fn remove_socket_refuses_a_regular_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("enya.sock");
        std::fs::write(&path, "data").unwrap();
        assert!(matches!(
            remove_socket(&path),
            Err(LifecycleError::NotSocket(_))
        ));
        assert!(path.exists());
    }
}
