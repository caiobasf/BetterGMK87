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

/// Uma animação guardada pelo usuário: o efeito e a configuração dele.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedLight {
    pub effect: u8,
    pub brightness: u8,
    pub speed: u8,
    pub rainbow: bool,
    pub color: Rgb,
    /// Só na cor por tecla: a cor de cada tecla.
    pub key_colors: Vec<Rgb>,
}

impl Default for SavedLight {
    fn default() -> Self {
        let l = Lighting::default();
        Self {
            effect: l.effect,
            brightness: l.brightness,
            speed: l.speed,
            rainbow: l.rainbow,
            color: l.color,
            key_colors: Vec::new(),
        }
    }
}

impl SavedLight {
    pub fn lighting(&self) -> Lighting {
        Lighting {
            effect: self.effect,
            brightness: self.brightness,
            speed: self.speed,
            rainbow: self.rainbow,
            color: self.color,
        }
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
    /// Animações guardadas; só a ativa vai para o teclado. Sem nenhuma, o teclado fica apagado.
    pub animations: Vec<SavedLight>,
    pub active: Option<usize>,
    /// A lista já foi montada (as configurações antigas viram a primeira animação).
    pub animations_ready: bool,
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
            animations: Vec::new(),
            active: None,
            animations_ready: false,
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

    /// Na primeira vez, as luzes de agora viram a primeira animação (se não estiverem apagadas).
    pub fn ensure_animations(&mut self) {
        if self.animations_ready {
            return;
        }
        self.animations_ready = true;
        if self.animations.is_empty() && self.effect != 0 {
            self.animations.push(self.snapshot());
            self.active = Some(0);
        }
    }

    /// As luzes de agora, como uma animação.
    fn snapshot(&self) -> SavedLight {
        SavedLight {
            effect: self.effect,
            brightness: self.brightness,
            speed: self.speed,
            rainbow: self.rainbow,
            color: self.color,
            key_colors: if self.effect == gmk87_proto::lighting::PER_KEY {
                self.key_colors()
                    .to_vec()
            } else {
                Vec::new()
            },
        }
    }

    /// Usa a animação `i` (ela vai para o teclado).
    pub fn select(&mut self, i: usize) {
        let Some(a) = self.animations.get(i).cloned() else {
            return;
        };
        self.active = Some(i);
        self.set_lighting(&a.lighting());
        if !a.key_colors.is_empty() {
            self.key_colors = a.key_colors;
            self.key_colors.resize(LEDS, [0; 3]);
        }
        self.lights_set = true;
    }

    /// Acrescenta uma animação com o efeito dado (com o brilho e a cor de agora) e passa a usá-la.
    pub fn add_animation(&mut self, effect: u8) {
        let mut a = self.snapshot();
        a.effect = effect;
        if a.brightness == 0 {
            a.brightness = gmk87_proto::lighting::MAX_BRIGHTNESS;
        }
        if effect == gmk87_proto::lighting::PER_KEY {
            a.key_colors = self.key_colors().to_vec();
        } else {
            a.key_colors.clear();
        }
        self.animations.push(a);
        self.select(self.animations.len() - 1);
    }

    /// Tira a animação `i`. Sem nenhuma, o teclado fica apagado.
    pub fn remove_animation(&mut self, i: usize) {
        if i >= self.animations.len() {
            return;
        }
        self.animations.remove(i);
        match self.active {
            _ if self.animations.is_empty() => {
                self.active = None;
                self.effect = 0;
                self.lights_set = true;
            }
            Some(a) if a == i => self.select(i.saturating_sub(1).min(self.animations.len() - 1)),
            Some(a) if a > i => self.active = Some(a - 1),
            _ => {}
        }
    }

    /// Guarda na animação ativa o que acabou de mudar nas luzes.
    pub fn sync_active(&mut self) {
        let snap = self.snapshot();
        if let Some(a) = self.active.and_then(|i| self.animations.get_mut(i)) {
            *a = snap;
        }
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
    fn animations_are_added_chosen_and_removed() {
        let mut s = KeyboardSettings {
            effect: 0,
            ..KeyboardSettings::default()
        };
        s.ensure_animations();
        assert!(s.animations.is_empty(), "apagado não vira animação");
        s.add_animation(1);
        s.add_animation(4);
        assert_eq!((s.active, s.effect), (Some(1), 4));
        s.brightness = 3;
        s.sync_active();
        s.select(0);
        assert_eq!(s.effect, 1);
        s.select(1);
        assert_eq!(s.brightness, 3, "a configuração fica com a animação");
        s.remove_animation(1);
        assert_eq!((s.active, s.effect), (Some(0), 1));
        s.remove_animation(0);
        assert_eq!((s.active, s.effect), (None, 0), "sem animação, apagado");
    }

    #[test]
    fn old_lights_become_the_first_animation() {
        let mut s = KeyboardSettings {
            effect: 6,
            ..KeyboardSettings::default()
        };
        s.ensure_animations();
        assert_eq!(s.animations.len(), 1);
        assert_eq!(s.active, Some(0));
        s.ensure_animations();
        assert_eq!(s.animations.len(), 1);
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
