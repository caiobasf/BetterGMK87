//! Instala e remove os hooks do Claude Code em `~/.claude/settings.json`.
//!
//! Só mexe nas entradas cujo comando chama `gmk87-claude... event`; o resto do arquivo é
//! preservado (inclusive a ordem das chaves). Antes de gravar, guarda uma cópia em
//! `settings.json.gmk87-backup`.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::claude::ClaudeState;

/// O que identifica um hook nosso dentro do comando.
const MARKER: &str = "gmk87-claude";

/// (evento do Claude Code, matcher, estado enviado).
pub const HOOKS: &[(&str, Option<&str>, ClaudeState)] = &[
    ("UserPromptSubmit", None, ClaudeState::Working),
    ("PreToolUse", Some("*"), ClaudeState::Working),
    // Volta de "esperando" depois que a permissão é aprovada e a ferramenta roda.
    ("PostToolUse", Some("*"), ClaudeState::Working),
    (
        "Notification",
        Some("permission_prompt"),
        ClaudeState::Waiting,
    ),
    // O Esc não dispara Stop; ~60 s parado sem digitar dispara este.
    ("Notification", Some("idle_prompt"), ClaudeState::Idle),
    ("Stop", None, ClaudeState::Idle),
    ("SessionEnd", None, ClaudeState::Idle),
];

pub fn settings_path() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|home| PathBuf::from(home).join(".claude").join("settings.json"))
}

/// Comando que o hook roda. Barras normais funcionam no Git Bash, no PowerShell e no cmd;
/// sem espaços dispensa aspas (que o PowerShell não aceitaria antes dos argumentos).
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
        .is_some_and(|c| c.contains(MARKER) && c.contains(" event "))
}

/// Situação atual dos hooks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Nenhum hook nosso.
    Missing,
    /// Todos os hooks, apontando para este executável.
    Installed,
    /// Há hooks nossos, mas faltam alguns ou apontam para outro executável.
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

/// Tira todos os hooks nossos. Grupos e eventos que ficarem vazios somem.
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

/// Remove os antigos e adiciona os hooks apontando para `exe`.
pub fn install(settings: &mut Value, exe: &Path) -> io::Result<()> {
    remove(settings);
    let root = settings
        .as_object_mut()
        .ok_or_else(|| io::Error::other(crate::i18n::t("settings.json não é um objeto JSON")))?;
    let events = root
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(|| {
            io::Error::other(crate::i18n::t("\"hooks\" em settings.json não é um objeto"))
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
                io::Error::other(crate::tr!("hooks.{event} não é uma lista", event = event))
            })?
            .push(Value::Object(group));
    }
    Ok(())
}

/// Lê o settings.json (objeto vazio se não existir).
pub fn read(path: &Path) -> io::Result<Value> {
    match std::fs::read_to_string(path) {
        Ok(text) if text.trim().is_empty() => Ok(Value::Object(Map::new())),
        Ok(text) => serde_json::from_str(&text).map_err(|e| {
            io::Error::other(crate::tr!(
                "{path} não é um JSON válido ({error}); nada foi alterado",
                path = path.display(),
                error = e
            ))
        }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Value::Object(Map::new())),
        Err(e) => Err(e),
    }
}

/// Grava com cópia de segurança do arquivo anterior.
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
        PathBuf::from(r"C:\Apps\gmk87\gmk87-claude.exe")
    }

    #[test]
    fn command_uses_forward_slashes_and_quotes_only_with_spaces() {
        assert_eq!(
            command_for(&exe(), ClaudeState::Waiting),
            "C:/Apps/gmk87/gmk87-claude.exe event waiting"
        );
        assert_eq!(
            command_for(
                Path::new(r"C:\Program Files\gmk87-claude.exe"),
                ClaudeState::Idle
            ),
            "\"C:/Program Files/gmk87-claude.exe\" event idle"
        );
    }

    #[test]
    fn install_keeps_other_settings_and_other_hooks() {
        let mut s = json!({
            "model": "opus",
            "hooks": {
                "Stop": [{"hooks": [{"type": "command", "command": "say pronto"}]}]
            },
            "statusLine": {"type": "command", "command": "x"}
        });
        assert_eq!(status(&s, &exe()), Status::Missing);
        install(&mut s, &exe()).unwrap();
        assert_eq!(status(&s, &exe()), Status::Installed);

        // Chaves na ordem original.
        let keys: Vec<&String> = s.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["model", "hooks", "statusLine"]);
        // O hook do usuário continua lá, antes do nosso.
        let stop = s["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 2);
        assert_eq!(stop[0]["hooks"][0]["command"], "say pronto");
        assert_eq!(stop[1]["hooks"][0]["async"], true);
        let notif = s["hooks"]["Notification"].as_array().unwrap();
        assert_eq!(notif[0]["matcher"], "permission_prompt");
        assert_eq!(
            notif[0]["hooks"][0]["command"],
            "C:/Apps/gmk87/gmk87-claude.exe event waiting"
        );

        // Instalar de novo não duplica.
        install(&mut s, &exe()).unwrap();
        assert_eq!(handlers(&s).filter(|h| is_ours(h)).count(), HOOKS.len());

        // Outro caminho: desatualizado até reinstalar.
        assert_eq!(
            status(&s, Path::new(r"D:\outro\gmk87-claude.exe")),
            Status::Outdated
        );

        remove(&mut s);
        assert_eq!(status(&s, &exe()), Status::Missing);
        assert_eq!(
            s,
            json!({
                "model": "opus",
                "hooks": {"Stop": [{"hooks": [{"type": "command", "command": "say pronto"}]}]},
                "statusLine": {"type": "command", "command": "x"}
            })
        );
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
        std::fs::write(&path, "{ quebrado").unwrap();
        assert!(read(&path).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
