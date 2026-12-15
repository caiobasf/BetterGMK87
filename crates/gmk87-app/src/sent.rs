//! Cópia do que foi enviado por último ao teclado, em `%APPDATA%\gmk87-claude\sent`.
//!
//! O teclado não deixa ler as imagens de volta e todo envio regrava tudo. Daqui vêm os
//! quadros já convertidos (PNG 240×135) para refazer só uma parte (a tela de status), para
//! reabrir a lista no editor e para saber onde cada tela começa na memória do teclado.

use std::io;
use std::path::{Path, PathBuf};

use gmk87_proto::Animation;
use serde::{Deserialize, Serialize};

use crate::screens::{Layout, ScreenKind, ScreenMeta};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Meta {
    /// Quando foi enviado (texto local, só para o usuário ver).
    sent_at: String,
    screens: Vec<ScreenMeta>,
}

/// Uma tela com os quadros.
#[derive(Debug, Clone)]
pub struct Screen {
    pub name: String,
    pub kind: ScreenKind,
    pub animation: Animation,
    pub delay_ms: u16,
}

impl Screen {
    pub fn meta(&self) -> ScreenMeta {
        ScreenMeta {
            name: self.name.clone(),
            kind: self.kind,
            frames: self.animation.len() as u8,
            delay_ms: self.delay_ms,
        }
    }
}

pub fn layout_of(screens: &[Screen]) -> Layout {
    Layout {
        screens: screens.iter().map(Screen::meta).collect(),
    }
}

/// O que está no teclado, segundo o último envio feito por este app.
#[derive(Debug, Clone)]
pub struct Sent {
    pub screens: Vec<Screen>,
    pub sent_at: String,
}

pub fn dir(simulated: bool) -> PathBuf {
    // O simulador não pode trocar o registro do teclado de verdade.
    crate::claude::app_dir().join(if simulated { "sent-sim" } else { "sent" })
}

fn frame_path(dir: &Path, screen: usize, i: usize) -> PathBuf {
    dir.join(format!("tela{screen:02}_{i:02}.png"))
}

fn read_meta(dir: &Path) -> Option<Meta> {
    serde_json::from_str(&std::fs::read_to_string(dir.join("meta.json")).ok()?).ok()
}

impl Sent {
    /// Grava em `dir`, trocando o conteúdo anterior. Primeiro grava numa pasta ao lado e só
    /// então troca, para nunca deixar um registro pela metade.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        let tmp = dir.with_extension("tmp");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp)?;
        for (n, screen) in self.screens.iter().enumerate() {
            for (i, frame) in screen.animation.frames().iter().enumerate() {
                frame
                    .save(frame_path(&tmp, n, i))
                    .map_err(io::Error::other)?;
            }
        }
        let meta = Meta {
            sent_at: self.sent_at.clone(),
            screens: layout_of(&self.screens).screens,
        };
        std::fs::write(
            tmp.join("meta.json"),
            serde_json::to_string_pretty(&meta).map_err(io::Error::other)?,
        )?;
        let _ = std::fs::remove_dir_all(dir);
        std::fs::rename(&tmp, dir)
    }

    /// Lê o registro; `None` se não houver (nada enviado por este app ainda) ou estiver
    /// incompleto.
    pub fn load(dir: &Path) -> Option<Self> {
        let meta = read_meta(dir)?;
        let screens = meta
            .screens
            .into_iter()
            .enumerate()
            .map(|(n, m)| {
                let frames = (0..usize::from(m.frames))
                    .map(|i| {
                        image::open(frame_path(dir, n, i))
                            .ok()
                            .map(|f| f.into_rgb8())
                    })
                    .collect::<Option<Vec<_>>>()?;
                let delays = vec![u32::from(m.delay_ms); frames.len()];
                Some(Screen {
                    animation: Animation::from_frames(frames, delays).ok()?,
                    name: m.name,
                    kind: m.kind,
                    delay_ms: m.delay_ms,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        (!screens.is_empty()).then_some(Self {
            screens,
            sent_at: meta.sent_at,
        })
    }

    /// Só a lista de telas, sem carregar imagens.
    pub fn layout(dir: &Path) -> Option<Layout> {
        let screens = read_meta(dir)?.screens;
        (!screens.is_empty()).then_some(Layout { screens })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let dir = std::env::temp_dir().join(format!("gmk87-sent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(Sent::load(&dir).is_none());

        let red = Animation::solid([200, 10, 10]);
        let blue = Animation::solid([10, 10, 200]);
        let both = Animation::from_frames(
            vec![red.frames()[0].clone(), blue.frames()[0].clone()],
            vec![90, 90],
        )
        .unwrap();
        let screen = |name: &str, kind, animation: &Animation| Screen {
            name: name.into(),
            kind,
            animation: animation.clone(),
            delay_ms: 90,
        };
        let sent = Sent {
            screens: vec![
                screen("duas cores", ScreenKind::Image, &both),
                screen("azul", ScreenKind::Image, &blue),
                screen("status", ScreenKind::Status, &red),
            ],
            sent_at: "08/12 14:00".into(),
        };
        sent.save(&dir).unwrap();
        let back = Sent::load(&dir).unwrap();
        assert_eq!(layout_of(&back.screens), layout_of(&sent.screens));
        assert_eq!(Sent::layout(&dir), Some(layout_of(&sent.screens)));
        assert_eq!(back.screens[0].animation.frames(), both.frames());
        assert_eq!(back.screens[2].animation.frames(), red.frames());

        // Gravar de novo troca tudo (sem quadros velhos sobrando).
        Sent {
            screens: vec![screen("azul", ScreenKind::Image, &blue)],
            ..sent
        }
        .save(&dir)
        .unwrap();
        assert!(!frame_path(&dir, 0, 1).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
