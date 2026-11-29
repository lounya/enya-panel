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
    let db_path = std::env::var("ENYA_DB_PATH")
        .ok()
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    spawn_detached(&daemon, socket_path, db_path.as_deref())?;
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

fn spawn_detached(daemon: &Path, socket: &Path, db_path: Option<&Path>) -> Result<(), ClientError> {
    let mut command = Command::new(daemon);
    command
        .arg("--socket-path")
        .arg(socket)
        .env("ENYA_SOCKET_PATH", socket)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(db_path) = db_path {
        command.env("ENYA_DB_PATH", db_path);
    }
    let mut child = command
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
                "#!/bin/sh\n{{ printf '%s\\n' \"$@\"; printf 'ENV=%s\\n' \"$ENYA_SOCKET_PATH\"; printf 'ENV_DB=%s\\n' \"$ENYA_DB_PATH\"; }} > '{}'\n",
                out.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let socket = dir.path().join("enya.sock");
        spawn_detached(&script, &socket, Some(Path::new("/tmp/test.sqlite3"))).unwrap();
        let expected = format!(
            "--socket-path\n{}\nENV={}\nENV_DB=/tmp/test.sqlite3\n",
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
        assert_eq!(lines[3], "ENV_DB=/tmp/test.sqlite3");
    }
}
