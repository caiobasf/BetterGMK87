//! Lighting and keys chosen by the user. The project firmware does not persist them: the app
//! stores them and reapplies them when the keyboard reconnects.

use gmk87_proto::lighting::{Lighting, Rgb, SideLight, LEDS, MAX_BRIGHTNESS, PER_KEY};
use serde::{Deserialize, Serialize};

use crate::effects;
use crate::gradient::Gradient;
use crate::sound::SoundSettings;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remap {
    pub layer: u8,
    pub position: u8,
    pub code: u16,
    /// Function the key had, for restoring.
    pub original: u16,
}

/// Side LED, below Page Down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SideSettings {
    /// The user has already chosen here. Until then, the app leaves it alone.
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

/// Over every light of the keyboard, whatever the profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GlobalLight {
    pub on: bool,
    /// Percentage of the brightness each light has.
    pub brightness: u8,
    /// Minutes without using the computer until the lights go off; 0 is never.
    pub idle_minutes: u16,
}

impl Default for GlobalLight {
    fn default() -> Self {
        Self {
            on: true,
            brightness: 100,
            idle_minutes: 0,
        }
    }
}

impl GlobalLight {
    pub const IDLE_CHOICES: [u16; 6] = [0, 1, 5, 10, 15, 30];

    pub fn rests(&self, idle: std::time::Duration) -> bool {
        self.idle_minutes > 0 && idle.as_secs() >= u64::from(self.idle_minutes) * 60
    }

    /// Never turns a light that is on completely off.
    fn scale(&self, value: u8) -> u8 {
        if value == 0 || self.brightness >= 100 {
            return value;
        }
        let v = (u32::from(value) * u32::from(self.brightness) + 50) / 100;
        v.max(1) as u8
    }

    pub fn dim(&self, light: Lighting) -> Lighting {
        Lighting {
            brightness: self.scale(light.brightness),
            ..light
        }
    }

    pub fn dim_side(&self, side: SideLight) -> SideLight {
        SideLight {
            brightness: self.scale(side.brightness),
            ..side
        }
    }

    /// For the frames the app draws, which carry the brightness in the colors.
    pub fn dim_keys(&self, keys: [Rgb; LEDS]) -> [Rgb; LEDS] {
        keys.map(|c| c.map(|v| self.scale(v)))
    }
}

/// One lighting layer; the first in the list is on top.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedLight {
    pub effect: u8,
    pub brightness: u8,
    pub speed: u8,
    pub rainbow: bool,
    pub color: Rgb,
    /// Per-key color mode only: the color of each key.
    pub key_colors: Vec<Rgb>,
    /// The eye: a hidden layer stays in the list but does not light the keyboard.
    pub visible: bool,
    /// 0-100, how much of the layers below shows through (a firmware-run layer is dimmed).
    pub opacity: u8,
    pub gradient: Gradient,
    /// Sound effect only.
    pub sound: SoundSettings,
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
            visible: true,
            opacity: 100,
            gradient: Gradient::wave_default(),
            sound: SoundSettings::default(),
        }
    }
}

impl SavedLight {
    /// What the keyboard runs: brightness scaled by opacity, a single color as per-key mode.
    pub fn lighting(&self) -> Lighting {
        let brightness = u16::from(self.brightness) * u16::from(self.opacity.min(100));
        Lighting {
            effect: if self.effect == effects::SOLID {
                PER_KEY
            } else {
                self.effect
            },
            brightness: ((brightness + 50) / 100) as u8,
            speed: self.speed,
            rainbow: self.rainbow,
            color: self.color,
        }
    }

    /// The keys' colors, padded to every LED.
    pub fn keys(&self) -> [Rgb; LEDS] {
        if self.effect == effects::SOLID {
            return [self.color; LEDS];
        }
        std::array::from_fn(|i| self.key_colors.get(i).copied().unwrap_or_default())
    }

    /// Drawn by the app, frame by frame.
    pub fn drawn_by_app(&self) -> bool {
        effects::drawn_by_app(self.effect)
    }
}

// Copy is worth more than the size of the keys: a plan is made once per frame.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    /// The keyboard runs it alone: one firmware effect (or off), plus key colors for per-key.
    Direct { light: Lighting, keys: [Rgb; LEDS] },
    /// The app blends the visible layers and sends each frame in per-key mode.
    Composed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyboardSettings {
    /// The user has already chosen lighting here. Until then, the app leaves it alone.
    pub lights_set: bool,
    /// The fields below down to `color` mirror the selected layer (see [`Self::mirror`]).
    pub effect: u8,
    pub brightness: u8,
    pub speed: u8,
    pub rainbow: bool,
    pub color: Rgb,
    /// Color of each key, in LED order.
    key_colors: Vec<Rgb>,
    pub remaps: Vec<Remap>,
    /// Last gradient used in per-key painting.
    pub gradient: Gradient,
    pub side: SideSettings,
    /// Top first; the visible ones are what the keyboard shows.
    pub animations: Vec<SavedLight>,
    /// Selected layer (the one being edited).
    pub active: Option<usize>,
    /// The list has already been built (old settings become the first layer).
    pub animations_ready: bool,
    /// Old files had one animation in use; now each layer has its own eye.
    pub layers_ready: bool,
    /// Colors the user kept with the "+" of the color panel.
    pub custom_colors: Vec<Rgb>,
    /// Lights forced for a while (the key test); never saved.
    #[serde(skip)]
    pub forced: Option<(Lighting, [Rgb; LEDS])>,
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
            layers_ready: false,
            custom_colors: Vec::new(),
            forced: None,
        };
        s.set_lighting(&Lighting::default());
        s
    }
}

impl KeyboardSettings {
    pub fn set_lighting(&mut self, l: &Lighting) {
        (self.effect, self.brightness, self.speed) = (l.effect, l.brightness, l.speed);
        (self.rainbow, self.color) = (l.rainbow, l.color);
    }

    pub fn key_colors(&self) -> [Rgb; LEDS] {
        std::array::from_fn(|i| self.key_colors.get(i).copied().unwrap_or_default())
    }

    /// Paints one key of the selected layer (and of the mirror). Returns whether it changed.
    pub fn paint(&mut self, led: u8, color: Rgb) -> bool {
        self.key_colors.resize(LEDS, [0; 3]);
        let changed = std::mem::replace(&mut self.key_colors[usize::from(led)], color) != color;
        if let Some(a) = self.active.and_then(|i| self.animations.get_mut(i)) {
            a.key_colors.resize(LEDS, [0; 3]);
            a.key_colors[usize::from(led)] = color;
        }
        changed
    }

    /// What "Save changes" compares: the selection and the fields that mirror it do not count.
    pub fn same_setup(&self, other: &Self) -> bool {
        self.animations == other.animations
            && self.remaps == other.remaps
            && self.side.light() == other.side.light()
            && self.gradient == other.gradient
            && self.custom_colors == other.custom_colors
    }

    pub fn selected(&self) -> Option<&SavedLight> {
        self.active.and_then(|i| self.animations.get(i))
    }

    /// Copies the selected layer into the flat fields the page paints with (effect off if none).
    pub fn mirror(&mut self) {
        match self.selected().cloned() {
            Some(a) => {
                self.set_lighting(&a.lighting());
                if !a.key_colors.is_empty() {
                    self.key_colors = a.key_colors;
                    self.key_colors.resize(LEDS, [0; 3]);
                }
            }
            None => self.effect = 0,
        }
    }

    /// Old files had one animation in use: only that one stays visible.
    pub fn migrate_layers(&mut self) {
        if std::mem::replace(&mut self.layers_ready, true) {
            return;
        }
        let active = self.active;
        for (i, a) in self.animations.iter_mut().enumerate() {
            a.visible = active == Some(i);
        }
    }

    /// A fresh install gets a rainbow wave; old settings become the first layer.
    pub fn ensure_animations(&mut self) {
        self.migrate_layers();
        if std::mem::replace(&mut self.animations_ready, true) || !self.animations.is_empty() {
            return;
        }
        if self.lights_set {
            if self.effect != 0 {
                self.animations.push(self.snapshot());
                self.active = Some(0);
            }
        } else {
            self.animations.push(SavedLight {
                effect: effects::WAVE,
                brightness: MAX_BRIGHTNESS,
                ..SavedLight::default()
            });
            self.active = Some(0);
            self.lights_set = true;
            self.mirror();
        }
    }

    /// The flat fields, as a layer.
    fn snapshot(&self) -> SavedLight {
        SavedLight {
            effect: self.effect,
            brightness: self.brightness,
            speed: self.speed,
            rainbow: self.rainbow,
            color: self.color,
            key_colors: if self.effect == PER_KEY {
                self.key_colors().to_vec()
            } else {
                Vec::new()
            },
            ..SavedLight::default()
        }
    }

    pub fn select(&mut self, i: usize) {
        if i >= self.animations.len() {
            return;
        }
        self.active = Some(i);
        self.mirror();
        self.lights_set = true;
    }

    /// Adds a layer on top (keeping the selected one's color and speed) and selects it.
    pub fn add_animation(&mut self, effect: u8) {
        let base = self.selected().cloned().unwrap_or_default();
        let mut a = SavedLight {
            effect,
            visible: true,
            opacity: 100,
            gradient: Gradient::wave_default(),
            key_colors: Vec::new(),
            ..base
        };
        if a.brightness == 0 {
            a.brightness = MAX_BRIGHTNESS;
        }
        if effect == PER_KEY {
            a.key_colors = self.key_colors().to_vec();
        }
        self.animations.insert(0, a);
        // Layers that cannot share the keyboard with it step aside.
        self.set_visible(0, true, true);
        self.select(0);
    }

    /// Removes layer `i`. With none left, the keyboard is dark.
    pub fn remove_animation(&mut self, i: usize) {
        if i >= self.animations.len() {
            return;
        }
        self.animations.remove(i);
        self.lights_set = true;
        self.active = match self.active {
            _ if self.animations.is_empty() => None,
            Some(a) if a == i => Some(i.min(self.animations.len() - 1)),
            Some(a) if a > i => Some(a - 1),
            other => other,
        };
        self.mirror();
    }

    /// Moves layer `from` to position `to` (0 is the top). The selection follows its layer.
    pub fn move_animation(&mut self, from: usize, to: usize) {
        if from >= self.animations.len() || to >= self.animations.len() || from == to {
            return;
        }
        let a = self.animations.remove(from);
        self.animations.insert(to, a);
        self.active = self.active.map(|s| match s {
            s if s == from => to,
            s if from < s && s <= to => s - 1,
            s if to <= s && s < from => s + 1,
            s => s,
        });
        self.lights_set = true;
    }

    /// A reaction effect only works alone; without `stackable` (no app blending) one layer shows.
    pub fn set_visible(&mut self, i: usize, on: bool, stackable: bool) {
        let Some(effect) = self.animations.get(i).map(|a| a.effect) else {
            return;
        };
        self.animations[i].visible = on;
        self.lights_set = true;
        if !on {
            return;
        }
        let alone = !stackable || effects::reacts(effect);
        for (j, a) in self.animations.iter_mut().enumerate() {
            if j != i && (alone || effects::reacts(a.effect)) {
                a.visible = false;
            }
        }
    }

    pub fn visible(&self) -> impl Iterator<Item = &SavedLight> {
        self.animations.iter().filter(|a| a.visible)
    }

    /// `frames`: the connection takes per-key frames (v6+); else only the top layer shows.
    pub fn plan(&self, frames: bool) -> Plan {
        if let Some((light, keys)) = self.forced {
            return Plan::Direct { light, keys };
        }
        let visible: Vec<&SavedLight> = self.visible().collect();
        let off = Plan::Direct {
            light: Lighting {
                effect: 0,
                ..Lighting::default()
            },
            keys: [[0; 3]; LEDS],
        };
        let Some(top) = visible.first() else {
            return off;
        };
        if visible.len() == 1 && !top.drawn_by_app() {
            return Plan::Direct {
                light: top.lighting(),
                keys: top.keys(),
            };
        }
        if frames {
            return Plan::Composed;
        }
        let mut light = top.lighting();
        match top.effect {
            effects::WAVE => {
                // The firmware's wave: the palette is fixed, so only "rainbow or one color".
                light.effect = 1;
                let rainbow = top.gradient.stops == crate::gradient::RAINBOW_STOPS;
                light.rainbow = rainbow;
                if let Some(first) = top.gradient.stops.first().filter(|_| !rainbow) {
                    light.color = *first;
                }
            }
            effects::SOUND => return off,
            _ => {}
        }
        Plan::Direct {
            light,
            keys: top.keys(),
        }
    }

    pub fn remap(&self, layer: u8, position: u8) -> Option<&Remap> {
        self.remaps
            .iter()
            .find(|r| (r.layer, r.position) == (layer, position))
    }

    /// `current` is what the key has now; going back to the original removes the remap.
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

    fn fresh() -> KeyboardSettings {
        // A user who already chose something: no default layer appears by itself.
        KeyboardSettings {
            lights_set: true,
            effect: 0,
            ..KeyboardSettings::default()
        }
    }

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
    fn selecting_a_layer_is_not_a_change_but_editing_one_is() {
        let mut s = fresh();
        s.add_animation(1);
        s.add_animation(4);
        let saved = s.clone();
        s.select(1);
        assert!(s.same_setup(&saved));
        s.animations[1].speed ^= 1;
        assert!(!s.same_setup(&saved));
        let mut s = saved.clone();
        s.set_key(0, 45, 0x29, 0x39);
        assert!(!s.same_setup(&saved));
        s.set_key(0, 45, 0x39, 0x29);
        assert!(s.same_setup(&saved), "restoring the key undoes the change");
    }

    #[test]
    fn a_fresh_install_starts_with_the_rainbow_wave() {
        let mut s = KeyboardSettings::default();
        s.ensure_animations();
        assert_eq!(s.animations.len(), 1);
        assert_eq!(s.animations[0].effect, effects::WAVE);
        assert!(s.animations[0].visible && s.lights_set);
        assert_eq!(
            s.animations[0].gradient.stops,
            crate::gradient::RAINBOW_STOPS
        );
        s.ensure_animations();
        assert_eq!(s.animations.len(), 1, "only once");
    }

    #[test]
    fn a_dark_keyboard_chosen_on_purpose_stays_dark() {
        let mut s = fresh();
        s.ensure_animations();
        assert!(s.animations.is_empty(), "a deleted one does not become a layer");
        assert!(matches!(
            s.plan(true),
            Plan::Direct { light, .. } if light.effect == 0
        ));
    }

    #[test]
    fn old_lights_become_the_first_layer() {
        let mut s = KeyboardSettings {
            lights_set: true,
            effect: 6,
            ..KeyboardSettings::default()
        };
        s.ensure_animations();
        assert_eq!(s.animations.len(), 1);
        assert_eq!((s.active, s.animations[0].effect), (Some(0), 6));
        s.ensure_animations();
        assert_eq!(s.animations.len(), 1);
    }

    #[test]
    fn layers_are_added_on_top_and_removed() {
        let mut s = fresh();
        s.ensure_animations();
        s.add_animation(1);
        s.add_animation(4);
        assert_eq!(s.animations[0].effect, 4, "the new one goes on top");
        assert_eq!((s.active, s.effect), (Some(0), 4));
        s.select(1);
        assert_eq!(s.effect, 1);
        s.remove_animation(1);
        assert_eq!((s.active, s.effect), (Some(0), 4));
        s.remove_animation(0);
        assert_eq!((s.active, s.effect), (None, 0), "without a layer, off");
    }

    #[test]
    fn moving_a_layer_keeps_the_selection_on_it() {
        let mut s = fresh();
        for e in [1, 2, 3] {
            s.add_animation(e);
        }
        // Top first: 3, 2, 1; the selection is on 3.
        s.move_animation(0, 2);
        let effects: Vec<u8> = s.animations.iter().map(|a| a.effect).collect();
        assert_eq!(effects, [2, 1, 3]);
        assert_eq!(s.active, Some(2));
        s.select(0);
        s.move_animation(2, 0);
        assert_eq!(s.active, Some(1), "the chosen layer moved down one place");
    }

    #[test]
    fn old_files_keep_only_the_animation_in_use_visible() {
        let json = r#"{"animations":[{"effect":1},{"effect":4},{"effect":6}],"active":1,
                       "animations_ready":true,"lights_set":true}"#;
        let mut s: KeyboardSettings = serde_json::from_str(json).unwrap();
        s.migrate_layers();
        let visible: Vec<bool> = s.animations.iter().map(|a| a.visible).collect();
        assert_eq!(visible, [false, true, false]);
        s.animations[0].visible = true;
        s.migrate_layers();
        assert!(s.animations[0].visible, "the migration runs only once");
    }

    #[test]
    fn plan_sends_one_firmware_layer_straight_and_blends_the_rest() {
        let mut s = fresh();
        s.add_animation(5);
        assert!(matches!(s.plan(true), Plan::Direct { light, .. } if light.effect == 5));
        s.add_animation(effects::WAVE);
        assert_eq!(s.plan(true), Plan::Composed, "app wave: the app draws");
        s.set_visible(0, false, true);
        assert!(matches!(s.plan(true), Plan::Direct { light, .. } if light.effect == 5));
        s.set_visible(0, true, true);
        s.set_visible(1, true, true);
        assert_eq!(s.visible().count(), 2);
        // Without per-key frames only the top layer shows, and the wave becomes the firmware's.
        assert!(
            matches!(s.plan(false), Plan::Direct { light, .. } if light.effect == 1 && light.rainbow)
        );
    }

    #[test]
    fn reactions_only_work_alone_and_step_aside_for_others() {
        let mut s = fresh();
        s.add_animation(1);
        s.add_animation(8);
        assert_eq!(s.visible().count(), 1, "the reaction hides the others");
        s.add_animation(4);
        // Layers, top first: 4, 8, 1. The reaction gave way; the first one stays hidden.
        assert!(!s.animations[1].visible);
        assert_eq!(s.visible().count(), 1);
        s.set_visible(2, true, true);
        assert_eq!(s.visible().count(), 2, "plain ones coexist");
        s.set_visible(1, true, true);
        assert_eq!(s.visible().count(), 1, "the reaction comes back on its own");
        s.set_visible(0, true, false);
        assert_eq!(s.visible().count(), 1, "without blending, only one");
    }

    #[test]
    fn global_brightness_scales_and_never_turns_off() {
        let light = |brightness| Lighting {
            effect: effects::SOLID,
            brightness,
            ..Lighting::default()
        };
        let half = GlobalLight {
            brightness: 50,
            ..GlobalLight::default()
        };
        assert_eq!(half.dim(light(8)).brightness, 4);
        assert_eq!(half.dim(light(1)).brightness, 1);
        assert_eq!(half.dim(light(0)).brightness, 0);
        assert_eq!(half.dim_keys([[200, 1, 0]; LEDS])[0], [100, 1, 0]);
        assert_eq!(GlobalLight::default().dim(light(9)), light(9));
    }

    #[test]
    fn lights_rest_only_after_the_chosen_time() {
        let secs = std::time::Duration::from_secs;
        let g = |idle_minutes| GlobalLight {
            idle_minutes,
            ..GlobalLight::default()
        };
        assert!(!g(0).rests(secs(100_000)), "never");
        assert!(!g(5).rests(secs(299)));
        assert!(g(5).rests(secs(300)));
    }

    #[test]
    fn forced_lights_win_over_the_layers() {
        let mut s = fresh();
        s.add_animation(1);
        let light = Lighting {
            effect: PER_KEY,
            ..Lighting::default()
        };
        s.forced = Some((light, [[1, 2, 3]; LEDS]));
        assert!(
            matches!(s.plan(true), Plan::Direct { light: l, keys } if l == light && keys[0] == [1, 2, 3])
        );
    }

    #[test]
    fn old_settings_files_still_open() {
        let s: KeyboardSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(s, KeyboardSettings::default());
        let s: KeyboardSettings = serde_json::from_str(r#"{"key_colors":[[1,2,3]]}"#).unwrap();
        assert_eq!(s.key_colors()[0], [1, 2, 3]);
        assert_eq!(s.key_colors()[84], [0; 3]);
    }

    #[test]
    fn painting_goes_to_the_selected_layer() {
        let mut s = fresh();
        s.add_animation(PER_KEY);
        assert!(s.paint(3, [9, 8, 7]));
        assert_eq!(s.animations[0].keys()[3], [9, 8, 7]);
        assert_eq!(s.key_colors()[3], [9, 8, 7]);
    }
}
