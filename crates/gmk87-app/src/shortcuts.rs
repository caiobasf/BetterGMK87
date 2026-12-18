//! Atalhos configuráveis: qual combinação de teclas faz o quê com a tela.

use serde::{Deserialize, Serialize};

use crate::i18n::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Next,
    Previous,
    Clock,
    /// Tela gravada, a partir de 0.
    Screen(u8),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// `A`–`Z`, `0`–`9` ou `F1`–`F24`.
    pub key: String,
    pub action: Action,
}

impl Default for Shortcut {
    fn default() -> Self {
        Self {
            ctrl: true,
            alt: true,
            shift: false,
            key: "K".into(),
            action: Action::Next,
        }
    }
}

/// Teclas oferecidas na interface.
pub fn keys() -> Vec<String> {
    ('A'..='Z')
        .chain('0'..='9')
        .map(String::from)
        .chain((1..=24).map(|n| format!("F{n}")))
        .collect()
}

impl Shortcut {
    /// Código virtual do Windows da tecla.
    pub fn virtual_key(&self) -> Option<u32> {
        let mut chars = self.key.chars();
        match (chars.next()?, chars.as_str()) {
            (c @ ('A'..='Z' | '0'..='9'), "") => Some(c as u32),
            ('F', n) => {
                let n: u32 = n.parse().ok()?;
                // VK_F1 = 0x70.
                (1..=24).contains(&n).then_some(0x6F + n)
            }
            _ => None,
        }
    }

    /// Por que este atalho não pode ser usado, se for o caso. O Windows entrega a combinação
    /// só para este app, então uma letra sozinha deixaria de funcionar ao digitar.
    pub fn problem(&self) -> Option<&'static str> {
        if self.virtual_key().is_none() {
            return Some(t("tecla desconhecida"));
        }
        let function_key = self.key.len() > 1;
        (!function_key && !self.ctrl && !self.alt).then_some(t(
            "letras e números precisam de Ctrl ou Alt, senão param de digitar",
        ))
    }

    pub fn label(&self) -> String {
        let mut out = String::new();
        for (on, name) in [
            (self.ctrl, "Ctrl+"),
            (self.alt, "Alt+"),
            (self.shift, "Shift+"),
        ] {
            if on {
                out.push_str(name);
            }
        }
        out + &self.key
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_key(key: &str) -> Shortcut {
        Shortcut {
            key: key.into(),
            ..Default::default()
        }
    }

    #[test]
    fn keys_map_to_windows_codes() {
        assert!(keys().iter().all(|k| with_key(k).virtual_key().is_some()));
        assert_eq!(with_key("K").virtual_key(), Some(0x4B));
        assert_eq!(with_key("F").virtual_key(), Some(0x46));
        assert_eq!(with_key("F13").virtual_key(), Some(0x7C));
        assert_eq!(with_key("F25").virtual_key(), None);
        assert_eq!(with_key("").virtual_key(), None);
    }

    #[test]
    fn plain_letters_are_refused() {
        let mut s = with_key("K");
        assert_eq!(s.label(), "Ctrl+Alt+K");
        (s.ctrl, s.alt, s.shift) = (false, false, true);
        assert!(s.problem().is_some());
        s.key = "F9".into();
        assert_eq!(s.problem(), None);
        assert_eq!(s.label(), "Shift+F9");
    }
}
