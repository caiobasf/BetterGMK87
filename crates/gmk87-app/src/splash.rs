//! Opening screen: the stripes run in and the app's name slides over them while the worker looks for
//! the keyboard. A click or any key skips it.

use eframe::egui::{self, pos2, vec2, Align2, Rect, Sense};

use crate::i18n::t;
use crate::theme;

/// Seconds: it stays for `MIN`, then until the search for the keyboard ends or `MAX`.
const MIN: f32 = 1.5;
const MAX: f32 = 2.6;
const FADE: f32 = 0.3;

#[derive(Default)]
pub struct Splash {
    /// Adds up the frames, not the clock: the slow first ones do not eat the animation.
    at: f32,
    leaving: Option<f32>,
}

impl Splash {
    /// The app's own stripes wait for this to run in.
    pub fn covers(&self) -> bool {
        self.leaving.is_none()
    }

    /// Call last in the frame. Returns `false` once it is over.
    pub fn show(&mut self, ctx: &egui::Context, searched: bool) -> bool {
        self.at += ctx.input(|i| i.stable_dt).min(0.05);
        let window = ctx.content_rect();
        let opacity = self
            .leaving
            .map_or(1.0, |since| 1.0 - (self.at - since) / FADE);
        if opacity <= 0.0 {
            return false;
        }
        // Above the dialogs, so nothing under it can be clicked.
        let clicked = egui::Area::new(egui::Id::unique("splash"))
            .order(egui::Order::Tooltip)
            .fixed_pos(window.min)
            .constrain(false)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.multiply_opacity(opacity);
                let clicked = ui.allocate_rect(window, Sense::click()).clicked();
                paint(ui.painter(), window, self.at);
                clicked
            })
            .inner;
        let key = ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
        });
        let done = self.at > MAX || (searched && self.at > MIN);
        if self.leaving.is_none() && (clicked || key || done) {
            self.leaving = Some(self.at);
        }
        ctx.request_repaint();
        true
    }
}

fn ease(x: f32) -> f32 {
    let x = 1.0 - x.clamp(0.0, 1.0);
    1.0 - x * x * x
}

/// The opening `at` seconds after it started; the changelog shows it too, in miniature.
pub fn paint(p: &egui::Painter, rect: Rect, at: f32) {
    let p = &p.with_clip_rect(rect.intersect(p.clip_rect()));
    p.rect_filled(rect, 0.0, theme::back());
    let scale = (rect.width() / 1240.0).min(rect.height() / 700.0);
    let stripe = 34.0 * scale;
    let livery = theme::Livery {
        top: rect.center().y - stripe * 3.0,
        stripe,
        bend: rect.right() - rect.width() * 0.2,
        angle: 0.55,
    };
    theme::stripes(p, rect, livery, ease(at / 1.1));

    let shown = ease((at - 0.35) / 0.6);
    if shown <= 0.0 {
        return;
    }
    let mut p = p.clone();
    p.multiply_opacity(shown);
    let ink = theme::text();
    let name = p.layout_no_wrap("BetterGMK87".into(), theme::legend(58.0 * scale), ink);
    let size = name.size() + vec2(88.0, 84.0) * scale;
    let center = rect.center() - vec2(rect.width() * 0.08 + 60.0 * scale * (1.0 - shown), 0.0);
    let card = Rect::from_center_size(center, size);
    theme::floating(&p, card);
    let left = card.left() + 44.0 * scale;
    p.galley(pos2(left, card.top() + 26.0 * scale), name, ink);
    let note = format!("v{}  ·  {}", env!("CARGO_PKG_VERSION"), t("Looking for the keyboard…"));
    p.text(
        pos2(left + 2.0 * scale, card.bottom() - 26.0 * scale),
        Align2::LEFT_BOTTOM,
        note,
        egui::FontId::proportional(17.0 * scale),
        theme::muted(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seconds until the splash is gone.
    fn length(searched: bool, event: Option<egui::Event>) -> f32 {
        let ctx = egui::Context::default();
        theme::apply(&ctx, Default::default());
        let mut splash = Splash::default();
        for frame in 0..1000 {
            let mut input = egui::RawInput {
                time: Some(f64::from(frame) / 50.0),
                ..Default::default()
            };
            input.events.extend(event.clone().filter(|_| frame == 5));
            let mut open = true;
            let mut output = ctx.run_ui(input, |ui| open = splash.show(ui.ctx(), searched));
            output.textures_delta.clear();
            if !open {
                return splash.at;
            }
        }
        panic!("the splash never ends");
    }

    #[test]
    fn it_ends_when_the_search_does_and_a_key_skips_it() {
        let (found, slow) = (length(true, None), length(false, None));
        assert!((MIN..MIN + FADE + 0.2).contains(&found), "{found}");
        assert!((MAX..MAX + FADE + 0.2).contains(&slow), "{slow}");
        let key = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        assert!(length(false, Some(key)) < 1.0);
    }
}
