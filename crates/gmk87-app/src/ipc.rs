//! Named pipe `\\.\pipe\BetterGMK87-<user>` between the hooks and the running app: one JSON
//! message per connection. It is also the single-instance lock.

use std::io::{self, Write};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::claude::ClaudeState;

/// Abuse guard; real messages are tiny.
const MAX_MESSAGE: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
pub enum Message {
    /// `hook` is the event that produced the state, for the log only.
    Event {
        state: ClaudeState,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hook: Option<String>,
    },
    /// Another instance asked to show the window.
    Show,
    Usage {
        usage: crate::status::Usage,
    },
}

/// `GMK87_PIPE` overrides the name, so a test app does not take the real app's pipe.
pub fn pipe_name() -> String {
    if let Ok(name) = std::env::var("GMK87_PIPE") {
        let name: String = name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if !name.is_empty() {
            return format!(r"\\.\pipe\{name}");
        }
    }
    let user = std::env::var("USERNAME").unwrap_or_else(|_| "user".into());
    let user: String = user
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!(r"\\.\pipe\BetterGMK87-{user}")
}

/// Whether version 0.1.0 or earlier is running: it listens on another pipe, and two apps would
/// fight for the keyboard.
pub fn old_version_running() -> bool {
    if std::env::var_os("GMK87_PIPE").is_some() {
        return false;
    }
    let old = pipe_name().replace("BetterGMK87-", "gmk87-claude-");
    match std::fs::OpenOptions::new().write(true).open(old) {
        Ok(_) => true,
        Err(e) => e.raw_os_error() == Some(231),
    }
}

pub fn parse(bytes: &[u8]) -> Result<Message, String> {
    serde_json::from_slice(bytes).map_err(|e| e.to_string())
}

/// Sends a message. `Ok(false)` if no app is listening.
pub fn send(message: &Message, wait: Duration) -> io::Result<bool> {
    let body = serde_json::to_vec(message).map_err(io::Error::other)?;
    let deadline = Instant::now() + wait;
    loop {
        match std::fs::OpenOptions::new().write(true).open(pipe_name()) {
            Ok(mut pipe) => {
                pipe.write_all(&body)?;
                return Ok(true);
            }
            // 2 = does not exist; 231 = busy (another hook is writing right now).
            Err(e) if e.raw_os_error() == Some(231) && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound || e.raw_os_error() == Some(2) => {
                return Ok(false)
            }
            Err(e) => return Err(e),
        }
    }
}

/// Under `GMK87_PIPE`, a name of its own: a test app does not hold back the installer.
#[cfg(windows)]
fn running_name() -> Vec<u16> {
    let name = match std::env::var("GMK87_PIPE") {
        Ok(test) => format!("{test}-running"),
        Err(_) => "BetterGMK87-running".into(),
    };
    name.encode_utf16().chain(Some(0)).collect()
}

/// Whether the app is running, also a version from before the mutex (up to 0.2.0).
#[cfg(windows)]
pub fn app_is_open() -> bool {
    const SYNCHRONIZE: u32 = 0x0010_0000;
    let name = running_name();
    // SAFETY: the name is zero-terminated, and the handle is closed right away.
    let marked = unsafe {
        let handle =
            windows_sys::Win32::System::Threading::OpenMutexW(SYNCHRONIZE, 0, name.as_ptr());
        !handle.is_null() && {
            windows_sys::Win32::Foundation::CloseHandle(handle);
            true
        }
    };
    let listening = || match std::fs::OpenOptions::new().write(true).open(pipe_name()) {
        Ok(_) => true,
        Err(e) => e.raw_os_error() == Some(231),
    };
    marked || listening() || old_version_running()
}

#[cfg(not(windows))]
pub fn app_is_open() -> bool {
    false
}

/// The installer and the uninstaller wait while this mutex exists (`AppMutex` in
/// `installer/BetterGMK87.iss`): closing the app by force could interrupt a firmware flash.
#[cfg(windows)]
pub fn mark_running() {
    let name = running_name();
    // SAFETY: the name is zero-terminated. The handle is left open on purpose: Windows closes it
    // with the process.
    let handle = unsafe {
        windows_sys::Win32::System::Threading::CreateMutexW(std::ptr::null(), 0, name.as_ptr())
    };
    if handle.is_null() {
        tracing::warn!(error = %io::Error::last_os_error(), "the installer will not see the app open");
    }
}

#[cfg(not(windows))]
pub fn mark_running() {}

pub enum Server {
    /// This process owns the pipe; the callback runs on the pipe thread.
    Started,
    AlreadyRunning,
}

#[cfg(windows)]
pub fn start_server(on_message: impl Fn(Message) + Send + 'static) -> io::Result<Server> {
    use windows_sys::Win32::Foundation::{
        GetLastError, ERROR_ACCESS_DENIED, ERROR_BROKEN_PIPE, ERROR_MORE_DATA, ERROR_NO_DATA,
        ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        ReadFile, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND,
    };
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
    };

    struct Handle(windows_sys::Win32::Foundation::HANDLE);
    // The handle is only used by the server thread once created.
    unsafe impl Send for Handle {}

    let name: Vec<u16> = pipe_name().encode_utf16().chain(Some(0)).collect();
    // SAFETY: name is zero-terminated; null attributes = default DACL (user and admins only).
    let handle = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            0,
            MAX_MESSAGE as u32,
            0,
            std::ptr::null(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        // SAFETY: reads the error from the call above, on the same thread.
        let err = unsafe { GetLastError() };
        // Another process owns the single instance: "access denied" or "busy".
        if err == ERROR_ACCESS_DENIED || err == ERROR_PIPE_BUSY {
            return Ok(Server::AlreadyRunning);
        }
        return Err(io::Error::from_raw_os_error(err as i32));
    }
    let handle = Handle(handle);

    std::thread::Builder::new()
        .name("gmk87-pipe".into())
        .spawn(move || {
            let handle = handle;
            let h = handle.0;
            let mut buf = vec![0u8; 4096];
            loop {
                // SAFETY: `h` is a valid pipe created above, used only by this thread.
                let connected = unsafe { ConnectNamedPipe(h, std::ptr::null_mut()) } != 0 || {
                    // SAFETY: error from the call above.
                    let err = unsafe { GetLastError() };
                    // NO_DATA: the client already wrote and closed; its data is still readable.
                    err == ERROR_PIPE_CONNECTED || err == ERROR_NO_DATA || {
                        tracing::warn!(err, "failed to accept a connection on the pipe");
                        false
                    }
                };
                if !connected {
                    // SAFETY: releases the instance for the next attempt.
                    unsafe { DisconnectNamedPipe(h) };
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                }
                let mut message = Vec::new();
                loop {
                    let mut read = 0u32;
                    // SAFETY: valid buffer of the stated size.
                    let ok = unsafe {
                        ReadFile(
                            h,
                            buf.as_mut_ptr(),
                            buf.len() as u32,
                            &mut read,
                            std::ptr::null_mut(),
                        )
                    } != 0;
                    message.extend_from_slice(&buf[..read as usize]);
                    if message.len() > MAX_MESSAGE {
                        tracing::warn!("message too large on the pipe; dropped");
                        message.clear();
                        break;
                    }
                    if ok {
                        continue;
                    }
                    // SAFETY: error from the call above.
                    let err = unsafe { GetLastError() };
                    if err != ERROR_MORE_DATA {
                        if err != ERROR_BROKEN_PIPE {
                            tracing::warn!(err, "error reading the pipe");
                        }
                        break;
                    }
                }
                // SAFETY: disconnects the current client to accept the next one.
                unsafe { DisconnectNamedPipe(h) };
                if message.is_empty() {
                    continue;
                }
                match parse(&message) {
                    Ok(m) => on_message(m),
                    Err(e) => tracing::warn!(error = %e, "invalid message on the pipe"),
                }
            }
        })?;
    Ok(Server::Started)
}

#[cfg(not(windows))]
pub fn start_server(_on_message: impl Fn(Message) + Send + 'static) -> io::Result<Server> {
    Err(io::Error::other("named pipes only exist on Windows"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_round_trip() {
        let m = Message::Event {
            state: ClaudeState::Waiting,
            hook: Some("Notification".into()),
        };
        let text = serde_json::to_string(&m).unwrap();
        assert_eq!(
            text,
            r#"{"cmd":"event","state":"waiting","hook":"Notification"}"#
        );
        assert_eq!(parse(text.as_bytes()), Ok(m));
        assert_eq!(parse(br#"{"cmd":"show"}"#), Ok(Message::Show));
        assert!(parse(b"garbage").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn pipe_delivers_messages_and_blocks_second_server() {
        // Dedicated name so it does not collide with a running app.
        std::env::set_var("USERNAME", format!("test{}", std::process::id()));
        let (tx, rx) = std::sync::mpsc::channel();
        assert!(matches!(
            start_server(move |m| tx.send(m).unwrap()).unwrap(),
            Server::Started
        ));
        assert!(matches!(
            start_server(|_| {}).unwrap(),
            Server::AlreadyRunning
        ));
        for state in ClaudeState::ALL {
            let m = Message::Event { state, hook: None };
            assert!(send(&m, Duration::from_secs(2)).unwrap());
            assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), m);
        }

        // Several hooks at the same time: no message is lost.
        let senders: Vec<_> = (0..4)
            .map(|_| {
                std::thread::spawn(|| {
                    for _ in 0..25 {
                        let m = Message::Event {
                            state: ClaudeState::Working,
                            hook: Some("PreToolUse".into()),
                        };
                        assert!(send(&m, Duration::from_secs(5)).unwrap());
                    }
                })
            })
            .collect();
        for s in senders {
            s.join().unwrap();
        }
        for i in 0..100 {
            assert!(
                rx.recv_timeout(Duration::from_secs(2)).is_ok(),
                "message {i} is missing"
            );
        }
    }
}
