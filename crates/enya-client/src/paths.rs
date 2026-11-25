use std::path::{Path, PathBuf};

pub fn resolve_socket_path(explicit: Option<&Path>) -> PathBuf {
    if let Some(path) = explicit {
        return path.to_path_buf();
    }
    if let Some(path) = non_empty_env("ENYA_SOCKET_PATH") {
        return PathBuf::from(path);
    }
    if let Some(dir) = non_empty_env("XDG_RUNTIME_DIR") {
        return PathBuf::from(dir).join("enya-control.sock");
    }
    let uid = current_uid();
    let run_user = PathBuf::from(format!("/run/user/{uid}"));
    if run_user.is_dir() && is_writable_dir(&run_user) {
        return run_user.join("enya-control.sock");
    }
    std::env::temp_dir()
        .join(format!("enya-control-{uid}"))
        .join("enya-control.sock")
}

pub fn lock_path_for(socket: &Path) -> PathBuf {
    socket
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .join("enya-control.lock")
}

pub fn current_uid() -> u32 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status
                .lines()
                .find(|line| line.starts_with("Uid:"))
                .and_then(|line| line.split_whitespace().nth(1))
                .and_then(|value| value.parse().ok())
        })
        .or_else(|| non_empty_env("UID").and_then(|value| value.parse().ok()))
        .unwrap_or(0)
}

pub fn is_writable_dir(dir: &Path) -> bool {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let probe = dir.join(format!(".enya-write-{}-{stamp}", std::process::id()));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn non_empty_env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_socket_path_wins() {
        let path = Path::new("/tmp/explicit.sock");
        assert_eq!(resolve_socket_path(Some(path)), path);
    }

    #[test]
    fn lock_lives_next_to_socket() {
        assert_eq!(
            lock_path_for(Path::new("/tmp/enya.sock")),
            PathBuf::from("/tmp/enya-control.lock")
        );
    }

    #[test]
    fn current_uid_matches_proc_status() {
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        let expected: u32 = status
            .lines()
            .find(|line| line.starts_with("Uid:"))
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(current_uid(), expected);
    }
}
