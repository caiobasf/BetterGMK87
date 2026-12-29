//! Single-screen editor: zoom, position, borders, colors, rotation, mirroring and the GIF range.
//! It opens by itself for each image the user adds (`GmkApp::edit_next`).

use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{self, Color32, Sense, Stroke, Vec2};
use gmk87_proto::image::{MAX_BORDER, MAX_ZOOM, MIN_ZOOM};
use gmk87_proto::{Framing, Source};

use crate::app::{red, texture, GmkApp};
use crate::i18n::t;
use crate::slot::Origin;
use crate::{theme, tr};

const SCALE: f32 = 2.0;
/// Room for the adjustments, beside the preview or below it in a narrow window.
const CONTROLS: f32 = 420.0;
const GAP: f32 = 24.0;

pub struct Editor {
    /// Screen being edited (`Draft::id`).
    draft: u64,
    name: String,
    loading: Option<Receiver<Result<Source, String>>>,
    source: Option<Arc<Source>>,
    error: Option<String>,
    framing: Framing,
    /// Chosen range: from frame `start` up to, but not including, `end`.
    start: usize,
    end: usize,
    at: usize,
    playing: bool,
    shown_since: Instant,
    preview: Option<((usize, Framing), egui::TextureHandle)>,
}

impl Editor {
    fn new(
        draft: u64,
        name: String,
        origin: Origin,
        framing: Framing,
        range: std::ops::Range<usize>,
    ) -> Self {
        let mut editor = Self {
            draft,
            name,
            loading: None,
            source: None,
            error: None,
            framing,
            start: range.start,
            end: range.end,
            at: range.start,
            playing: false,
            shown_since: Instant::now(),
            preview: None,
        };
        match origin {
            Origin::Frames(source) => editor.source = Some(source),
            Origin::File(path) => {
                let (tx, rx) = mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(Source::load(&path).map_err(|e| e.to_string()));
                });
                editor.loading = Some(rx);
            }
        }
        editor
    }

    fn poll(&mut self) {
        let Some(rx) = &self.loading else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(source)) => {
                self.end = self.end.clamp(1, source.len());
                self.start = self.start.min(self.end - 1);
                self.at = self.start;
                self.source = Some(Arc::new(source));
                self.loading = None;
            }
            Ok(Err(e)) => {
                self.error = Some(e);
                self.loading = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error = Some(t("loading stopped without an answer").to_string());
                self.loading = None;
            }
        }
    }

    fn play(&mut self, source: &Source, ctx: &egui::Context) {
        if !self.playing || self.end - self.start < 2 {
            return;
        }
        let delay = u128::from(source.delays_ms()[self.at].max(20));
        let passed = self.shown_since.elapsed().as_millis();
        if passed >= delay {
            self.at = if self.at + 1 >= self.end {
                self.start
            } else {
                self.at + 1
            };
            self.shown_since = Instant::now();
        }
        let wait = delay.saturating_sub(self.shown_since.elapsed().as_millis());
        ctx.request_repaint_after(std::time::Duration::from_millis(wait as u64));
    }
}

enum Choice {
    Apply,
    Cancel,
}

impl GmkApp {
    pub fn open_editor(&mut self, index: usize) {
        let Some(d) = self.drafts.get(index) else {
            return;
        };
        let Some(origin) = d.slot.origin() else {
            return;
        };
        self.editor = Some(Editor::new(
            d.id(),
            d.name().to_string(),
            origin,
            d.slot.framing(),
            d.slot.range(),
        ));
    }

    pub fn editor_dialog(&mut self, ctx: &egui::Context) {
        while self.editor.is_none() {
            let Some(id) = self.edit_next.pop_front() else {
                return;
            };
            if let Some(i) = self.drafts.iter().position(|d| d.id() == id) {
                self.open_editor(i);
            }
        }
        let Some(editor) = &mut self.editor else {
            return;
        };
        editor.poll();
        let mut choice = None;
        let modal = theme::modal("editor").show(ctx, |ui| {
            let room = ctx.content_rect().size() - Vec2::new(80.0, 200.0);
            let both = 240.0 * SCALE + GAP + CONTROLS;
            let wide = room.x >= both;
            ui.set_width(if wide { both } else { 240.0 * SCALE + 40.0 });
            ui.heading(tr!("Adjust \"{name}\"", name = editor.name));
            ui.add_space(6.0);
            if let Some(e) = &editor.error {
                ui.colored_label(red(), e);
            }
            match editor.source.clone() {
                Some(source) => {
                    // The buttons below stay in sight in a short window.
                    egui::ScrollArea::vertical()
                        .max_height(room.y.max(120.0))
                        .show(ui, |ui| body(ui, ctx, editor, &source, wide));
                }
                None if editor.error.is_none() => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak(t("loading…"));
                    });
                }
                None => {}
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let ready = editor.source.is_some();
                if ui
                    .add_enabled(ready, theme::primary(t("Apply")))
                    .clicked()
                {
                    choice = Some(Choice::Apply);
                }
                if ui.button(t("Cancel")).clicked() {
                    choice = Some(Choice::Cancel);
                }
            });
        });
        if modal.should_close() && choice.is_none() {
            choice = Some(Choice::Cancel);
        }
        match choice {
            Some(Choice::Apply) => {
                let Some(editor) = self.editor.take() else {
                    return;
                };
                let Some(source) = editor.source else {
                    return;
                };
                if let Some(d) = self.drafts.iter_mut().find(|d| d.id() == editor.draft) {
                    d.slot
                        .apply(source, editor.framing, editor.start..editor.end, ctx);
                    self.edited = true;
                }
            }
            Some(Choice::Cancel) => self.editor = None,
            None => {}
        }
    }
}

fn body(ui: &mut egui::Ui, ctx: &egui::Context, e: &mut Editor, source: &Source, wide: bool) {
    e.play(source, ctx);
    if wide {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(240.0 * SCALE);
                view(ui, ctx, e, source);
                clip(ui, e, source);
            });
            ui.add_space(GAP - ui.spacing().item_spacing.x);
            ui.vertical(|ui| adjustments(ui, e, source));
        });
    } else {
        view(ui, ctx, e, source);
        adjustments(ui, e, source);
        clip(ui, e, source);
    }
}

fn view(ui: &mut egui::Ui, ctx: &egui::Context, e: &mut Editor, source: &Source) {
    // Preview: dragging moves, the mouse wheel zooms, double-click centers.
    let size = Vec2::new(240.0, 135.0) * SCALE;
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let key = (e.at, e.framing);
    if e.preview.as_ref().map(|(k, _)| *k) != Some(key) {
        let img = source.preview(e.at, &e.framing);
        e.preview = Some((key, texture(ctx, "editor", &img)));
    }
    ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
    if let Some((_, tex)) = &e.preview {
        egui::Image::new(tex).paint_at(ui, rect);
    }
    ui.painter().rect_stroke(
        rect,
        0.0,
        Stroke::new(1.0, theme::line()),
        egui::StrokeKind::Outside,
    );
    if response.dragged() {
        let d = response.drag_delta() / SCALE;
        e.framing.offset[0] += d.x;
        e.framing.offset[1] += d.y;
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            e.framing.zoom = (e.framing.zoom * (scroll / 400.0).exp()).clamp(MIN_ZOOM, MAX_ZOOM);
        }
        ctx.set_cursor_icon(if response.dragged() {
            egui::CursorIcon::Grabbing
        } else {
            egui::CursorIcon::Grab
        });
    }
    if response.double_clicked() {
        e.framing.offset = [0.0, 0.0];
    }
    ui.weak(t("Drag to position, use the mouse wheel to zoom and double-click to center."));
    ui.add_space(6.0);
}

fn adjustments(ui: &mut egui::Ui, e: &mut Editor, source: &Source) {
    egui::Grid::new("editor_grid")
        .num_columns(2)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
            ui.label(t("Zoom"));
            ui.add(
                egui::Slider::new(&mut e.framing.zoom, MIN_ZOOM..=MAX_ZOOM)
                    .logarithmic(true)
                    .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
            );
            ui.end_row();

            ui.label(t("Position"));
            ui.horizontal(|ui| {
                ui.add(
                    egui::DragValue::new(&mut e.framing.offset[0])
                        .prefix("x ")
                        .speed(1.0),
                );
                ui.add(
                    egui::DragValue::new(&mut e.framing.offset[1])
                        .prefix("y ")
                        .speed(1.0),
                );
                if ui.button(t("Center")).clicked() {
                    e.framing.offset = [0.0, 0.0];
                }
            });
            ui.end_row();

            ui.label(t("Rotate"));
            ui.horizontal(|ui| {
                if ui.button(t("90° left")).clicked() {
                    e.framing.turns = (e.framing.turns + 3) % 4;
                }
                if ui.button(t("90° right")).clicked() {
                    e.framing.turns = (e.framing.turns + 1) % 4;
                }
                ui.checkbox(&mut e.framing.mirror, t("Mirror"));
            });
            ui.end_row();

            ui.label(t("Borders"));
            ui.horizontal(|ui| {
                let sides = [t("left"), t("top"), t("right"), t("bottom")];
                for (value, side) in e.framing.border.iter_mut().zip(sides) {
                    ui.add(
                        egui::DragValue::new(value)
                            .range(0..=MAX_BORDER)
                            .prefix(format!("{side} "))
                            .speed(0.3),
                    );
                }
                ui.color_edit_button_srgb(&mut e.framing.background)
                    .on_hover_text(t("Color of the borders and of what the image does not cover"));
            });
            ui.end_row();

            for (name, value) in [
                (t("Brightness"), &mut e.framing.brightness),
                (t("Contrast"), &mut e.framing.contrast),
                (t("Saturation"), &mut e.framing.saturation),
            ] {
                ui.label(name);
                ui.add(egui::Slider::new(value, -100..=100));
                ui.end_row();
            }
        });

    ui.add_space(6.0);
    if ui
        .button(t("Undo adjustments"))
        .on_hover_text(t("Back to the image as it came, filling the screen"))
        .clicked()
    {
        e.framing = Framing::default();
        e.start = 0;
        e.end = source.len();
        e.at = 0;
    }
}

fn clip(ui: &mut egui::Ui, e: &mut Editor, source: &Source) {
    let total = source.len();
    if total > 1 {
        ui.add_space(8.0);
        theme::section(
            ui,
            t("GIF section"),
            t("what is left out is not sent to the keyboard"),
        );
        ui.horizontal(|ui| {
            let label = if e.playing { t("Pause") } else { t("Play") };
            if ui.button(label).clicked() {
                e.playing = !e.playing;
                e.shown_since = Instant::now();
            }
            let mut at = e.at;
            let slider = egui::Slider::new(&mut at, 0..=total - 1).text(t("frame"));
            if ui.add(slider).changed() {
                e.at = at;
                e.playing = false;
            }
        });
        ui.horizontal_wrapped(|ui| {
            let mut first = e.start + 1;
            let mut last = e.end;
            ui.label(t("From frame"));
            ui.add(egui::DragValue::new(&mut first).range(1..=total));
            ui.label(t("to"));
            ui.add(egui::DragValue::new(&mut last).range(1..=total));
            if ui.button(t("Start here")).clicked() {
                first = e.at + 1;
            }
            if ui.button(t("End here")).clicked() {
                last = e.at + 1;
            }
            if ui.button(t("Everything")).clicked() {
                first = 1;
                last = total;
            }
            // The start never goes past the end.
            let (first, last) = (first.min(last), last.max(first));
            e.start = first - 1;
            e.end = last;
            if e.at < e.start || e.at >= e.end {
                e.at = e.start;
            }
        });
        let kept = e.end - e.start;
        let ms: u32 = source.delays_ms()[e.start..e.end].iter().sum();
        ui.weak(tr!(
            "{kept} of {total} frames · {secs} s",
            kept = kept,
            total = total,
            secs = format!("{:.1}", f64::from(ms) / 1000.0)
        ));
    }
}
