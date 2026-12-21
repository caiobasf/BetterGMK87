//! Local channel between the hooks (`gmk87-claude.exe event ...`) and the running app.
//!
//! One named pipe per user (`\\.\pipe\gmk87-claude-<user>`). Each connection sends one
//! JSON message and closes. The pipe also guarantees a single instance: the first app that
//! creates it keeps it.

use std::io::{self, Write};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::claude::ClaudeState;

/// Largest accepted message (the JSON is small; this only prevents abuse).
const MAX_MESSAGE: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
pub enum Message {
    /// Claude Code state change. `hook` is the event that produced it, for the log only.
    Event {
        state: ClaudeState,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hook: Option<String>,
    },
    /// Another instance asked to show the window.
    Show,
    /// Usage numbers coming from the Claude Code status line.
    Usage { usage: crate::status::Usage },
}

/// Pipe name. `GMK87_PIPE` overrides the name (to test a simulated app without contending for
/// the pipe with the real app that the hooks launch).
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
    format!(r"\\.\pipe\gmk87-claude-{user}")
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

/// Result of trying to become the server.
pub enum Server {
    /// This process owns the pipe; messages arrive through the callback (on another thread).
    Started,
    /// Another instance of the app already exists.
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
    // SAFETY: name is zero-terminated; null security attributes = default DACL (only the
    // user themselves and administrators can write).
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
        // With the single instance already created by another process, Windows answers "access
        // denied" (FIRST_PIPE_INSTANCE) or "busy" (1-instance limit).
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
                    // CONNECTED: the client arrived first. NO_DATA: it arrived, wrote and
                    // already closed; what it wrote is still in the buffer to be read.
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
