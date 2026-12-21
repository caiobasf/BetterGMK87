//! Content of a screen: chosen file, framing, clip, converted animation and preview.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;

use eframe::egui;
use gmk87_proto::{Animation, Fit, Framing, Source};

/// Result of a background load: the animation and how many frames the original has.
type Loaded = Result<(Animation, usize), String>;

/// Where the original frames come from, so they can be reframed.
pub enum Origin {
    File(PathBuf),
    /// No file (from a previous upload): the 240×135 frames from before the first edit.
    Frames(Arc<Source>),
}

#[derive(Default)]
pub struct Slot {
    path: Option<PathBuf>,
    /// Frames from a previous upload, the basis for reframing.
    base: Option<Arc<Source>>,
    framing: Framing,
    /// Clip of the original that goes to the keyboard (`None`: all of it).
    range: Option<Range<usize>>,
    /// Frames of the original, before clipping.
    raw_frames: usize,
    /// Chosen frames, already at 240×135.
    source: Option<Animation>,
    pending: Option<Receiver<Loaded>>,
    error: Option<String>,
    /// Frames that are actually sent (after reduction) and their textures.
    effective: Option<Animation>,
    textures: Vec<egui::TextureHandle>,
    /// Frame limit used to build `effective` (to know when to rebuild it).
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

    /// Chosen frames (1 while there is no image).
    pub fn source_frames(&self) -> usize {
        self.source.as_ref().map_or(1, Animation::len)
    }

    /// Frames of the original, before cutting the clip.
    pub fn raw_frames(&self) -> usize {
        self.raw_frames.max(self.source_frames())
    }

    pub fn has_image(&self) -> bool {
        self.source.is_some()
    }

    pub fn framing(&self) -> Framing {
        self.framing
    }

    /// Chosen clip of the original.
    pub fn range(&self) -> Range<usize> {
        self.range.clone().unwrap_or(0..self.raw_frames())
    }

    /// Has anything besides the fit changed (zoom, position, rotation, mirror or clip)?
    pub fn is_edited(&self) -> bool {
        !self.framing.is_plain() || self.range.is_some()
    }

    /// Where the editor gets the original frames from.
    pub fn origin(&self) -> Option<Origin> {
        match (&self.path, &self.base) {
            (Some(path), _) => Some(Origin::File(path.clone())),
            (None, Some(base)) => Some(Origin::Frames(base.clone())),
            (None, None) => None,
        }
    }

    /// Starts loading a file on another thread, with no edits.
    pub fn load(&mut self, path: PathBuf, fit: Fit, ctx: &egui::Context) {
        self.framing = Framing::fit(fit);
        self.range = None;
        self.base = None;
        self.path = Some(path);
        self.rebuild(ctx);
    }

    /// Ready-made animation (from the last upload's record).
    pub fn with_animation(animation: Animation) -> Self {
        Self {
            base: Some(Arc::new(Source::from_animation(&animation))),
            raw_frames: animation.len(),
            source: Some(animation),
            ..Self::default()
        }
    }

    /// Rebuilds with a different fit, keeping the rest of the edit.
    pub fn reload(&mut self, fit: Fit, ctx: &egui::Context) {
        if self.framing.fit != fit && self.origin().is_some() {
            self.framing.fit = fit;
            self.rebuild(ctx);
        }
    }

    /// Applies a framing and a clip, starting from the original frames already loaded.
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

    /// Rebuilds the animation from the file or the base, with the stored edit.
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

    /// Receives the load result, if it has arrived.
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
                self.error = Some("loading stopped without an answer".into());
                self.pending = None;
            }
        }
    }

    /// Builds the effective frames with at most `budget` frames (or all of them, with `None`).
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

    /// Animation that will be uploaded (black while there is no image).
    pub fn effective(&self) -> Option<&Animation> {
        self.effective.as_ref()
    }

    pub fn frames(&self) -> usize {
        self.textures.len()
    }

    /// Texture of the frame to show at instant `elapsed_ms`, using the keyboard's single delay.
    pub fn texture_at(&self, elapsed_ms: u64, delay_ms: u16) -> Option<&egui::TextureHandle> {
        if self.textures.is_empty() {
            return None;
        }
        let i = (elapsed_ms / u64::from(delay_ms.max(1))) as usize % self.textures.len();
        self.textures.get(i)
    }
}
