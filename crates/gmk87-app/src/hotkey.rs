//! Atalhos globais (funcionam com o app em segundo plano).
//!
//! Uma thread registra as combinações com `RegisterHotKey` e fica no laço de mensagens dela.
//! Trocar a lista manda os atalhos novos por um canal e acorda a thread com `WM_APP`.

use std::sync::mpsc;
use std::time::Duration;

use crate::shortcuts::{Action, Shortcut};

/// Resultado do registro de cada atalho, na ordem da lista.
pub type Registered = Vec<Result<(), String>>;

type Update = (Vec<Shortcut>, mpsc::Sender<Registered>);

pub struct Hotkeys {
    tx: mpsc::Sender<Update>,
    thread_id: u32,
}

impl Hotkeys {
    /// Inicia a thread, ainda sem atalhos.
    #[cfg(windows)]
    pub fn start(on_press: impl Fn(Action) + Send + 'static) -> Result<Self, String> {
        use windows_sys::Win32::System::Threading::GetCurrentThreadId;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetMessageW, PeekMessageW, MSG, PM_NOREMOVE, WM_APP, WM_HOTKEY,
        };

        let (tx, rx) = mpsc::channel::<Update>();
        let (id_tx, id_rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("gmk87-atalhos".into())
            .spawn(move || {
                let mut msg: MSG = unsafe { std::mem::zeroed() };
                // Cria a fila de mensagens antes de contar o id, para nenhum aviso se perder.
                unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE) };
                let _ = id_tx.send(unsafe { GetCurrentThreadId() });

                let mut active: Vec<Shortcut> = Vec::new();
                while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
                    if msg.message == WM_APP {
                        while let Ok((list, reply)) = rx.try_recv() {
                            let _ = reply.send(replace(&active, &list));
                            active = list;
                        }
                    } else if msg.message == WM_HOTKEY {
                        if let Some(s) = active.get(msg.wParam) {
                            on_press(s.action);
                        }
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        let thread_id = id_rx.recv().map_err(|e| e.to_string())?;
        Ok(Self { tx, thread_id })
    }

    #[cfg(not(windows))]
    pub fn start(_on_press: impl Fn(Action) + Send + 'static) -> Result<Self, String> {
        Err("atalhos globais só no Windows".into())
    }

    /// Troca todos os atalhos.
    pub fn set(&self, list: &[Shortcut]) -> Registered {
        let (tx, rx) = mpsc::channel();
        let sent = self.tx.send((list.to_vec(), tx)).is_ok() && wake(self.thread_id);
        sent.then(|| rx.recv_timeout(Duration::from_secs(2)).ok())
            .flatten()
            .unwrap_or_else(|| vec![Err("os atalhos não responderam".into()); list.len()])
    }
}

#[cfg(windows)]
fn wake(thread_id: u32) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};
    unsafe { PostThreadMessageW(thread_id, WM_APP, 0, 0) != 0 }
}

#[cfg(not(windows))]
fn wake(_thread_id: u32) -> bool {
    false
}

/// Solta os atalhos antigos e registra os novos. Precisa rodar na thread das mensagens.
#[cfg(windows)]
fn replace(old: &[Shortcut], new: &[Shortcut]) -> Registered {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
    };
    for id in 0..old.len() {
        unsafe { UnregisterHotKey(std::ptr::null_mut(), id as i32) };
    }
    new.iter()
        .enumerate()
        .map(|(id, s)| {
            if let Some(problem) = s.problem() {
                return Err(problem.to_string());
            }
            let mut mods = MOD_NOREPEAT;
            for (on, flag) in [
                (s.ctrl, MOD_CONTROL),
                (s.alt, MOD_ALT),
                (s.shift, MOD_SHIFT),
            ] {
                if on {
                    mods |= flag;
                }
            }
            let key = s.virtual_key().unwrap_or(0);
            let ok = unsafe { RegisterHotKey(std::ptr::null_mut(), id as i32, mods, key) } != 0;
            ok.then_some(())
                .ok_or_else(|| format!("{} já está em uso", s.label()))
        })
        .collect()
}
