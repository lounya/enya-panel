use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use tokio::time::{Instant, sleep};

use crate::client::Client;
use crate::error::ClientError;

pub const SPAWN_TIMEOUT: Duration = Duration::from_secs(5);
pub const SPAWN_POLL: Duration = Duration::from_millis(50);

pub fn resolve_daemon_path(explicit: Option<&Path>) -> PathBuf {
    if let Some(path) = explicit {
        return path.to_path_buf();
    }
    if let Some(path) = std::env::var("ENYA_DAEMON_PATH")
        .ok()
        .filter(|value| !value.is_empty())
    {
        return PathBuf::from(path);
    }
    if let Ok(current) = std::env::current_exe()
        && let Some(parent) = current.parent()
    {
        let sibling = parent.join("enya-daemon");
        if sibling.exists() {
            return sibling;
        }
    }
    PathBuf::from("enya-daemon")
}

pub async fn connect_or_spawn(socket_path: &Path) -> Result<Client, ClientError> {
    connect_or_spawn_with_daemon(socket_path, None).await
}

pub async fn connect_or_spawn_with_daemon(
    socket_path: &Path,
    daemon_path: Option<&Path>,
) -> Result<Client, ClientError> {
    match Client::connect(socket_path).await {
        Ok(client) => return Ok(client),
        Err(ClientError::Unavailable(_)) => {}
        Err(error) => return Err(error),
    }
    let daemon = resolve_daemon_path(daemon_path);
    spawn_detached(&daemon, socket_path)?;
    let deadline = Instant::now() + SPAWN_TIMEOUT;
    loop {
        match Client::connect(socket_path).await {
            Ok(client) => return Ok(client),
            Err(ClientError::Unavailable(_)) if Instant::now() < deadline => {
                sleep(SPAWN_POLL).await;
            }
            Err(ClientError::Unavailable(_)) => return Err(ClientError::Timeout),
            Err(error) => return Err(error),
        }
    }
}

fn spawn_detached(daemon: &Path, socket: &Path) -> Result<(), ClientError> {
    let mut child = Command::new(daemon)
        .arg("--socket-path")
        .arg(socket)
        .env("ENYA_SOCKET_PATH", socket)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| ClientError::Spawn(format!("{}: {error}", daemon.display())))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn spawn_passes_socket_argument_and_env() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("args.txt");
        let script = dir.path().join("fake-daemon.sh");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\n{{ printf '%s\\n' \"$@\"; printf 'ENV=%s\\n' \"$ENYA_SOCKET_PATH\"; }} > '{}'\n",
                out.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let socket = dir.path().join("enya.sock");
        spawn_detached(&script, &socket).unwrap();
        let expected = format!(
            "--socket-path\n{}\nENV={}\n",
            socket.display(),
            socket.display()
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        let written = loop {
            if let Ok(written) = std::fs::read_to_string(&out)
                && written == expected
            {
                break written;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the fake daemon did not write its full argument list"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        let lines: Vec<&str> = written.lines().collect();
        assert_eq!(lines[0], "--socket-path");
        assert_eq!(lines[1], socket.to_str().unwrap());
        assert_eq!(lines[2], format!("ENV={}", socket.display()));
    }
}
