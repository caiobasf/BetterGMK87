//! Conteúdo de uma tela: arquivo escolhido, enquadramento, trecho, animação convertida e prévia.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;

use eframe::egui;
use gmk87_proto::{Animation, Fit, Framing, Source};

/// Resultado de um carregamento em segundo plano: a animação e quantos quadros tem o original.
type Loaded = Result<(Animation, usize), String>;

/// De onde vêm os quadros originais, para enquadrar de novo.
pub enum Origin {
    File(PathBuf),
    /// Sem arquivo (de um envio anterior): os quadros 240×135 de antes da primeira edição.
    Frames(Arc<Source>),
}

#[derive(Default)]
pub struct Slot {
    path: Option<PathBuf>,
    /// Quadros de um envio anterior, base para enquadrar de novo.
    base: Option<Arc<Source>>,
    framing: Framing,
    /// Trecho do original que vai para o teclado (`None`: todos).
    range: Option<Range<usize>>,
    /// Quadros do original, antes de cortar.
    raw_frames: usize,
    /// Quadros escolhidos, já em 240×135.
    source: Option<Animation>,
    pending: Option<Receiver<Loaded>>,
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

    /// Quadros escolhidos (1 enquanto não há imagem).
    pub fn source_frames(&self) -> usize {
        self.source.as_ref().map_or(1, Animation::len)
    }

    /// Quadros do original, antes de cortar o trecho.
    pub fn raw_frames(&self) -> usize {
        self.raw_frames.max(self.source_frames())
    }

    pub fn has_image(&self) -> bool {
        self.source.is_some()
    }

    pub fn framing(&self) -> Framing {
        self.framing
    }

    /// Trecho escolhido do original.
    pub fn range(&self) -> Range<usize> {
        self.range.clone().unwrap_or(0..self.raw_frames())
    }

    /// Mudou algo além do encaixe (zoom, posição, giro, espelho ou trecho)?
    pub fn is_edited(&self) -> bool {
        !self.framing.is_plain() || self.range.is_some()
    }

    /// De onde o editor tira os quadros originais.
    pub fn origin(&self) -> Option<Origin> {
        match (&self.path, &self.base) {
            (Some(path), _) => Some(Origin::File(path.clone())),
            (None, Some(base)) => Some(Origin::Frames(base.clone())),
            (None, None) => None,
        }
    }

    /// Começa a carregar um arquivo em outra thread, sem edição.
    pub fn load(&mut self, path: PathBuf, fit: Fit, ctx: &egui::Context) {
        self.framing = Framing::fit(fit);
        self.range = None;
        self.base = None;
        self.path = Some(path);
        self.rebuild(ctx);
    }

    /// Animação já pronta (do registro do último envio).
    pub fn with_animation(animation: Animation) -> Self {
        Self {
            base: Some(Arc::new(Source::from_animation(&animation))),
            raw_frames: animation.len(),
            source: Some(animation),
            ..Self::default()
        }
    }

    /// Monta de novo com outro encaixe, mantendo o resto da edição.
    pub fn reload(&mut self, fit: Fit, ctx: &egui::Context) {
        if self.framing.fit != fit && self.origin().is_some() {
            self.framing.fit = fit;
            self.rebuild(ctx);
        }
    }

    /// Aplica um enquadramento e um trecho, a partir dos quadros originais já carregados.
    pub fn apply(
        &mut self,
        source: Arc<Source>,
        framing: Framing,
        range: Range<usize>,
        ctx: &egui::Context,
    ) {
        let all = range.start == 0 && range.end >= source.len();
        self.framing = framing;
        self.range = (!all).then_some(range.clone());
        self.spawn(ctx, move || {
            let a = source
                .animation(range, &framing)
                .map_err(|e| e.to_string())?;
            Ok((a, source.len()))
        });
    }

    /// Refaz a animação a partir do arquivo ou da base, com a edição guardada.
    fn rebuild(&mut self, ctx: &egui::Context) {
        let (framing, range) = (self.framing, self.range.clone());
        match self.origin() {
            Some(Origin::File(path)) => self.spawn(ctx, move || {
                let source = Source::load(&path).map_err(|e| e.to_string())?;
                let range = range.unwrap_or(0..source.len());
                let a = source
                    .animation(range, &framing)
                    .map_err(|e| e.to_string())?;
                Ok((a, source.len()))
            }),
            Some(Origin::Frames(base)) => {
                let range = range.unwrap_or(0..base.len());
                self.apply(base, framing, range, ctx);
            }
            None => {}
        }
    }

    fn spawn(&mut self, ctx: &egui::Context, make: impl FnOnce() -> Loaded + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(make());
            ctx.request_repaint();
        });
        self.pending = Some(rx);
        self.error = None;
    }

    /// Recebe o resultado do carregamento, se chegou.
    pub fn poll(&mut self) {
        let Some(rx) = &self.pending else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok((animation, raw))) => {
                self.source = Some(animation);
                self.raw_frames = raw;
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
            .map(|(i, frame)| crate::app::texture(ctx, &format!("{name}-{i}"), frame))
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
