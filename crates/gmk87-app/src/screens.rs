//! Screens stored on the keyboard: one upload writes several sets of frames in sequence, and the
//! app picks which one is shown by changing only the counts in the config (PROTOCOL.md §7.1).

use chrono::{Local, Timelike};
use gmk87_proto::{Config, DisplayMode, Error, Result, Window, MIN_FRAME_DELAY_MS};
use serde::{Deserialize, Serialize};

use crate::i18n::t;
use crate::tr;

/// What the keyboard screen shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Target {
    /// The keyboard's own clock.
    Clock,
    /// Stored screen (position in the list, starting at 0).
    Screen(u8),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenKind {
    #[default]
    Image,
    /// Claude Code status screen, redrawn by the app.
    Status,
    /// App clock: each frame is a slice of the 12 hours and the app picks which one is shown.
    Clock,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenMeta {
    pub name: String,
    pub kind: ScreenKind,
    pub frames: u8,
    pub delay_ms: u16,
}

/// Clock frame for a given time: the closest one, wrapping around every 12 hours.
pub fn clock_step(hour: u32, minute: u32, steps: u8) -> u8 {
    let steps = u32::from(steps.max(1));
    let each = 720 / steps;
    let minutes = (hour % 12) * 60 + minute;
    (((minutes + each / 2) / each) % steps) as u8
}

/// Screens on the keyboard, in the order they were written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Layout {
    pub screens: Vec<ScreenMeta>,
}

impl Layout {
    /// Without an upload record, only the two slots can be known.
    pub fn from_config(config: &Config) -> Self {
        let screen = |frames| ScreenMeta {
            name: String::new(),
            kind: ScreenKind::Image,
            frames,
            delay_ms: config.frame_delay_ms().max(MIN_FRAME_DELAY_MS),
        };
        Self {
            screens: vec![screen(config.slot0_frames()), screen(config.slot1_frames())],
        }
    }

    pub fn label(&self, index: u8) -> String {
        let n = usize::from(index) + 1;
        match self.screens.get(usize::from(index)) {
            Some(s) if s.name.is_empty() => tr!("Screen {n}", n = n),
            Some(s) => format!("{n}. {}", s.name),
            None => tr!("Screen {n} (not uploaded)", n = n),
        }
    }

    pub fn target_label(&self, target: Target) -> String {
        match target {
            Target::Clock => t("Keyboard clock").into(),
            Target::Screen(i) => self.label(i),
        }
    }

    /// Frames written. With a single screen, the upload pads with one black frame.
    fn total(&self) -> u8 {
        let sum: u32 = self.screens.iter().map(|s| u32::from(s.frames)).sum();
        let pad = u32::from(self.screens.len() == 1);
        (sum + pad).min(255) as u8
    }

    fn start(&self, index: usize) -> u8 {
        self.screens[..index].iter().map(|s| s.frames).sum()
    }

    /// Current step if the screen is an app clock (0 for the others).
    pub fn step_now(&self, index: u8) -> u8 {
        match self.screens.get(usize::from(index)) {
            Some(s) if s.kind == ScreenKind::Clock => {
                let now = Local::now();
                clock_step(now.hour(), now.minute(), s.frames)
            }
            _ => 0,
        }
    }

    fn window(&self, index: usize, step: u8) -> Window {
        let s = &self.screens[index];
        let start = self.start(index);
        if s.kind == ScreenKind::Clock {
            Window {
                start: start + step.min(s.frames.saturating_sub(1)),
                len: 1,
            }
        } else {
            Window {
                start,
                len: s.frames,
            }
        }
    }

    fn windows(&self) -> impl Iterator<Item = (u8, u8, Window)> + '_ {
        self.screens.iter().enumerate().flat_map(move |(i, s)| {
            let steps = if s.kind == ScreenKind::Clock {
                s.frames
            } else {
                1
            };
            (0..steps).map(move |step| (i as u8, step, self.window(i, step)))
        })
    }

    /// Counts the upload writes: the first screen in slot 0 and everything else in slot 1.
    pub fn upload_counts(&self) -> Option<(u8, u8)> {
        let first = self.screens.first()?.frames;
        Some((first, self.total().checked_sub(first)?))
    }

    /// Is the config that was read compatible with this record? If not, another program
    /// rewrote the images.
    pub fn matches(&self, config: &Config) -> bool {
        let counts = (config.slot0_frames(), config.slot1_frames());
        let total = self.total();
        self.upload_counts() == Some(counts)
            || self
                .windows()
                .any(|(_, _, w)| w.counts(total).ok() == Some(counts))
    }

    /// What the config is showing: target and clock step.
    pub fn locate(&self, config: &Config) -> Option<(Target, u8)> {
        if config.display_mode()? == DisplayMode::Clock {
            return Some((Target::Clock, 0));
        }
        let shown = config.window()?;
        self.windows()
            .find(|(_, _, w)| *w == shown)
            .map(|(i, step, _)| (Target::Screen(i), step))
    }

    /// Adjusts a freshly read config to show `target`.
    pub fn apply(&self, config: &mut Config, target: Target, step: u8) -> Result<()> {
        if !self.matches(config) {
            return Err(Error::InvalidValue(
                t("the keyboard's images were changed outside the app; click \"Read again\"").into(),
            ));
        }
        self.place(config, target, step)
    }

    /// Like [`Self::apply`], without checking that the config matches the upload: on the project
    /// firmware the counts revert to the default on power-up, while the images stay in place.
    pub fn place(&self, config: &mut Config, target: Target, step: u8) -> Result<()> {
        match target {
            Target::Clock => config.set_display_mode(DisplayMode::Clock),
            Target::Screen(i) => {
                let index = usize::from(i);
                let Some(screen) = self.screens.get(index) else {
                    return Err(Error::InvalidValue(tr!(
                        "screen {n} isn't uploaded to the keyboard",
                        n = index + 1
                    )));
                };
                config.set_window(self.window(index, step), self.total())?;
                config.set_frame_delay_ms(screen.delay_ms)?;
            }
        }
        Ok(())
    }

    /// Next screen (or the previous one), wrapping around. From the keyboard clock it goes to
    /// the first one.
    pub fn neighbor(&self, current: Option<Target>, forward: bool) -> Option<Target> {
        let n = self.screens.len();
        if n == 0 {
            return None;
        }
        let i = match current {
            Some(Target::Screen(i)) if usize::from(i) < n => {
                let i = usize::from(i);
                if forward {
                    (i + 1) % n
                } else {
                    (i + n - 1) % n
                }
            }
            _ if forward => 0,
            _ => n - 1,
        };
        Some(Target::Screen(i as u8))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gmk87_proto::mock::CAPTURED_CONFIG;

    fn screen(kind: ScreenKind, frames: u8, delay_ms: u16) -> ScreenMeta {
        ScreenMeta {
            name: "x".into(),
            kind,
            frames,
            delay_ms,
        }
    }

    fn layout() -> Layout {
        Layout {
            screens: vec![
                screen(ScreenKind::Image, 4, 100),
                screen(ScreenKind::Image, 1, 200),
                screen(ScreenKind::Clock, 12, 1000),
            ],
        }
    }

    fn uploaded(l: &Layout) -> Config {
        let mut c = Config::from_bytes(CAPTURED_CONFIG);
        let (a, b) = l.upload_counts().unwrap();
        c.set_frame_counts(a, b);
        c
    }

    #[test]
    fn every_screen_can_be_shown_and_recognized() {
        let l = layout();
        let mut c = uploaded(&l);
        for (target, step, counts, delay) in [
            (Target::Screen(1), 0, (4, 1), 200),
            (Target::Screen(2), 7, (12, 1), 1000),
            (Target::Screen(0), 0, (4, 13), 100),
            (Target::Screen(2), 0, (5, 1), 1000),
        ] {
            l.apply(&mut c, target, step).unwrap();
            assert_eq!((c.slot0_frames(), c.slot1_frames()), counts);
            assert_eq!(c.frame_delay_ms(), delay);
            assert_eq!(l.locate(&c), Some((target, step)));
            assert!(l.matches(&c));
        }
        l.apply(&mut c, Target::Clock, 0).unwrap();
        assert_eq!(l.locate(&c), Some((Target::Clock, 0)));
        assert!(l.matches(&c));
    }

    #[test]
    fn clock_as_only_screen_works() {
        let l = Layout {
            screens: vec![screen(ScreenKind::Clock, 24, 1000)],
        };
        let mut c = uploaded(&l);
        for step in 0..24 {
            l.apply(&mut c, Target::Screen(0), step).unwrap();
            assert_eq!(l.locate(&c), Some((Target::Screen(0), step)));
        }
    }

    #[test]
    fn refuses_foreign_content_and_missing_screens() {
        let l = layout();
        let mut c = Config::from_bytes(CAPTURED_CONFIG);
        c.set_frame_counts(20, 9);
        let before = c.clone();
        assert!(l.apply(&mut c, Target::Screen(0), 0).is_err());
        assert_eq!(c, before);
        let mut c = uploaded(&l);
        assert!(l.apply(&mut c, Target::Screen(3), 0).is_err());
    }

    #[test]
    fn without_record_the_two_slots_still_work() {
        let mut c = Config::from_bytes(CAPTURED_CONFIG);
        c.set_frame_counts(16, 16);
        let l = Layout::from_config(&c);
        for t in [Target::Screen(0), Target::Screen(1), Target::Clock] {
            l.apply(&mut c, t, 0).unwrap();
            assert_eq!((c.slot0_frames(), c.slot1_frames()), (16, 16));
            assert_eq!(l.locate(&c).unwrap().0, t);
        }
    }

    #[test]
    fn neighbors_wrap() {
        let l = layout();
        let s = |i| Some(Target::Screen(i));
        assert_eq!(l.neighbor(s(2), true), s(0));
        assert_eq!(l.neighbor(s(0), false), s(2));
        assert_eq!(l.neighbor(Some(Target::Clock), true), s(0));
        assert_eq!(Layout::default().neighbor(None, true), None);
    }

    #[test]
    fn clock_steps_round_to_the_nearest() {
        assert_eq!(clock_step(15, 0, 24), 6);
        assert_eq!(clock_step(15, 14, 24), 6);
        assert_eq!(clock_step(15, 15, 24), 7);
        assert_eq!(clock_step(23, 50, 24), 0);
        assert_eq!(clock_step(12, 29, 12), 0);
        assert_eq!(clock_step(12, 30, 12), 1);
    }

    #[test]
    fn place_works_from_the_default_counts() {
        // The project firmware boots with 73/17, which does not match the upload.
        let l = layout();
        let mut c = Config::from_bytes([0; gmk87_proto::CONFIG_LEN]);
        c.set_frame_counts(73, 17);
        assert!(l.apply(&mut c.clone(), Target::Screen(1), 0).is_err());
        l.place(&mut c, Target::Screen(1), 0).unwrap();
        assert_eq!((c.slot0_frames(), c.slot1_frames()), (4, 1));
        assert_eq!(l.locate(&c), Some((Target::Screen(1), 0)));
        assert_eq!(c.frame_delay_ms(), 200);
    }
}
