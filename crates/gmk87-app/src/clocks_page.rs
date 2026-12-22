//! "Clocks" tab: a gallery of clocks written to the keyboard, which run on their own, and of live
//! ones the app draws.

use std::collections::HashMap;

use chrono::{Local, Timelike};
use eframe::egui::{self, vec2, RichText, Vec2};
use gmk87_proto::project_store::Charge;
use gmk87_proto::system_image::SystemImage;
use serde::{Deserialize, Serialize};

use crate::app::{green, orange, red, texture, GmkApp, Message};
use crate::clock_designs::{Design, Parts};
use crate::clock_face::{self, ClockFace, DigitStyle, PALETTES};
use crate::clock_live::{self, LiveFace, Moment};
use crate::i18n::{t, t_dyn, Language};
use crate::screens::Target;
use crate::worker::{Conn, Request};
use crate::{theme, tr};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ClockSettings {
    /// Last design picked for the keyboard's own clock; `None` is the factory one, recolored.
    pub design: Option<Design>,
    pub classic: bool,
    pub parts: Parts,
    /// The live clock last used, and whether it is on now.
    pub live: LiveFace,
    pub live_on: bool,
}

impl ClockSettings {
    pub fn running(&self) -> Option<(LiveFace, Parts)> {
        self.live_on.then_some((self.live, self.parts))
    }

    fn first_pick(&self) -> Pick {
        match (self.live_on, self.classic) {
            (true, _) => Pick::Live(self.live),
            (_, true) => Pick::Classic,
            _ => Pick::Own(self.design.unwrap_or_default()),
        }
    }
}

/// What is open in the preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pick {
    Own(Design),
    Classic,
    Live(LiveFace),
}

/// Minute of the day, connection and battery pictures.
type Shown = (u32, usize, usize);

/// A built clock and the picture of it.
struct Art {
    image: SystemImage,
    shown: Shown,
    texture: egui::TextureHandle,
}

impl Art {
    fn new(ctx: &egui::Context, name: &str, image: SystemImage, shown: Shown) -> Self {
        let picture = picture(&image, shown);
        Self {
            texture: texture(ctx, name, &picture),
            image,
            shown,
        }
    }

    fn refresh(&mut self, shown: Shown) {
        if self.shown != shown {
            self.shown = shown;
            set(&mut self.texture, &picture(&self.image, shown));
        }
    }
}

fn picture(image: &SystemImage, (_, link, battery): Shown) -> image::RgbImage {
    clock_face::preview(image, Local::now().naive_local(), link, battery)
}

fn set(texture: &mut egui::TextureHandle, img: &image::RgbImage) {
    let size = [img.width() as usize, img.height() as usize];
    texture.set(
        egui::ColorImage::from_rgb(size, img.as_raw()),
        egui::TextureOptions::NEAREST,
    );
}

/// Pictures already made for the tab.
#[derive(Default)]
pub struct Gallery {
    pick: Option<Pick>,
    /// What the pictures below were made for.
    made_for: Option<(Parts, Language)>,
    own: HashMap<u8, Art>,
    classic: Option<(ClockFace, Art)>,
    live: HashMap<u8, (i64, egui::TextureHandle)>,
    meter: crate::computer::Meter,
}

const PREVIEW: Vec2 = Vec2::new(480.0, 270.0);
const TILE: Vec2 = Vec2::new(160.0, 90.0);
const GAP: f32 = 12.0;

impl GmkApp {
    pub fn clocks_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.find_original();
        self.draw_gallery(ctx);
        let total = ui.available_width();
        let side = (total - PREVIEW.x - 24.0) >= 2.0 * TILE.x + GAP;
        if !side {
            self.clock_panel(ui, total.min(PREVIEW.x * 0.6));
            ui.add_space(16.0);
            self.clock_gallery(ui);
            return;
        }
        let down = egui::Layout::top_down(egui::Align::Min);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(PREVIEW.x, 0.0), down, |ui| {
                ui.set_width(PREVIEW.x);
                self.clock_panel(ui, PREVIEW.x);
            });
            ui.add_space(24.0);
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 0.0), down, |ui| {
                self.clock_gallery(ui);
            });
        });
    }

    fn clock_pick(&self) -> Pick {
        self.clocks
            .pick
            .unwrap_or_else(|| self.settings.clock.first_pick())
    }

    /// The copy of the factory drawings: needed for the classic clock and to restore it.
    fn find_original(&mut self) {
        if self.face_original.is_some() {
            return;
        }
        let from_backup = || {
            self.backups()
                .iter()
                .filter(|b| b.has_system())
                .find_map(|b| SystemImage::parse(b.system()?).ok())
        };
        let original = clock_face::load_original().or_else(from_backup);
        self.face_original = Some(
            original.ok_or_else(|| t("there is no copy of the original drawings yet").to_string()),
        );
    }

    /// Makes at most one missing picture per frame, so opening the tab does not stall.
    fn draw_gallery(&mut self, ctx: &egui::Context) {
        let now = Local::now();
        let link = match self.conn {
            Conn::Project { wireless: true, .. } | Conn::Receiver => 0,
            _ => 4,
        };
        let battery = self.battery.map_or(6, |b| {
            clock_face::battery_picture(b.percent, b.charge == Charge::Charging)
        });
        let shown = (now.hour() * 60 + now.minute(), link, battery);
        let parts = self.settings.clock.parts;
        let look = (parts, crate::i18n::current());
        let pick = self.clock_pick();
        let g = &mut self.clocks;
        if g.made_for != Some(look) {
            g.made_for = Some(look);
            // The old pictures stay on screen until their turn comes.
            g.own.values_mut().for_each(|a| a.shown = (u32::MAX, 0, 0));
            g.live.values_mut().for_each(|l| l.0 = 0);
        }

        // The open one goes first.
        let mut own = Design::ALL.to_vec();
        own.sort_by_key(|&d| pick != Pick::Own(d));
        let mut busy = false;
        for d in own {
            match g.own.get_mut(&(d as u8)) {
                Some(art) if art.shown.0 != u32::MAX => art.refresh(shown),
                _ if busy => {}
                _ => {
                    let name = format!("clock_{d:?}");
                    g.own
                        .insert(d as u8, Art::new(ctx, &name, d.build(&parts), shown));
                    busy = true;
                }
            }
        }

        let face = self.settings.clock_face;
        match (&mut g.classic, &self.face_original) {
            (Some((made, art)), _) if *made == face => art.refresh(shown),
            (_, Some(Ok(original))) if !busy || pick == Pick::Classic => {
                let image = clock_face::build(original, &face);
                g.classic = Some((face, Art::new(ctx, "clock_classic", image, shown)));
            }
            _ => {}
        }

        let second = now.timestamp();
        let mut live = LiveFace::ALL.to_vec();
        live.sort_by_key(|&f| pick != Pick::Live(f));
        let stale = |f: &LiveFace| g.live.get(&(*f as u8)).is_none_or(|l| l.0 != second);
        let next = live.into_iter().find(stale);
        if let Some(f) = next {
            let moment = Moment {
                now,
                load: g.meter.load(),
                battery: clock_live::last_battery().or(Some((80, false))),
            };
            let img = crate::nowplaying::on_video(&clock_live::render(f, &parts, &moment));
            match g.live.get_mut(&(f as u8)) {
                Some((at, tex)) => {
                    *at = second;
                    set(tex, &img);
                }
                None => {
                    let tex = texture(ctx, &format!("clock_{f:?}"), &img);
                    g.live.insert(f as u8, (second, tex));
                }
            }
        }
        let wait = if busy || next.is_some() { 16 } else { 200 };
        ctx.request_repaint_after(std::time::Duration::from_millis(wait));
    }

    fn clock_texture(&self, pick: Pick) -> Option<&egui::TextureHandle> {
        let g = &self.clocks;
        match pick {
            Pick::Own(d) => g.own.get(&(d as u8)).map(|a| &a.texture),
            Pick::Classic => g.classic.as_ref().map(|(_, a)| &a.texture),
            Pick::Live(f) => g.live.get(&(f as u8)).map(|l| &l.1),
        }
    }

    fn clock_gallery(&mut self, ui: &mut egui::Ui) {
        theme::section(
            ui,
            t("On the keyboard"),
            t("always there: over the cable, 2.4 GHz or Bluetooth, with the app closed"),
        );
        ui.add_space(6.0);
        let own: Vec<Pick> = Design::ALL
            .into_iter()
            .map(Pick::Own)
            .chain([Pick::Classic])
            .collect();
        self.clock_tiles(ui, &own);
        ui.add_space(14.0);
        theme::section(
            ui,
            t("Live"),
            t("with seconds, processor and memory; over the cable, with the app open"),
        );
        ui.add_space(6.0);
        self.clock_tiles(ui, &LiveFace::ALL.map(Pick::Live));
    }

    fn clock_tiles(&mut self, ui: &mut egui::Ui, picks: &[Pick]) {
        let columns = ((ui.available_width() + GAP) / (TILE.x + GAP)).floor().max(1.0) as usize;
        let width = (ui.available_width() + GAP) / columns as f32 - GAP;
        // The last row must not make a few tiles huge.
        let width = width.min(TILE.x * 1.3);
        let size = vec2(width, width * TILE.y / TILE.x + 26.0);
        let current = self.clock_pick();
        let mut chosen = None;
        for row in picks.chunks(columns) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for &pick in row {
                    let live = matches!(pick, Pick::Live(f)
                        if self.settings.clock.live_on && self.settings.clock.live == f);
                    let texture = self.clock_texture(pick);
                    if tile(ui, size, pick, pick == current, live, texture).clicked() {
                        chosen = Some(pick);
                    }
                }
            });
            ui.add_space(4.0);
        }
        if let Some(pick) = chosen {
            self.clocks.pick = Some(pick);
            match pick {
                Pick::Own(d) => {
                    self.settings.clock.design = Some(d);
                    self.settings.clock.classic = false;
                }
                Pick::Classic => self.settings.clock.classic = true,
                Pick::Live(_) => {}
            }
            self.save_settings();
        }
    }

    /// Preview, buttons and options of the open clock.
    fn clock_panel(&mut self, ui: &mut egui::Ui, width: f32) {
        let pick = self.clock_pick();
        let size = PREVIEW * (width / PREVIEW.x);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect.expand(1.0), 12.0, egui::Color32::BLACK);
        if let Some(tex) = self.clock_texture(pick) {
            egui::Image::new(tex)
                .fit_to_exact_size(rect.size())
                .corner_radius(11)
                .paint_at(ui, rect);
        }
        ui.painter().rect_stroke(
            rect,
            12.0,
            egui::Stroke::new(1.0, theme::line()),
            egui::StrokeKind::Outside,
        );
        ui.add_space(10.0);
        match pick {
            Pick::Live(face) => self.live_controls(ui, face),
            _ => self.own_controls(ui, pick),
        }
        ui.add_space(12.0);
        if pick == Pick::Classic {
            self.classic_controls(ui);
        } else {
            self.clock_parts(ui, matches!(pick, Pick::Live(_)));
        }
        if let Some(note) = &self.face_note {
            ui.add_space(6.0);
            ui.colored_label(if note.ok { green() } else { red() }, &note.text);
        }
    }

    fn clock_parts(&mut self, ui: &mut egui::Ui, live: bool) {
        let mut parts = self.settings.clock.parts;
        theme::eyebrow(ui, t("Show on the clock"));
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut parts.battery, t("Battery"));
            ui.checkbox(&mut parts.date, t("Date"));
            if live {
                ui.checkbox(&mut parts.system, t("Processor and memory"));
                ui.checkbox(&mut parts.seconds, t("Seconds"));
            } else {
                ui.checkbox(&mut parts.link, t("Connection"));
                ui.checkbox(&mut parts.locks, t("Caps Lock and Win lock"));
                ui.checkbox(&mut parts.am_pm, t("AM/PM"));
            }
        });
        if live && parts.battery && clock_live::last_battery().is_none() {
            ui.label(
                RichText::new(t(
                    "The battery only appears with project firmware v9. The number above is an example.",
                ))
                .small()
                .color(theme::muted()),
            );
        }
        if parts != self.settings.clock.parts {
            self.settings.clock.parts = parts;
            self.share_live_clock();
            self.save_settings();
        }
    }

    fn own_controls(&mut self, ui: &mut egui::Ui, pick: Pick) {
        let art = match pick {
            Pick::Own(d) => self.clocks.own.get(&(d as u8)),
            _ => self.clocks.classic.as_ref().map(|(_, a)| a),
        };
        // While the picture is being made again, the bytes are of the old options.
        let bytes = art
            .filter(|a| a.shown.0 != u32::MAX)
            .map(|a| a.image.bytes().to_vec());
        let protected = self.has_system_backup();
        let system = matches!(self.conn, Conn::Project { system: true, .. });
        let hint = if self.busy.is_some() {
            t("Wait for the current operation to finish")
        } else if !system {
            t("Needs project firmware v7 connected (cable or 2.4 GHz)")
        } else {
            t("Make a backup of the factory clock first")
        };
        let can = self.can_write_clock() && protected;
        ui.horizontal_wrapped(|ui| {
            let write = theme::primary(t("Write to the keyboard"));
            if ui
                .add_enabled(can && bytes.is_some(), write)
                .on_disabled_hover_text(hint)
                .clicked()
            {
                self.face_confirm = bytes.clone().map(|b| (b, false));
            }
            let showing =
                self.current_target() == Some(Target::Clock) && !self.settings.clock.live_on;
            let show = egui::Button::selectable(showing, t("Show the clock now"));
            if ui.add_enabled(self.can_show(), show).clicked() {
                self.stop_live_clock();
                self.worker.send(Request::Show(Target::Clock));
            }
            if ui
                .add_enabled(self.can_sync_time(), egui::Button::new(t("Sync time")))
                .on_hover_text(t("Writes the computer's time to the keyboard"))
                .on_disabled_hover_text(t(
                    "Over the cable with the factory firmware, or with project firmware v8 (also wireless)",
                ))
                .clicked()
            {
                self.worker.send(Request::SyncTime);
            }
            let original = match &self.face_original {
                Some(Ok(img)) if can => Some(img.bytes().to_vec()),
                _ => None,
            };
            if ui
                .add_enabled(original.is_some(), egui::Button::new(t("Restore the original")))
                .on_hover_text(t("Writes the factory drawings again, from the saved copy"))
                .on_disabled_hover_text(hint)
                .clicked()
            {
                self.face_confirm = original.map(|b| (b, true));
            }
            if ui
                .add_enabled(bytes.is_some(), egui::Button::new(t("Save file…")))
                .clicked()
            {
                if let Some(bytes) = &bytes {
                    self.save_clock_file(bytes);
                }
            }
        });
        let reads = matches!(self.conn, Conn::Project { read_images: true, read_flash: true, .. });
        if system && !protected && reads {
            ui.add_space(4.0);
            theme::row().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(t(
                    "Before the first clock, the app keeps a copy of the factory drawings, so you can always go back. It only reads the keyboard.",
                ));
                let backup = egui::Button::new(t("Make the backup now"));
                if ui.add_enabled(self.busy.is_none(), backup).clicked() {
                    self.stop_live_clock();
                    self.worker.send(Request::Backup);
                }
            });
        } else if !system {
            ui.colored_label(
                orange(),
                t("Needs project firmware v7 connected (cable or 2.4 GHz)"),
            );
        }
    }

    fn save_clock_file(&mut self, bytes: &[u8]) {
        let Some(file) = rfd::FileDialog::new()
            .set_file_name("clock_system_000000.bin")
            .save_file()
        else {
            return;
        };
        let result = std::fs::write(&file, bytes)
            .map_err(|e| e.to_string())
            .and_then(|()| SystemImage::parse(bytes.to_vec()).map_err(|e| e.to_string()))
            .and_then(|image| {
                picture(&image, (0, 4, 6))
                    .save(file.with_extension("png"))
                    .map_err(|e| e.to_string())
            });
        self.face_note = Some(match result {
            Ok(()) => Message {
                ok: true,
                text: tr!(
                    "Saved to {path} (and the preview as .png).",
                    path = file.display()
                ),
            },
            Err(e) => Message {
                ok: false,
                text: tr!("Couldn't save: {error}", error = e),
            },
        });
    }

    fn live_controls(&mut self, ui: &mut egui::Ui, face: LiveFace) {
        let clock = self.settings.clock;
        let on = clock.live_on && clock.live == face;
        ui.horizontal_wrapped(|ui| {
            if on {
                if ui.button(t("Stop")).clicked() {
                    self.stop_live_clock();
                }
                theme::chip(ui, t("In use"), green());
            } else if ui.add(theme::primary(t("Use this clock"))).clicked() {
                self.settings.clock.live = face;
                self.settings.clock.live_on = true;
                self.share_live_clock();
                self.save_settings();
            }
        });
        let video = matches!(
            self.conn,
            Conn::Project {
                video: true,
                wireless: false,
                ..
            } | Conn::Simulated
        );
        if !video {
            ui.colored_label(
                orange(),
                t("Shows on the screen with project firmware v6, over the cable."),
            );
        }
    }

    fn share_live_clock(&self) {
        if let Ok(mut slot) = self.live_clock.lock() {
            *slot = self.settings.clock.running();
        }
    }

    /// Something else was chosen for the screen.
    pub fn stop_live_clock(&mut self) {
        if std::mem::take(&mut self.settings.clock.live_on) {
            self.share_live_clock();
            self.worker.send(Request::LiveEnd);
            self.save_settings();
        }
    }

    /// The factory clock with other colors and digits.
    fn classic_controls(&mut self, ui: &mut egui::Ui) {
        if let Some(Err(why)) = &self.face_original {
            let why = why.clone();
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(t(
                    "The classic clock recolors the factory one, so it needs a copy of the original drawings (system_000000.bin). The backup of project firmware v5 or newer makes it.",
                ));
                ui.label(RichText::new(why).small().color(theme::muted()));
                if ui.button(t("Open the drawings copy…")).clicked() {
                    if let Some(file) = rfd::FileDialog::new()
                        .add_filter(t("Drawings copy"), &["bin"])
                        .pick_file()
                    {
                        self.face_original = Some(clock_face::import_original(&file));
                    }
                }
            });
            return;
        }
        let mut face = self.settings.clock_face;
        theme::eyebrow(ui, t("Colors"));
        ui.horizontal_wrapped(|ui| {
            for (name, palette) in PALETTES {
                palette_tile(ui, &t_dyn(name), palette, &mut face);
            }
        });
        ui.horizontal(|ui| {
            ui.label(t("Customize:"));
            ui.spacing_mut().interact_size = Vec2::new(34.0, 26.0);
            for (color, name) in [
                (&mut face.palette.background, t("Background")),
                (&mut face.palette.foreground, t("Numbers and text")),
                (&mut face.palette.accent, t("AM/PM and battery")),
                (&mut face.palette.detail, t("Background decorations")),
            ] {
                ui.color_edit_button_srgb(color).on_hover_text(name);
            }
        });
        ui.add_space(6.0);
        theme::eyebrow(ui, t("Digits"));
        ui.horizontal_wrapped(|ui| {
            for style in DigitStyle::ALL {
                ui.selectable_value(&mut face.digits, style, style.label());
            }
        });
        ui.checkbox(
            &mut face.decor,
            t("Background decorations (line, square and ticks)"),
        );
        if face != self.settings.clock_face {
            self.settings.clock_face = face;
            self.save_settings();
        }
    }

    pub fn clock_confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some((_, original)) = &self.face_confirm else {
            return;
        };
        let original = *original;
        let modal = theme::modal("confirm_clock").show(ctx, |ui| {
            ui.set_width(400.0);
            ui.heading(if original {
                t("Restore the original clock?")
            } else {
                t("Write the clock to the keyboard?")
            });
            ui.add_space(6.0);
            ui.label(t(
                "Rewrites the keyboard's system drawings: background, numbers, months and the connection and battery icons. The screens' frames and the startup animation don't change.",
            ));
            ui.label(t(
                "Takes about 1 minute over 2.4 GHz (less over the cable). Don't turn the keyboard off meanwhile; if it gets interrupted, just write again. A copy of the factory drawings is kept on the computer so you can restore the original.",
            ));
            ui.add_space(8.0);
            let mut choice = None;
            ui.horizontal(|ui| {
                if ui.add(theme::primary(t("Flash"))).clicked() {
                    choice = Some(true);
                }
                if ui.button(t("Cancel")).clicked() {
                    choice = Some(false);
                }
            });
            choice
        });
        let choice = modal
            .inner
            .or_else(|| modal.should_close().then_some(false));
        match choice {
            Some(true) => {
                if let Some((bytes, _)) = self.face_confirm.take() {
                    self.stop_live_clock();
                    self.worker.send(Request::WriteClock(bytes));
                }
            }
            Some(false) => self.face_confirm = None,
            None => {}
        }
    }
}

fn tile(
    ui: &mut egui::Ui,
    size: Vec2,
    pick: Pick,
    selected: bool,
    running: bool,
    texture: Option<&egui::TextureHandle>,
) -> egui::Response {
    let name = match pick {
        Pick::Own(d) => d.label(),
        Pick::Classic => t("Classic"),
        Pick::Live(f) => f.label(),
    };
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let over = ui
        .ctx()
        .animate_bool_with_time(response.id, response.hovered(), 0.12);
    let shot = rect.with_max_y(rect.bottom() - 26.0).shrink(2.0);
    ui.painter().rect_filled(shot, 8.0, theme::raised());
    match texture {
        Some(tex) => egui::Image::new(tex)
            .fit_to_exact_size(shot.size())
            .corner_radius(8)
            .paint_at(ui, shot),
        // The classic clock without the copy of the factory drawings.
        None if pick == Pick::Classic => {
            ui.painter().text(
                shot.center(),
                egui::Align2::CENTER_CENTER,
                "12:34",
                theme::legend(24.0),
                theme::muted(),
            );
        }
        None => {}
    }
    let p = ui.painter();
    let ring = if selected {
        egui::Stroke::new(2.5, theme::accent())
    } else {
        egui::Stroke::new(1.0, theme::line().lerp_to_gamma(theme::muted(), over))
    };
    p.rect_stroke(shot, 8.0, ring, egui::StrokeKind::Outside);
    let at = egui::pos2(shot.left() + 2.0, rect.bottom() - 11.0);
    let color = if selected {
        theme::text()
    } else {
        theme::muted().lerp_to_gamma(theme::text(), over)
    };
    let font = egui::FontId::proportional(13.0);
    let text = p.text(at, egui::Align2::LEFT_CENTER, name, font, color);
    if running {
        p.circle_filled(egui::pos2(text.right() + 10.0, at.y), 3.5, green());
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, name)
    });
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn palette_tile(ui: &mut egui::Ui, name: &str, palette: clock_face::Palette, face: &mut ClockFace) {
    let selected = face.palette == palette;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(96.0, 54.0), egui::Sense::click());
    let p = ui.painter();
    let c = |c: [u8; 3]| egui::Color32::from_rgb(c[0], c[1], c[2]);
    p.rect_filled(rect, 6.0, c(palette.background));
    p.text(
        rect.center() - vec2(0.0, 6.0),
        egui::Align2::CENTER_CENTER,
        "12:34",
        theme::legend(17.0),
        c(palette.foreground),
    );
    p.text(
        rect.center_bottom() - vec2(0.0, 9.0),
        egui::Align2::CENTER_CENTER,
        name,
        egui::FontId::proportional(11.0),
        c(palette.accent),
    );
    if selected || response.hovered() {
        let color = if selected {
            theme::accent()
        } else {
            theme::muted()
        };
        let stroke = egui::Stroke::new(2.0, color);
        p.rect_stroke(rect, 6.0, stroke, egui::StrokeKind::Outside);
    }
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, name));
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        face.palette = palette;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tab_opens_on_the_clock_in_use() {
        let mut s = ClockSettings::default();
        assert_eq!(s.first_pick(), Pick::Own(Design::Livery));
        s.design = Some(Design::Neon);
        assert_eq!(s.first_pick(), Pick::Own(Design::Neon));
        s.classic = true;
        assert_eq!(s.first_pick(), Pick::Classic);
        s.live = LiveFace::Orbit;
        assert_eq!(s.running(), None);
        s.live_on = true;
        assert_eq!(s.first_pick(), Pick::Live(LiveFace::Orbit));
        assert_eq!(s.running(), Some((LiveFace::Orbit, s.parts)));
    }
}
