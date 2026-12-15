//! Conteúdo de uma tela: arquivo escolhido, animação convertida e prévia.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use eframe::egui;
use gmk87_proto::{Animation, Fit, LoadOptions};

/// Resultado de um carregamento em segundo plano.
struct Pending {
    rx: Receiver<Result<Animation, String>>,
}

#[derive(Default)]
pub struct Slot {
    path: Option<PathBuf>,
    /// Todos os quadros do arquivo, já em 240×135.
    source: Option<Animation>,
    pending: Option<Pending>,
    error: Option<String>,
    /// Quadros que vão de fato (depois de reduzir) e as texturas deles.
    effective: Option<Animation>,
    textures: Vec<egui::TextureHandle>,
    /// Limite de quadros usado para montar `effective` (para saber quando refazer).
    built_for: Option<usize>,
}

impl Slot {
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn is_loading(&self) -> bool {
        self.pending.is_some()
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Quadros do arquivo original (1 enquanto não há imagem).
    pub fn source_frames(&self) -> usize {
        self.source.as_ref().map_or(1, Animation::len)
    }

    pub fn has_image(&self) -> bool {
        self.source.is_some()
    }

    /// Começa a carregar um arquivo em outra thread.
    pub fn load(&mut self, path: PathBuf, fit: Fit, ctx: &egui::Context) {
        let p = path.clone();
        self.generate(ctx, move || {
            let options = LoadOptions {
                fit,
                max_frames: None,
            };
            Animation::load(&p, options).map_err(|e| e.to_string())
        });
        self.path = Some(path);
    }

    /// Monta a animação em outra thread, sem arquivo.
    pub fn generate(
        &mut self,
        ctx: &egui::Context,
        make: impl FnOnce() -> Result<Animation, String> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(make());
            ctx.request_repaint();
        });
        self.path = None;
        self.pending = Some(Pending { rx });
        self.error = None;
    }

    /// Animação já pronta (do registro do último envio).
    pub fn with_animation(animation: Animation) -> Self {
        Self {
            source: Some(animation),
            ..Self::default()
        }
    }

    /// Recarrega o mesmo arquivo (por exemplo, com outro ajuste).
    pub fn reload(&mut self, fit: Fit, ctx: &egui::Context) {
        if let Some(path) = self.path.clone() {
            self.load(path, fit, ctx);
        }
    }

    /// Recebe o resultado do carregamento, se chegou.
    pub fn poll(&mut self) {
        let Some(pending) = &self.pending else {
            return;
        };
        match pending.rx.try_recv() {
            Ok(Ok(animation)) => {
                self.source = Some(animation);
                self.error = None;
                self.pending = None;
                self.built_for = None;
            }
            Ok(Err(e)) => {
                self.error = Some(e);
                self.source = None;
                self.effective = None;
                self.textures.clear();
                self.pending = None;
                self.built_for = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error = Some("o carregamento parou sem resposta".into());
                self.pending = None;
            }
        }
    }

    /// Monta os quadros efetivos com no máximo `budget` quadros (ou todos, com `None`).
    pub fn prepare(&mut self, budget: Option<usize>, ctx: &egui::Context, name: &str) {
        let key = budget.unwrap_or(usize::MAX);
        if self.built_for == Some(key) {
            return;
        }
        self.built_for = Some(key);
        let mut animation = self
            .source
            .clone()
            .unwrap_or_else(|| Animation::solid([0, 0, 0]));
        if let Some(b) = budget {
            animation.decimate(b);
        }
        self.textures = animation
            .frames()
            .iter()
            .enumerate()
            .map(|(i, frame)| {
                let image = egui::ColorImage::from_rgb(
                    [frame.width() as usize, frame.height() as usize],
                    frame.as_raw(),
                );
                // Pixels nítidos ao ampliar, como na tela do teclado.
                ctx.load_texture(format!("{name}-{i}"), image, egui::TextureOptions::NEAREST)
            })
            .collect();
        self.effective = Some(animation);
    }

    /// Animação que será enviada (preta enquanto não há imagem).
    pub fn effective(&self) -> Option<&Animation> {
        self.effective.as_ref()
    }

    pub fn frames(&self) -> usize {
        self.textures.len()
    }

    /// Textura do quadro a mostrar no instante `elapsed_ms`, com o delay único do teclado.
    pub fn texture_at(&self, elapsed_ms: u64, delay_ms: u16) -> Option<&egui::TextureHandle> {
        if self.textures.is_empty() {
            return None;
        }
        let i = (elapsed_ms / u64::from(delay_ms.max(1))) as usize % self.textures.len();
        self.textures.get(i)
    }
}
