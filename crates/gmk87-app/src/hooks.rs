//! Installs and removes the Claude Code hooks in `~/.claude/settings.json`, touching only our
//! own entries (commands calling `BetterGMK87.exe event`).

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::claude::ClaudeState;

/// Whether a command runs this app, under its current or its old name (`gmk87-claude.exe`, up to
/// 0.1.0). The extension keeps a folder called BetterGMK87 from matching.
pub fn runs_this_app(command: &str) -> bool {
    let command = command.to_ascii_lowercase();
    command.contains("bettergmk87.exe") || command.contains("gmk87-claude")
}

/// (Claude Code event, matcher, state sent).
pub const HOOKS: &[(&str, Option<&str>, ClaudeState)] = &[
    ("UserPromptSubmit", None, ClaudeState::Working),
    ("PreToolUse", Some("*"), ClaudeState::Working),
    // Leaves "waiting" once the permission is approved and the tool runs.
    ("PostToolUse", Some("*"), ClaudeState::Working),
    (
        "Notification",
        Some("permission_prompt"),
        ClaudeState::Waiting,
    ),
    // Esc does not fire Stop; ~60 s idle without typing fires this one.
    ("Notification", Some("idle_prompt"), ClaudeState::Idle),
    ("Stop", None, ClaudeState::Idle),
    ("SessionEnd", None, ClaudeState::Idle),
];

pub fn settings_path() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|home| PathBuf::from(home).join(".claude").join("settings.json"))
}

/// Forward slashes work in Git Bash, PowerShell and cmd; quoted only when the path has spaces.
pub fn command_for(exe: &Path, state: ClaudeState) -> String {
    let path = exe.display().to_string().replace('\\', "/");
    if path.contains(' ') {
        format!("\"{path}\" event {state}")
    } else {
        format!("{path} event {state}")
    }
}

pub fn path_has_spaces(exe: &Path) -> bool {
    exe.display().to_string().contains(' ')
}

fn is_ours(handler: &Value) -> bool {
    handler
        .get("command")
        .and_then(Value::as_str)
        .is_some_and(|c| runs_this_app(c) && c.contains(" event "))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Missing,
    Installed,
    /// Some hooks are missing or point to another executable.
    Outdated,
}

pub fn status(settings: &Value, exe: &Path) -> Status {
    let ours: Vec<&str> = handlers(settings)
        .filter(|h| is_ours(h))
        .filter_map(|h| h.get("command").and_then(Value::as_str))
        .collect();
    if ours.is_empty() {
        return Status::Missing;
    }
    let all_present = HOOKS
        .iter()
        .all(|&(_, _, state)| ours.contains(&command_for(exe, state).as_str()));
    if all_present && ours.len() == HOOKS.len() {
        Status::Installed
    } else {
        Status::Outdated
    }
}

/// Whether any of our hooks runs this very executable.
pub fn calls(settings: &Value, exe: &Path) -> bool {
    let exe = exe.display().to_string().replace('\\', "/").to_lowercase();
    handlers(settings)
        .filter(|h| is_ours(h))
        .filter_map(|h| h.get("command").and_then(Value::as_str))
        .any(|c| c.trim_start_matches('"').to_lowercase().starts_with(&exe))
}

fn handlers(settings: &Value) -> impl Iterator<Item = &Value> {
    settings
        .get("hooks")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|events| events.values())
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(|group| group.get("hooks").and_then(Value::as_array))
        .flatten()
}

/// Groups and events left empty are dropped.
pub fn remove(settings: &mut Value) {
    let Some(events) = settings.get_mut("hooks").and_then(Value::as_object_mut) else {
        return;
    };
    for groups in events.values_mut() {
        let Some(list) = groups.as_array_mut() else {
            continue;
        };
        for group in list.iter_mut() {
            if let Some(hs) = group.get_mut("hooks").and_then(Value::as_array_mut) {
                hs.retain(|h| !is_ours(h));
            }
        }
        list.retain(|group| {
            group
                .get("hooks")
                .and_then(Value::as_array)
                .is_none_or(|hs| !hs.is_empty())
        });
    }
    events.retain(|_, groups| groups.as_array().is_none_or(|l| !l.is_empty()));
    if events.is_empty() {
        if let Some(root) = settings.as_object_mut() {
            root.remove("hooks");
        }
    }
}

/// Replaces any previous copy of our hooks.
pub fn install(settings: &mut Value, exe: &Path) -> io::Result<()> {
    remove(settings);
    let root = settings
        .as_object_mut()
        .ok_or_else(|| io::Error::other(crate::i18n::t("settings.json is not a JSON object")))?;
    let events = root
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(|| {
            io::Error::other(crate::i18n::t("\"hooks\" in settings.json is not an object"))
        })?;
    for &(event, matcher, state) in HOOKS {
        let handler = json!({
            "type": "command",
            "command": command_for(exe, state),
            "async": true,
            "timeout": 5,
        });
        let mut group = Map::new();
        if let Some(m) = matcher {
            group.insert("matcher".into(), Value::String(m.into()));
        }
        group.insert("hooks".into(), Value::Array(vec![handler]));
        events
            .entry(event)
            .or_insert_with(|| Value::Array(Vec::new()))
            .as_array_mut()
            .ok_or_else(|| {
                io::Error::other(crate::tr!("hooks.{event} is not a list", event = event))
            })?
            .push(Value::Object(group));
    }
    Ok(())
}

/// A missing or empty file gives an empty object.
pub fn read(path: &Path) -> io::Result<Value> {
    match std::fs::read_to_string(path) {
        Ok(text) if text.trim().is_empty() => Ok(Value::Object(Map::new())),
        Ok(text) => serde_json::from_str(&text).map_err(|e| {
            io::Error::other(crate::tr!(
                "{path} is not valid JSON ({error}); nothing was changed",
                path = path.display(),
                error = e
            ))
        }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Value::Object(Map::new())),
        Err(e) => Err(e),
    }
}

/// Backs up the previous file to `.gmk87-backup`, then writes through a temp file.
pub fn write(path: &Path, settings: &Value) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if path.exists() {
        std::fs::copy(path, path.with_extension("json.gmk87-backup"))?;
    }
    let mut text = serde_json::to_string_pretty(settings).map_err(io::Error::other)?;
    text.push('\n');
    let tmp = path.with_extension("json.gmk87-tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exe() -> PathBuf {
        PathBuf::from(r"C:\Apps\gmk87\BetterGMK87.exe")
    }

    #[test]
    fn command_uses_forward_slashes_and_quotes_only_with_spaces() {
        assert_eq!(
            command_for(&exe(), ClaudeState::Waiting),
            "C:/Apps/gmk87/BetterGMK87.exe event waiting"
        );
        assert_eq!(
            command_for(
                Path::new(r"C:\Program Files\BetterGMK87.exe"),
                ClaudeState::Idle
            ),
            "\"C:/Program Files/BetterGMK87.exe\" event idle"
        );
    }

    #[test]
    fn install_keeps_other_settings_and_other_hooks() {
        let mut s = json!({
            "model": "opus",
            "hooks": {
                "Stop": [{"hooks": [{"type": "command", "command": "say done"}]}]
            },
            "statusLine": {"type": "command", "command": "x"}
        });
        assert_eq!(status(&s, &exe()), Status::Missing);
        install(&mut s, &exe()).unwrap();
        assert_eq!(status(&s, &exe()), Status::Installed);

        // Keys in the original order.
        let keys: Vec<&String> = s.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["model", "hooks", "statusLine"]);
        // The user's hook is still there, before ours.
        let stop = s["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 2);
        assert_eq!(stop[0]["hooks"][0]["command"], "say done");
        assert_eq!(stop[1]["hooks"][0]["async"], true);
        let notif = s["hooks"]["Notification"].as_array().unwrap();
        assert_eq!(notif[0]["matcher"], "permission_prompt");
        assert_eq!(
            notif[0]["hooks"][0]["command"],
            "C:/Apps/gmk87/BetterGMK87.exe event waiting"
        );

        // Installing again does not duplicate.
        install(&mut s, &exe()).unwrap();
        assert_eq!(handlers(&s).filter(|h| is_ours(h)).count(), HOOKS.len());

        // Different path: outdated until reinstalled.
        assert_eq!(
            status(&s, Path::new(r"D:\other\BetterGMK87.exe")),
            Status::Outdated
        );

        assert!(calls(&s, Path::new(r"c:\apps\GMK87\BetterGMK87.exe")));
        assert!(!calls(&s, Path::new(r"D:\other\BetterGMK87.exe")));

        remove(&mut s);
        assert_eq!(status(&s, &exe()), Status::Missing);
        assert_eq!(
            s,
            json!({
                "model": "opus",
                "hooks": {"Stop": [{"hooks": [{"type": "command", "command": "say done"}]}]},
                "statusLine": {"type": "command", "command": "x"}
            })
        );
    }

    #[test]
    fn hooks_from_the_old_executable_are_recognized_and_replaced() {
        let old = Path::new(r"C:\Apps\gmk87\gmk87-claude.exe");
        let mut s = json!({});
        install(&mut s, old).unwrap();
        assert_eq!(status(&s, &exe()), Status::Outdated);
        install(&mut s, &exe()).unwrap();
        assert_eq!(status(&s, &exe()), Status::Installed);
        assert!(!s.to_string().contains("gmk87-claude"));
        // Another program that only lives in a folder with the app's name.
        assert!(!runs_this_app("C:/src/BetterGMK87/notify.exe event done"));
    }

    #[test]
    fn remove_drops_empty_hooks_object() {
        let mut s = json!({});
        install(&mut s, &exe()).unwrap();
        remove(&mut s);
        assert_eq!(s, json!({}));
    }

    #[test]
    fn write_keeps_a_backup() {
        let dir = std::env::temp_dir().join(format!("gmk87-hooks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("settings.json");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "{\"a\": 1}").unwrap();
        let mut s = read(&path).unwrap();
        install(&mut s, &exe()).unwrap();
        write(&path, &s).unwrap();
        assert_eq!(
            std::fs::read_to_string(path.with_extension("json.gmk87-backup")).unwrap(),
            "{\"a\": 1}"
        );
        assert_eq!(status(&read(&path).unwrap(), &exe()), Status::Installed);
        std::fs::write(&path, "{ broken").unwrap();
        assert!(read(&path).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
