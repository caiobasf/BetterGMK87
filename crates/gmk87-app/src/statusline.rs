//! Status line do Claude Code (M6).
//!
//! `gmk87-claude statusline` é o comando da status line: lê o JSON do stdin, repassa os
//! números de uso para o app pelo pipe e imprime a linha que o Claude Code mostra. Se o
//! usuário já tinha uma status line, ela é guardada na instalação e continua rodando: este
//! comando passa o mesmo JSON para ela e imprime a saída dela.
//!
//! A instalação mexe só na chave `statusLine` de `~/.claude/settings.json` (com a mesma
//! cópia de segurança dos hooks).

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::{json, Value};

use crate::hooks;
use crate::ipc::{self, Message};
use crate::status::Usage;

/// Onde fica a status line que existia antes da nossa.
fn previous_path() -> PathBuf {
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
    /// Nenhuma status line.
    Missing,
    /// Existe uma status line de outra origem (a instalação a mantém, encadeada).
    Other,
    Installed,
    /// É a nossa, mas aponta para outro executável.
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

/// Põe a nossa status line. Devolve a que existia antes (para guardar), se não era nossa.
pub fn install(settings: &mut Value, exe: &Path) -> io::Result<Option<Value>> {
    let root = settings
        .as_object_mut()
        .ok_or_else(|| io::Error::other(crate::i18n::t("settings.json não é um objeto JSON")))?;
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

/// Tira a nossa e devolve a anterior (se houver) ao lugar.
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

/// Instala no arquivo do usuário, guardando a status line anterior.
pub fn install_file(exe: &Path) -> io::Result<()> {
    let path = hooks::settings_path()
        .ok_or_else(|| io::Error::other(crate::i18n::t("sem pasta do usuário")))?;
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
        .ok_or_else(|| io::Error::other(crate::i18n::t("sem pasta do usuário")))?;
    let mut settings = hooks::read(&path)?;
    let previous = load_previous();
    remove(&mut settings, previous);
    hooks::write(&path, &settings)?;
    let _ = std::fs::remove_file(previous_path());
    Ok(())
}

pub fn file_status(exe: &Path) -> io::Result<Status> {
    let path = hooks::settings_path()
        .ok_or_else(|| io::Error::other(crate::i18n::t("sem pasta do usuário")))?;
    Ok(status(&hooks::read(&path)?, exe))
}

fn load_previous() -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(previous_path()).ok()?).ok()
}

/// O comando da status line. Sempre sai com 0 (senão o Claude Code deixa a barra em branco).
pub fn run() -> i32 {
    let mut input = Vec::new();
    let _ = io::stdin().lock().take(4 << 20).read_to_end(&mut input);
    // Alguns shells (PowerShell com UTF-8) põem um BOM antes do texto.
    if input.starts_with(b"\xEF\xBB\xBF") {
        input.drain(..3);
    }
    let usage = serde_json::from_slice::<Value>(&input)
        .map(|v| Usage::from_statusline(&v))
        .unwrap_or_default();
    if !usage.is_empty() {
        // Só avisa se o app estiver aberto; a status line não pode demorar.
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

/// Roda a status line anterior com o mesmo JSON, no mesmo shell que o Claude Code usaria
/// (Git Bash se houver; senão PowerShell).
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
        let theirs = json!({"type": "command", "command": "~/.claude/minha.sh", "padding": 0});
        let mut s = json!({"model": "opus", "statusLine": theirs.clone()});
        assert_eq!(status(&s, &exe()), Status::Other);

        let previous = install(&mut s, &exe()).unwrap();
        assert_eq!(previous, Some(theirs.clone()));
        assert_eq!(status(&s, &exe()), Status::Installed);
        assert_eq!(
            s["statusLine"]["command"],
            "C:/Apps/gmk87/gmk87-claude.exe statusline"
        );
        // Reinstalar não perde a anterior (não devolve a nossa como "anterior").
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
        // Não mexe na status line de outro.
        let mut s = json!({"statusLine": {"type": "command", "command": "x"}});
        remove(&mut s, None);
        assert_eq!(s["statusLine"]["command"], "x");
    }
}
