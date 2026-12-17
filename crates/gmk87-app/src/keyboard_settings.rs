//! Luzes e teclas escolhidas pelo usuário. O firmware do projeto não as grava: o app guarda e aplica
//! de novo quando o teclado reconecta.

use gmk87_proto::lighting::{Lighting, Rgb, SideLight, LEDS};
use serde::{Deserialize, Serialize};

use crate::gradient::Gradient;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remap {
    pub layer: u8,
    pub position: u8,
    pub code: u16,
    /// Função que a tecla tinha, para restaurar.
    pub original: u16,
}

/// LED lateral, embaixo do Page Down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SideSettings {
    /// O usuário já escolheu aqui. Antes disso, o app não mexe nele.
    pub set: bool,
    pub mode: u8,
    pub brightness: u8,
    pub rainbow: bool,
    pub color: Rgb,
}

impl Default for SideSettings {
    fn default() -> Self {
        let mut s = Self {
            set: false,
            mode: 0,
            brightness: 0,
            rainbow: false,
            color: [0; 3],
        };
        s.set_light(&SideLight::default());
        s
    }
}

impl SideSettings {
    pub fn light(&self) -> SideLight {
        SideLight {
            mode: self.mode,
            brightness: self.brightness,
            rainbow: self.rainbow,
            color: self.color,
        }
    }

    pub fn set_light(&mut self, l: &SideLight) {
        (self.mode, self.brightness, self.rainbow, self.color) =
            (l.mode, l.brightness, l.rainbow, l.color);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyboardSettings {
    /// O usuário já escolheu luzes aqui. Antes disso, o app não mexe nelas.
    pub lights_set: bool,
    pub effect: u8,
    pub brightness: u8,
    pub speed: u8,
    pub rainbow: bool,
    pub color: Rgb,
    /// Cor de cada tecla, na ordem dos LEDs.
    key_colors: Vec<Rgb>,
    pub remaps: Vec<Remap>,
    /// Último degradê usado na pintura por tecla.
    pub gradient: Gradient,
    pub side: SideSettings,
}

impl Default for KeyboardSettings {
    fn default() -> Self {
        let mut s = Self {
            lights_set: false,
            effect: 0,
            brightness: 0,
            speed: 0,
            rainbow: false,
            color: [0; 3],
            key_colors: vec![[0, 160, 170]; LEDS],
            remaps: Vec::new(),
            gradient: Gradient::default(),
            side: SideSettings::default(),
        };
        s.set_lighting(&Lighting::default());
        s
    }
}

impl KeyboardSettings {
    pub fn lighting(&self) -> Lighting {
        Lighting {
            effect: self.effect,
            brightness: self.brightness,
            speed: self.speed,
            rainbow: self.rainbow,
            color: self.color,
        }
    }

    pub fn set_lighting(&mut self, l: &Lighting) {
        (self.effect, self.brightness, self.speed) = (l.effect, l.brightness, l.speed);
        (self.rainbow, self.color) = (l.rainbow, l.color);
    }

    pub fn key_colors(&self) -> [Rgb; LEDS] {
        std::array::from_fn(|i| self.key_colors.get(i).copied().unwrap_or_default())
    }

    /// Devolve se mudou.
    pub fn paint(&mut self, led: u8, color: Rgb) -> bool {
        self.key_colors.resize(LEDS, [0; 3]);
        std::mem::replace(&mut self.key_colors[usize::from(led)], color) != color
    }

    pub fn remap(&self, layer: u8, position: u8) -> Option<&Remap> {
        self.remaps
            .iter()
            .find(|r| (r.layer, r.position) == (layer, position))
    }

    /// Troca a função; `current` é a que a tecla tem agora. Voltar à original apaga a troca.
    pub fn set_key(&mut self, layer: u8, position: u8, code: u16, current: u16) {
        let original = self.remap(layer, position).map_or(current, |r| r.original);
        self.remaps
            .retain(|r| (r.layer, r.position) != (layer, position));
        if code != original {
            self.remaps.push(Remap {
                layer,
                position,
                code,
                original,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remap_keeps_the_first_original_and_forgets_when_restored() {
        let mut s = KeyboardSettings::default();
        s.set_key(0, 45, 0x29, 0x39);
        s.set_key(0, 45, 0xE0, 0x29);
        assert_eq!(s.remaps.len(), 1);
        assert_eq!(s.remap(0, 45).unwrap().original, 0x39);
        s.set_key(0, 45, 0x39, 0xE0);
        assert!(s.remaps.is_empty());
    }

    #[test]
    fn old_settings_files_still_open() {
        let s: KeyboardSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(s, KeyboardSettings::default());
        let s: KeyboardSettings = serde_json::from_str(r#"{"key_colors":[[1,2,3]]}"#).unwrap();
        assert_eq!(s.key_colors()[0], [1, 2, 3]);
        assert_eq!(s.key_colors()[84], [0; 3]);
    }
}
