//! `BetterGMK87 export-board FOLDER`: renders the drawn keyboard to PNG, black and white.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{self, vec2, Color32, Rect};
use gmk87_proto::lighting::LEDS;

use crate::board::{self, BoardColor};
use crate::{keycodes, theme};

const WIDTH: f32 = 960.0;
const MARGIN: f32 = 32.0;
const SCALE: f32 = 2.0;
const COLORS: [(BoardColor, &str); 2] = [
    (BoardColor::Black, "keyboard-black.png"),
    (BoardColor::White, "keyboard-white.png"),
];

pub fn run(dir: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir)?;
    let result = Arc::new(std::sync::Mutex::new(Ok(())));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("export-board")
            .with_transparent(true)
            .with_inner_size(vec2(WIDTH + 2.0 * MARGIN, board::height_for(WIDTH) + 2.0 * MARGIN)),
        ..Default::default()
    };
    let app = Export {
        dir: dir.to_path_buf(),
        step: 0,
        frames: 0,
        waiting: false,
        board: Rect::NOTHING,
        result: result.clone(),
        shot: Arc::default(),
    };
    eframe::run_native(
        "export-board",
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx, theme::Appearance::default());
            cc.egui_ctx.set_pixels_per_point(SCALE);
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    let outcome = std::mem::replace(&mut *result.lock().unwrap(), Ok(()));
    outcome
}

struct Export {
    dir: PathBuf,
    step: usize,
    frames: u32,
    waiting: bool,
    board: Rect,
    result: Arc<std::sync::Mutex<anyhow::Result<()>>>,
    shot: Arc<std::sync::Mutex<Option<Arc<egui::ColorImage>>>>,
}

impl Export {
    fn save(&mut self, ctx: &egui::Context, image: &egui::ColorImage) {
        let scale = image.width() as f32 / ctx.content_rect().width();
        let area = self.board.expand(MARGIN * 0.75).intersect(ctx.content_rect());
        let crop = image.region(&area, Some(scale));
        let mut out = image::RgbaImage::new(crop.width() as u32, crop.height() as u32);
        for (px, c) in out.pixels_mut().zip(crop.pixels().iter()) {
            let [r, g, b, a] = c.to_srgba_unmultiplied();
            *px = image::Rgba([r, g, b, a]);
        }
        let path = self.dir.join(COLORS[self.step].1);
        if let Err(e) = out.save(&path) {
            *self.result.lock().unwrap() = Err(e.into());
        } else {
            println!("written {}", path.display());
        }
    }
}

impl eframe::App for Export {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let lights = [Color32::BLACK; LEDS];
        let label = |p: u8| keycodes::short(keycodes::FACTORY[usize::from(p)]);
        let none = |_: u8| false;
        let view = board::View {
            lights: &lights,
            labels: &label,
            selected: None,
            locked: false,
            changed: &none,
            held: &none,
            screen: None,
            clock: "12:00".into(),
            side: None,
            white: COLORS[self.step.min(1)].0.is_white(),
            still: false,
            knob_turn: 0.0,
        };
        ui.add_space(MARGIN);
        let top_left = ui.horizontal(|ui| {
            ui.add_space(MARGIN);
            let origin = ui.next_widget_position();
            board::show(ui, WIDTH, &view);
            origin
        });
        self.board = Rect::from_min_size(top_left.inner, vec2(WIDTH, board::height_for(WIDTH)));

        let shot = self.shot.lock().unwrap().take();
        if let Some(image) = shot {
            self.save(&ctx, &image);
            self.waiting = false;
            self.frames = 0;
            self.step += 1;
            if self.step >= COLORS.len() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        } else if !self.waiting {
            let need = vec2(WIDTH + 2.0 * MARGIN, board::height_for(WIDTH) + 2.0 * MARGIN);
            let have = ctx.content_rect().size();
            if (have.x - need.x).abs() > 1.0 || (have.y - need.y).abs() > 1.0 {
                self.frames = 0;
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(need));
            } else {
                self.frames += 1;
            }
            if self.frames > 4 {
                self.waiting = true;
                let slot = self.shot.clone();
                ctx.request_screenshot(move |image| *slot.lock().unwrap() = Some(image));
            }
        }
        ctx.request_repaint();
    }
}
