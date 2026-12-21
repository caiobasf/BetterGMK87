//! Claude Code status line (M6).
//!
//! `gmk87-claude statusline` is the status line command: it reads the JSON from stdin, forwards
//! the usage numbers to the app through the pipe and prints the line Claude Code displays. If
//! the user already had a status line, it is saved at install time and keeps running: this
//! command passes the same JSON to it and prints its output.
//!
//! Installation touches only the `statusLine` key of `~/.claude/settings.json` (with the same
//! backup as the hooks).

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::{json, Value};

use crate::hooks;
use crate::ipc::{self, Message};
use crate::status::Usage;

/// Where the status line that existed before ours is kept.
fn previous_path() -> PathBuf {
    crate::claude::app_dir().join("previous-statusline.json")
}

/// Name used before the English rename; still read (and removed with the new one).
fn legacy_previous_path() -> PathBuf {
    crate::claude::app_dir().join("statusline-anterior.json")
}

pub fn command_for(exe: &Path) -> String {
    let path = exe.display().to_string().replace('\\', "/");
    if path.contains(' ') {
        format!("\"{path}\" statusline")
    } else {
        format!("{path} statusline")
    }
}

fn is_ours(status_line: &Value) -> bool {
    status_line
        .get("command")
        .and_then(Value::as_str)
        .is_some_and(|c| c.contains("gmk87-claude") && c.trim_end().ends_with(" statusline"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// No status line.
    Missing,
    /// A status line from another source exists (installation keeps it, chained).
    Other,
    Installed,
    /// It is ours, but points to a different executable.
    Outdated,
}

pub fn status(settings: &Value, exe: &Path) -> Status {
    match settings.get("statusLine") {
        None | Some(Value::Null) => Status::Missing,
        Some(s) if !is_ours(s) => Status::Other,
        Some(s) if s.get("command").and_then(Value::as_str) == Some(&command_for(exe)) => {
            Status::Installed
        }
        Some(_) => Status::Outdated,
    }
}

/// Sets our status line. Returns the one that existed before (to be saved), if it wasn't ours.
pub fn install(settings: &mut Value, exe: &Path) -> io::Result<Option<Value>> {
    let root = settings
        .as_object_mut()
        .ok_or_else(|| io::Error::other(crate::i18n::t("settings.json is not a JSON object")))?;
    let previous = root
        .get("statusLine")
        .filter(|s| !s.is_null() && !is_ours(s))
        .cloned();
    root.insert(
        "statusLine".into(),
        json!({"type": "command", "command": command_for(exe)}),
    );
    Ok(previous)
}

/// Removes ours and puts the previous one (if any) back in place.
pub fn remove(settings: &mut Value, previous: Option<Value>) {
    let Some(root) = settings.as_object_mut() else {
        return;
    };
    if root.get("statusLine").is_some_and(is_ours) {
        match previous {
            Some(p) => {
                root.insert("statusLine".into(), p);
            }
            None => {
                root.remove("statusLine");
            }
        }
    }
}

/// Installs into the user's file, saving the previous status line.
pub fn install_file(exe: &Path) -> io::Result<()> {
    let path = hooks::settings_path()
        .ok_or_else(|| io::Error::other(crate::i18n::t("no user folder")))?;
    let mut settings = hooks::read(&path)?;
    if let Some(previous) = install(&mut settings, exe)? {
        let file = previous_path();
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(
            &file,
            serde_json::to_string_pretty(&previous).map_err(io::Error::other)?,
        )?;
    }
    hooks::write(&path, &settings)
}

pub fn remove_file() -> io::Result<()> {
    let path = hooks::settings_path()
        .ok_or_else(|| io::Error::other(crate::i18n::t("no user folder")))?;
    let mut settings = hooks::read(&path)?;
    let previous = load_previous();
    remove(&mut settings, previous);
    hooks::write(&path, &settings)?;
    let _ = std::fs::remove_file(previous_path());
    let _ = std::fs::remove_file(legacy_previous_path());
    Ok(())
}

pub fn file_status(exe: &Path) -> io::Result<Status> {
    let path = hooks::settings_path()
        .ok_or_else(|| io::Error::other(crate::i18n::t("no user folder")))?;
    Ok(status(&hooks::read(&path)?, exe))
}

fn load_previous() -> Option<Value> {
    let text = std::fs::read_to_string(previous_path())
        .or_else(|_| std::fs::read_to_string(legacy_previous_path()))
        .ok()?;
    serde_json::from_str(&text).ok()
}

/// The status line command. Always exits with 0 (otherwise Claude Code leaves the bar blank).
pub fn run() -> i32 {
    let mut input = Vec::new();
    let _ = io::stdin().lock().take(4 << 20).read_to_end(&mut input);
    // Some shells (PowerShell with UTF-8) put a BOM before the text.
    if input.starts_with(b"\xEF\xBB\xBF") {
        input.drain(..3);
    }
    let usage = serde_json::from_slice::<Value>(&input)
        .map(|v| Usage::from_statusline(&v))
        .unwrap_or_default();
    if !usage.is_empty() {
        // Only notifies if the app is open; the status line must not be slow.
        let _ = ipc::send(
            &Message::Usage {
                usage: usage.clone(),
            },
            Duration::from_millis(300),
        );
    }

    let previous =
        load_previous().and_then(|p| p.get("command").and_then(Value::as_str).map(str::to_string));
    let text = match previous {
        Some(cmd) => run_previous(&cmd, &input).unwrap_or_default(),
        None if usage.is_empty() => String::new(),
        None => format!("GMK87 · {}\n", usage.summary()),
    };
    let mut out = io::stdout().lock();
    let _ = out.write_all(text.as_bytes());
    let _ = out.flush();
    0
}

/// Runs the previous status line with the same JSON, in the same shell Claude Code would use
/// (Git Bash if available; otherwise PowerShell).
fn run_previous(cmd: &str, input: &[u8]) -> Option<String> {
    let mut command = match git_bash() {
        Some(bash) => {
            let mut c = Command::new(bash);
            c.arg("-c").arg(cmd);
            c
        }
        None => {
            let mut c = Command::new("powershell");
            c.args(["-NoProfile", "-Command", cmd]);
            c
        }
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input);
    }
    let output = child.wait_with_output().ok()?;
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn git_bash() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("CLAUDE_CODE_GIT_BASH_PATH") {
        return Some(PathBuf::from(p));
    }
    for base in ["ProgramFiles", "ProgramW6432", "LOCALAPPDATA"] {
        if let Some(dir) = std::env::var_os(base) {
            let dir = PathBuf::from(dir);
            for sub in ["Git/bin/bash.exe", "Programs/Git/bin/bash.exe"] {
                let p = dir.join(sub);
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exe() -> PathBuf {
        PathBuf::from(r"C:\Apps\gmk87\gmk87-claude.exe")
    }

    #[test]
    fn install_keeps_previous_and_remove_restores_it() {
        let theirs = json!({"type": "command", "command": "~/.claude/mine.sh", "padding": 0});
        let mut s = json!({"model": "opus", "statusLine": theirs.clone()});
        assert_eq!(status(&s, &exe()), Status::Other);

        let previous = install(&mut s, &exe()).unwrap();
        assert_eq!(previous, Some(theirs.clone()));
        assert_eq!(status(&s, &exe()), Status::Installed);
        assert_eq!(
            s["statusLine"]["command"],
            "C:/Apps/gmk87/gmk87-claude.exe statusline"
        );
        // Reinstalling does not lose the previous one (does not return ours as "previous").
        assert_eq!(install(&mut s, &exe()).unwrap(), None);
        assert_eq!(
            status(&s, Path::new(r"D:\x\gmk87-claude.exe")),
            Status::Outdated
        );

        remove(&mut s, previous);
        assert_eq!(s, json!({"model": "opus", "statusLine": theirs}));
    }

    #[test]
    fn remove_without_previous_drops_the_key() {
        let mut s = json!({"model": "opus"});
        assert_eq!(status(&s, &exe()), Status::Missing);
        install(&mut s, &exe()).unwrap();
        remove(&mut s, None);
        assert_eq!(s, json!({"model": "opus"}));
        // Leaves someone else's status line alone.
        let mut s = json!({"statusLine": {"type": "command", "command": "x"}});
        remove(&mut s, None);
        assert_eq!(s["statusLine"]["command"], "x");
    }
}
