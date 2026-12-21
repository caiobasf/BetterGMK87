//! "Screens" page: the list of images and GIFs that goes to the keyboard, and the library.

use std::path::PathBuf;

use chrono::{Local, Timelike};
use eframe::egui::{self, Color32, Sense, Stroke, Vec2};
use gmk87_proto::image::suggested_delay_ms;
use gmk87_proto::upload::split_frames;
use gmk87_proto::{Fit, DEFAULT_FRAME_DELAY_MS, MAX_TOTAL_FRAMES, MIN_FRAME_DELAY_MS};

use crate::app::{blue, file_name, orange, red, GmkApp, Message, Page, ScreenTab};
use crate::i18n::t;
use crate::library;
use crate::screens::{clock_step, ScreenKind};
use crate::sent::Screen;
use crate::slot::Slot;
use crate::tr;

const PREVIEW: Vec2 = Vec2::new(240.0, 135.0);
/// Largest delay offered by the control.
const MAX_DELAY_MS: u16 = 1000;

/// One screen in the list, before uploading.
pub struct Draft {
    id: u64,
    name: String,
    kind: ScreenKind,
    pub slot: Slot,
    auto_delay: bool,
    delay_ms: u16,
    rect: Option<egui::Rect>,
}

impl Draft {
    pub fn new(id: u64, name: String, kind: ScreenKind) -> Self {
        Self {
            id,
            name,
            kind,
            slot: Slot::default(),
            auto_delay: true,
            delay_ms: DEFAULT_FRAME_DELAY_MS,
            rect: None,
        }
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn from_screen(id: u64, screen: Screen) -> Self {
        Self {
            slot: Slot::with_animation(screen.animation),
            auto_delay: false,
            delay_ms: screen.delay_ms,
            ..Self::new(id, screen.name, screen.kind)
        }
    }

    /// Delay sent to the keyboard when this screen is shown.
    pub fn delay(&self) -> u16 {
        if self.kind != ScreenKind::Image {
            return 1000;
        }
        let auto = || suggested_delay_ms(&[self.slot.effective()?]);
        let delay = if self.auto_delay {
            auto().unwrap_or(DEFAULT_FRAME_DELAY_MS)
        } else {
            self.delay_ms
        };
        delay.max(MIN_FRAME_DELAY_MS)
    }

    /// Preview instant: clocks stay frozen on the frame for the current time.
    fn preview_time(&self, elapsed_ms: u64) -> u64 {
        if self.kind != ScreenKind::Clock {
            return elapsed_ms;
        }
        let now = Local::now();
        let step = clock_step(now.hour(), now.minute(), self.slot.frames() as u8);
        u64::from(step) * u64::from(self.delay())
    }

    /// Frame the keyboard screen shows after `elapsed_ms`.
    pub fn texture(&self, elapsed_ms: u64) -> Option<&egui::TextureHandle> {
        let t = self.preview_time(elapsed_ms);
        self.slot.texture_at(t, self.delay())
    }

    pub fn to_screen(&self) -> Option<Screen> {
        if !self.slot.has_image() {
            return None;
        }
        Some(Screen {
            name: self.name.trim().to_string(),
            kind: self.kind,
            animation: self.slot.effective()?.clone(),
            delay_ms: self.delay(),
        })
    }
}

/// What the user requested on a card.
enum CardAction {
    Edit,
    Replace,
    Remove,
    Left,
    Right,
    Save,
}

/// Frames each screen may use. Clocks and status cannot lose frames; the images share the
/// rest. `None` = no reduction.
fn frame_budgets(screens: &[(ScreenKind, usize)], reduce: bool) -> Vec<Option<usize>> {
    if !reduce {
        return vec![None; screens.len()];
    }
    let is_image = |k: &ScreenKind| *k == ScreenKind::Image;
    let fixed: usize = screens
        .iter()
        .filter(|(k, _)| !is_image(k))
        .map(|(_, n)| n)
        .sum();
    let counts: Vec<usize> = screens
        .iter()
        .filter(|(k, _)| is_image(k))
        .map(|(_, n)| *n)
        .collect();
    // With a single screen, the keyboard still needs one frame in the other slot.
    let pad = usize::from(screens.len() == 1);
    let room = MAX_TOTAL_FRAMES.saturating_sub(fixed + pad);
    let mut shares = split_frames(&counts, room).into_iter();
    screens
        .iter()
        .map(|(k, _)| if is_image(k) { shares.next() } else { None })
        .collect()
}

impl GmkApp {
    /// Receives loaded images, reduces the frames and returns the total that would be uploaded.
    pub fn prepare_drafts(&mut self, ctx: &egui::Context) -> usize {
        for d in &mut self.drafts {
            d.slot.poll();
        }
        let sizes: Vec<_> = self
            .drafts
            .iter()
            .map(|d| (d.kind, d.slot.source_frames()))
            .collect();
        for (d, budget) in self
            .drafts
            .iter_mut()
            .zip(frame_budgets(&sizes, self.auto_reduce))
        {
            d.slot.prepare(budget, ctx, &format!("screen{}", d.id));
        }
        let sum: usize = self.drafts.iter().map(|d| d.slot.frames()).sum();
        sum + usize::from(self.drafts.len() == 1)
    }

    /// New screen at the end of the list. `None` if the list is full (and warns).
    pub fn add_draft(&mut self, name: String, kind: ScreenKind) -> Option<&mut Draft> {
        if self.drafts.len() >= MAX_TOTAL_FRAMES {
            self.message = Some(Message {
                ok: false,
                text: tr!(
                    "The keyboard holds at most {max} frames.",
                    max = MAX_TOTAL_FRAMES
                ),
            });
            return None;
        }
        self.edited = true;
        self.next_draft_id += 1;
        self.drafts.push(Draft::new(self.next_draft_id, name, kind));
        self.drafts.last_mut()
    }

    pub fn add_file(&mut self, path: PathBuf, ctx: &egui::Context) {
        let fit = self.fit;
        let name = stem(&path);
        if let Some(d) = self.add_draft(name, ScreenKind::Image) {
            d.slot.load(path, fit, ctx);
        }
    }

    fn replace_file(&mut self, index: usize, path: PathBuf, ctx: &egui::Context) {
        self.edited = true;
        let fit = self.fit;
        let d = &mut self.drafts[index];
        d.name = stem(&path);
        d.kind = ScreenKind::Image;
        d.auto_delay = true;
        d.slot.load(path, fit, ctx);
    }

    /// Files dropped on the window: they replace the screen under the cursor, go to the library
    /// or are appended to the end of the list.
    pub fn handle_drops(&mut self, ctx: &egui::Context) {
        let (dropped, pos) = ctx.input(|i| {
            let files: Vec<PathBuf> = i
                .raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect();
            (files, i.pointer.hover_pos())
        });
        if dropped.is_empty() || self.busy.is_some() {
            return;
        }
        let (ok, rejected): (Vec<_>, Vec<_>) =
            dropped.into_iter().partition(|p| library::is_supported(p));
        if !rejected.is_empty() {
            let names: Vec<_> = rejected.iter().map(|p| file_name(p)).collect();
            self.message = Some(Message {
                ok: false,
                text: tr!(
                    "Unsupported format: {names} (use {formats})",
                    names = names.join(", "),
                    formats = library::EXTENSIONS.join(", ")
                ),
            });
        }
        let inside = |r: Option<egui::Rect>| pos.zip(r).is_some_and(|(p, r)| r.contains(p));
        if inside(self.library_rect) {
            for path in &ok {
                self.add_to_library(path);
            }
            return;
        }
        let target = (self.page == Page::Screens && self.screen_tab == ScreenTab::List)
            .then(|| self.drafts.iter().position(|d| inside(d.rect)))
            .flatten();
        match (target, ok.as_slice()) {
            (Some(i), [one]) => self.replace_file(i, one.clone(), ctx),
            _ => {
                if !ok.is_empty() {
                    self.go_screens();
                }
                for path in ok {
                    self.add_file(path, ctx);
                }
            }
        }
    }

    fn add_to_library(&mut self, path: &std::path::Path) {
        self.message = Some(match self.library.add(path) {
            Ok(target) => Message {
                ok: true,
                text: tr!("Saved to the library: {name}", name = file_name(&target)),
            },
            Err(e) => Message {
                ok: false,
                text: tr!("Couldn't save to the library: {error}", error = e),
            },
        });
    }

    pub fn screens_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let busy = self.busy.is_some();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!busy, egui::Button::new(t("+ Add images or GIFs…")))
                .clicked()
            {
                let files = rfd::FileDialog::new()
                    .set_title(t("Images for the keyboard"))
                    .add_filter(t("Images"), library::EXTENSIONS)
                    .pick_files();
                for path in files.into_iter().flatten() {
                    self.add_file(path, ctx);
                }
            }
            ui.separator();
            ui.label(t("Fit:"));
            let before = self.fit;
            ui.add_enabled_ui(!busy, |ui| {
                egui::ComboBox::from_id_salt("fit")
                    .selected_text(fit_label(self.fit))
                    .show_ui(ui, |ui| {
                        for fit in [Fit::Cover, Fit::Contain, Fit::Stretch] {
                            ui.selectable_value(&mut self.fit, fit, fit_label(fit));
                        }
                    });
            });
            if self.fit != before {
                for d in &mut self.drafts {
                    d.slot.reload(self.fit, ctx);
                }
            }
            ui.add_enabled(
                !busy,
                egui::Checkbox::new(
                    &mut self.auto_reduce,
                    tr!(
                        "Shrink GIFs to fit in {max} frames",
                        max = MAX_TOTAL_FRAMES
                    ),
                ),
            );
        });
        ui.add_space(6.0);

        if self.drafts.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                ui.heading(t("Drag images or GIFs here"));
                ui.weak(t(
                    "Each file becomes a screen. After sending, you switch between them instantly, without sending again.",
                ));
                if !self.layout.screens.is_empty() && !self.recorded {
                    ui.add_space(8.0);
                    ui.weak(t(
                        "The images already on the keyboard weren't sent by this version of the app, so they can't be shown here. Sending will replace them.",
                    ));
                }
            });
            return;
        }

        let card_width = PREVIEW.x + 36.0;
        let columns = ((ui.available_width() / card_width) as usize).max(1);
        let mut action = None;
        for row in (0..self.drafts.len()).step_by(columns) {
            ui.horizontal_top(|ui| {
                for i in row..(row + columns).min(self.drafts.len()) {
                    if let Some(a) = self.card(ui, i, ctx) {
                        action = Some((i, a));
                    }
                }
            });
            ui.add_space(4.0);
        }
        if let Some((i, a)) = action.filter(|_| !busy) {
            self.card_action(i, a, ctx);
        }
    }

    fn card_action(&mut self, i: usize, action: CardAction, ctx: &egui::Context) {
        match action {
            CardAction::Replace => {
                let file = rfd::FileDialog::new()
                    .set_title(tr!("Image for screen {n}", n = i + 1))
                    .add_filter(t("Images"), library::EXTENSIONS)
                    .pick_file();
                if let Some(path) = file {
                    self.replace_file(i, path, ctx);
                }
            }
            CardAction::Edit => self.open_editor(i),
            CardAction::Save => {
                if let Some(path) = self.drafts[i].slot.path().map(|p| p.to_path_buf()) {
                    self.add_to_library(&path);
                }
            }
            CardAction::Remove => {
                self.drafts.remove(i);
                self.edited = true;
            }
            CardAction::Left if i > 0 => {
                self.drafts.swap(i, i - 1);
                self.edited = true;
            }
            CardAction::Right if i + 1 < self.drafts.len() => {
                self.drafts.swap(i, i + 1);
                self.edited = true;
            }
            CardAction::Left | CardAction::Right => {}
        }
    }

    fn card(&mut self, ui: &mut egui::Ui, i: usize, ctx: &egui::Context) -> Option<CardAction> {
        let mut action = None;
        let elapsed = self.clock.elapsed().as_millis() as u64;
        let last = i + 1 == self.drafts.len();
        let (hovering, pointer) =
            ctx.input(|i| (!i.raw.hovered_files.is_empty(), i.pointer.hover_pos()));
        let d = &mut self.drafts[i];
        let library = &self.library;
        let edited = &mut self.edited;

        let frame = crate::theme::card().show(ui, |ui| {
            ui.set_width(PREVIEW.x);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.strong(format!("{}", i + 1));
                    let name = egui::TextEdit::singleline(&mut d.name)
                        .hint_text(t("screen name"))
                        .desired_width(PREVIEW.x - 40.0);
                    *edited |= ui.add(name).changed();
                });

                let (rect, response) = ui.allocate_exact_size(PREVIEW, Sense::click());
                ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
                if let Some(texture) = d.texture(elapsed) {
                    egui::Image::new(texture).paint_at(ui, rect);
                }
                let over = hovering && pointer.zip(d.rect).is_some_and(|(p, r)| r.contains(p));
                let stroke = if over {
                    Stroke::new(3.0, blue())
                } else {
                    Stroke::new(1.0, Color32::DARK_GRAY)
                };
                ui.painter()
                    .rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Outside);
                if response
                    .on_hover_text(t("Click or drag a file here to replace"))
                    .clicked()
                {
                    action = Some(CardAction::Replace);
                }

                frames_label(ui, d);
                if d.kind == ScreenKind::Image && d.slot.frames() > 1 {
                    ui.horizontal(|ui| {
                        *edited |= ui
                            .checkbox(&mut d.auto_delay, t("GIF timing"))
                            .on_hover_text(t("Average of the original GIF's frame delays"))
                            .changed();
                        let mut delay = d.delay();
                        let drag = egui::DragValue::new(&mut delay)
                            .range(MIN_FRAME_DELAY_MS..=MAX_DELAY_MS)
                            .suffix(t(" ms per frame"));
                        if ui.add_enabled(!d.auto_delay, drag).changed() {
                            d.delay_ms = delay;
                            *edited = true;
                        } else if d.auto_delay {
                            d.delay_ms = delay;
                        }
                    });
                }

                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(i > 0, egui::Button::new("<"))
                        .on_hover_text(t("Move earlier"))
                        .clicked()
                    {
                        action = Some(CardAction::Left);
                    }
                    if ui
                        .add_enabled(!last, egui::Button::new(">"))
                        .on_hover_text(t("Move later"))
                        .clicked()
                    {
                        action = Some(CardAction::Right);
                    }
                    if ui.button(t("Remove")).clicked() {
                        action = Some(CardAction::Remove);
                    }
                    let editable = d.kind == ScreenKind::Image
                        && d.slot.has_image()
                        && !d.slot.is_loading()
                        && d.slot.origin().is_some();
                    if editable
                        && ui
                            .button(t("Adjust…"))
                            .on_hover_text(t("Zoom, position, rotation and GIF section"))
                            .clicked()
                    {
                        action = Some(CardAction::Edit);
                    }
                    let can_save =
                        d.slot.has_image() && d.slot.path().is_some_and(|p| !library.contains(p));
                    if can_save
                        && ui
                            .button(t("Save"))
                            .on_hover_text(t("Copy to the library"))
                            .clicked()
                    {
                        action = Some(CardAction::Save);
                    }
                });
            });
        });
        d.rect = Some(frame.response.rect);
        action
    }

    pub fn library_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.library_rect = Some(ui.max_rect());
        ui.add_space(4.0);
        ui.heading(t("Library"));
        ui.horizontal(|ui| {
            let folder = self.library.dir().display().to_string();
            if ui.button(t("Open folder")).on_hover_text(folder).clicked() {
                if let Err(e) = self.library.open_folder() {
                    self.message = Some(Message {
                        ok: false,
                        text: tr!("Couldn't open the folder: {error}", error = e),
                    });
                }
            }
            if ui.button(t("Refresh")).clicked() {
                self.library.refresh();
            }
        });
        if let Some(e) = &self.library.error {
            ui.colored_label(red(), e);
        }
        ui.separator();
        if self.library.entries().is_empty() {
            ui.weak(t(
                "Empty. Drag files here or use \"Save\" on a screen.",
            ));
            return;
        }
        let mut chosen = None;
        egui::ScrollArea::vertical()
            .id_salt("library_list")
            .show(ui, |ui| {
                for path in self.library.entries() {
                    ui.horizontal(|ui| {
                        if ui
                            .small_button("+")
                            .on_hover_text(t("Add to the list"))
                            .clicked()
                        {
                            chosen = Some(path.clone());
                        }
                        ui.add(egui::Label::new(file_name(path)).truncate());
                    });
                }
            });
        if let Some(path) = chosen {
            self.add_file(path, ctx);
        }
    }
}

fn frames_label(ui: &mut egui::Ui, d: &Draft) {
    if d.slot.is_loading() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.weak(t("loading…"));
        });
        return;
    }
    if let Some(e) = d.slot.error() {
        ui.colored_label(red(), e);
        return;
    }
    let (frames, source) = (d.slot.frames(), d.slot.source_frames());
    match d.kind {
        ScreenKind::Clock => ui.label(tr!("Clock · {frames} frames", frames = frames)),
        ScreenKind::Status => ui.label(t("Claude status · 1 frame")),
        ScreenKind::Image if frames < source => ui.colored_label(
            orange(),
            tr!(
                "{frames} frames (reduced from {source})",
                frames = frames,
                source = source
            ),
        ),
        ScreenKind::Image if frames == 1 => ui.label(t("1 frame")),
        ScreenKind::Image => ui.label(tr!("{frames} frames", frames = frames)),
    };
    if d.slot.is_edited() {
        ui.weak(t("adjusted in the editor"));
    }
}

fn stem(path: &std::path::Path) -> String {
    path.file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn fit_label(fit: Fit) -> &'static str {
    match fit {
        Fit::Cover => t("Fill (crops the edges)"),
        Fit::Contain => t("Whole image (black bars)"),
        Fit::Stretch => t("Stretch"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ScreenKind::{Clock, Image, Status};

    #[test]
    fn clocks_keep_their_frames_and_images_share_the_rest() {
        let b = frame_budgets(&[(Clock, 24), (Image, 140), (Image, 1), (Status, 1)], true);
        assert_eq!(b[0], None);
        assert_eq!(b[3], None);
        assert_eq!(b[1].unwrap() + b[2].unwrap(), MAX_TOTAL_FRAMES - 25);
        assert_eq!(b[2], Some(1));
    }

    #[test]
    fn single_screen_leaves_room_for_the_padding_frame() {
        assert_eq!(frame_budgets(&[(Image, 200)], true), [Some(89)]);
        assert_eq!(frame_budgets(&[(Image, 90)], false), [None]);
        assert_eq!(frame_budgets(&[], true), []);
    }
}
