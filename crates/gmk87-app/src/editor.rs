//! Single-screen editor: zoom, position, rotation and mirroring (dragging in the preview) and
//! the GIF range.

use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{self, Color32, Sense, Stroke, Vec2};
use gmk87_proto::image::{MAX_ZOOM, MIN_ZOOM};
use gmk87_proto::{Fit, Framing, Source};

use crate::app::{red, texture, GmkApp};
use crate::i18n::t;
use crate::screens_page::fit_label;
use crate::slot::Origin;
use crate::{theme, tr};

/// The editor preview is the keyboard screen magnified 2×.
const SCALE: f32 = 2.0;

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
    /// Frame shown in the preview.
    at: usize,
    playing: bool,
    /// When frame `at` started being shown (to play at the GIF's pace).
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
                self.error = Some(t("o carregamento parou sem resposta").to_string());
                self.loading = None;
            }
        }
    }

    /// Advances the preview frame at the GIF's pace, within the range.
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

/// What the user decided in the editor.
enum Choice {
    Apply,
    Cancel,
}

impl GmkApp {
    /// Opens the editor for screen `index` in the list.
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
        let Some(editor) = &mut self.editor else {
            return;
        };
        editor.poll();
        let mut choice = None;
        let modal = egui::Modal::new(egui::Id::unique("editor")).show(ctx, |ui| {
            ui.set_width(240.0 * SCALE + 40.0);
            ui.heading(tr!("Ajustar \"{name}\"", name = editor.name));
            ui.add_space(6.0);
            if let Some(e) = &editor.error {
                ui.colored_label(red(), e);
            }
            match editor.source.clone() {
                Some(source) => body(ui, ctx, editor, &source),
                None if editor.error.is_none() => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak(t("carregando…"));
                    });
                }
                None => {}
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let ready = editor.source.is_some();
                if ui
                    .add_enabled(ready, theme::primary(t("Aplicar")))
                    .clicked()
                {
                    choice = Some(Choice::Apply);
                }
                if ui.button(t("Cancelar")).clicked() {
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

/// Preview, framing and range.
fn body(ui: &mut egui::Ui, ctx: &egui::Context, e: &mut Editor, source: &Source) {
    e.play(source, ctx);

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
    ui.weak(t("Arraste para posicionar, use a roda do mouse para o zoom e dê dois cliques para centralizar."));
    ui.add_space(6.0);

    egui::Grid::new("editor_grid")
        .num_columns(2)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
            ui.label(t("Encaixe"));
            ui.horizontal(|ui| {
                for fit in [Fit::Cover, Fit::Contain, Fit::Stretch] {
                    ui.selectable_value(&mut e.framing.fit, fit, fit_label(fit));
                }
            });
            ui.end_row();

            ui.label(t("Zoom"));
            ui.add(
                egui::Slider::new(&mut e.framing.zoom, MIN_ZOOM..=MAX_ZOOM)
                    .logarithmic(true)
                    .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
            );
            ui.end_row();

            ui.label(t("Posição"));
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
                if ui.button(t("Centralizar")).clicked() {
                    e.framing.offset = [0.0, 0.0];
                }
            });
            ui.end_row();

            ui.label(t("Girar"));
            ui.horizontal(|ui| {
                if ui.button(t("90° para a esquerda")).clicked() {
                    e.framing.turns = (e.framing.turns + 3) % 4;
                }
                if ui.button(t("90° para a direita")).clicked() {
                    e.framing.turns = (e.framing.turns + 1) % 4;
                }
                ui.checkbox(&mut e.framing.mirror, t("Espelhar"));
            });
            ui.end_row();
        });

    let total = source.len();
    if total > 1 {
        ui.add_space(8.0);
        theme::section(
            ui,
            t("Trecho do GIF"),
            t("o que fica de fora não vai para o teclado"),
        );
        ui.horizontal(|ui| {
            let label = if e.playing { t("Pausar") } else { t("Tocar") };
            if ui.button(label).clicked() {
                e.playing = !e.playing;
                e.shown_since = Instant::now();
            }
            let mut at = e.at;
            let slider = egui::Slider::new(&mut at, 0..=total - 1).text(t("quadro"));
            if ui.add(slider).changed() {
                e.at = at;
                e.playing = false;
            }
        });
        ui.horizontal(|ui| {
            let mut first = e.start + 1;
            let mut last = e.end;
            ui.label(t("Do quadro"));
            ui.add(egui::DragValue::new(&mut first).range(1..=total));
            ui.label(t("ao"));
            ui.add(egui::DragValue::new(&mut last).range(1..=total));
            if ui.button(t("Começar aqui")).clicked() {
                first = e.at + 1;
            }
            if ui.button(t("Terminar aqui")).clicked() {
                last = e.at + 1;
            }
            if ui.button(t("Tudo")).clicked() {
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
            "{kept} de {total} quadros · {secs} s",
            kept = kept,
            total = total,
            secs = format!("{:.1}", f64::from(ms) / 1000.0)
        ));
    }

    ui.add_space(6.0);
    if ui
        .button(t("Desfazer ajustes"))
        .on_hover_text(t("Volta ao encaixe, sem zoom, giro, espelho nem corte"))
        .clicked()
    {
        e.framing = Framing::fit(e.framing.fit);
        e.start = 0;
        e.end = total;
        e.at = 0;
    }
}
