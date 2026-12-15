//! Canal local entre os hooks (`gmk87-claude.exe event ...`) e o app que está rodando.
//!
//! Um named pipe por usuário (`\\.\pipe\gmk87-claude-<usuário>`). Cada conexão manda uma
//! mensagem JSON e fecha. O pipe também garante uma instância só: o primeiro app que o cria
//! fica com ele.

use std::io::{self, Write};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::claude::ClaudeState;

/// Maior mensagem aceita (o JSON é pequeno; isto só evita abuso).
const MAX_MESSAGE: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
pub enum Message {
    /// Mudança de estado do Claude Code. `hook` é o evento que a gerou, só para o log.
    Event {
        state: ClaudeState,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hook: Option<String>,
    },
    /// Outra instância pediu para mostrar a janela.
    Show,
    /// Números de uso vindos da status line do Claude Code.
    Usage { usage: crate::status::Usage },
}

/// Nome do pipe. `GMK87_PIPE` troca o nome (para testar um app simulado sem disputar o pipe
/// com o app de verdade que os hooks abrem).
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
    let user = std::env::var("USERNAME").unwrap_or_else(|_| "usuario".into());
    let user: String = user
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!(r"\\.\pipe\gmk87-claude-{user}")
}

pub fn parse(bytes: &[u8]) -> Result<Message, String> {
    serde_json::from_slice(bytes).map_err(|e| e.to_string())
}

/// Manda uma mensagem. `Ok(false)` se nenhum app estiver ouvindo.
pub fn send(message: &Message, wait: Duration) -> io::Result<bool> {
    let body = serde_json::to_vec(message).map_err(io::Error::other)?;
    let deadline = Instant::now() + wait;
    loop {
        match std::fs::OpenOptions::new().write(true).open(pipe_name()) {
            Ok(mut pipe) => {
                pipe.write_all(&body)?;
                return Ok(true);
            }
            // 2 = não existe; 231 = ocupado (outro hook está escrevendo agora).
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

/// Resultado de tentar ser o servidor.
pub enum Server {
    /// Este processo é o dono do pipe; as mensagens chegam pelo callback (em outra thread).
    Started,
    /// Já existe outra instância do app.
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
    // O handle só é usado pela thread do servidor depois de criado.
    unsafe impl Send for Handle {}

    let name: Vec<u16> = pipe_name().encode_utf16().chain(Some(0)).collect();
    // SAFETY: nome terminado em zero; atributos de segurança nulos = DACL padrão (só o
    // próprio usuário e administradores escrevem).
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
        // SAFETY: lê o erro da chamada acima, na mesma thread.
        let err = unsafe { GetLastError() };
        // Com a instância única já criada por outro processo, o Windows responde "acesso
        // negado" (FIRST_PIPE_INSTANCE) ou "ocupado" (limite de 1 instância).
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
                // SAFETY: `h` é um pipe válido criado acima, usado só por esta thread.
                let connected = unsafe { ConnectNamedPipe(h, std::ptr::null_mut()) } != 0 || {
                    // SAFETY: erro da chamada acima.
                    let err = unsafe { GetLastError() };
                    // CONNECTED: o cliente chegou antes. NO_DATA: chegou, escreveu e já
                    // fechou; o que ele escreveu continua no buffer para ler.
                    err == ERROR_PIPE_CONNECTED || err == ERROR_NO_DATA || {
                        tracing::warn!(err, "falha ao aceitar conexão no pipe");
                        false
                    }
                };
                if !connected {
                    // SAFETY: libera a instância para a próxima tentativa.
                    unsafe { DisconnectNamedPipe(h) };
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                }
                let mut message = Vec::new();
                loop {
                    let mut read = 0u32;
                    // SAFETY: buffer válido com o tamanho informado.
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
                        tracing::warn!("mensagem grande demais no pipe; descartada");
                        message.clear();
                        break;
                    }
                    if ok {
                        continue;
                    }
                    // SAFETY: erro da chamada acima.
                    let err = unsafe { GetLastError() };
                    if err != ERROR_MORE_DATA {
                        if err != ERROR_BROKEN_PIPE {
                            tracing::warn!(err, "erro lendo o pipe");
                        }
                        break;
                    }
                }
                // SAFETY: desconecta o cliente atual para aceitar o próximo.
                unsafe { DisconnectNamedPipe(h) };
                if message.is_empty() {
                    continue;
                }
                match parse(&message) {
                    Ok(m) => on_message(m),
                    Err(e) => tracing::warn!(error = %e, "mensagem inválida no pipe"),
                }
            }
        })?;
    Ok(Server::Started)
}

#[cfg(not(windows))]
pub fn start_server(_on_message: impl Fn(Message) + Send + 'static) -> io::Result<Server> {
    Err(io::Error::other("named pipe só existe no Windows"))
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
        assert!(parse(b"lixo").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn pipe_delivers_messages_and_blocks_second_server() {
        // Nome próprio para não colidir com um app rodando.
        std::env::set_var("USERNAME", format!("teste{}", std::process::id()));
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

        // Vários hooks ao mesmo tempo: nenhuma mensagem se perde.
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
                "faltou a mensagem {i}"
            );
        }
    }
}
