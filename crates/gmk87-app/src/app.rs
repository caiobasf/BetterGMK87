//! Janela principal: estado, barra de cima (o que está no teclado), barra de baixo (envio) e
//! navegação. As páginas ficam em `screens_page.rs`, `other_pages.rs` e `claude_page.rs`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText, Sense, Vec2};
use gmk87_proto::upload::Progress;
use gmk87_proto::{DeviceState, Fit, MAX_TOTAL_FRAMES};

use crate::claude::AppSettings;
use crate::hooks;
use crate::hotkey::{Hotkeys, Registered};
use crate::library::Library;
use crate::screens::{Layout, ScreenKind, Target};
use crate::screens_page::Draft;
use crate::sent::{layout_of, Screen, Sent};
use crate::status::{self, Usage};
use crate::statusline;
use crate::tray::Tray;
use crate::worker::{Conn, Event, Request, UploadJob, WorkerHandle};

/// Estimativa de envio, medida no spike S3: ~0,38 s apagando + ~2,3 s de dados por quadro.
const UPLOAD_SECS_PER_FRAME: f32 = 2.7;

pub const GREEN: Color32 = Color32::from_rgb(70, 190, 100);
pub const ORANGE: Color32 = Color32::from_rgb(230, 150, 40);
pub const RED: Color32 = Color32::from_rgb(225, 75, 70);
pub const BLUE: Color32 = Color32::from_rgb(90, 150, 230);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Screens,
    Clocks,
    Shortcuts,
    Claude,
}

impl Page {
    const ALL: [(Self, &'static str); 4] = [
        (Self::Screens, "Telas"),
        (Self::Clocks, "Relógios"),
        (Self::Shortcuts, "Atalhos"),
        (Self::Claude, "Claude Code"),
    ];
}

pub struct Busy {
    what: String,
    started: Instant,
    progress: Option<Progress>,
}

pub struct Message {
    pub ok: bool,
    pub text: String,
}

/// O que o `main` prepara antes de abrir a janela.
pub struct Startup {
    pub worker: WorkerHandle,
    pub settings: AppSettings,
    pub preload: [Option<PathBuf>; 2],
    pub tray: Option<Tray>,
    /// Vira `true` quando o usuário escolhe "Sair" na bandeja.
    pub quit: Arc<AtomicBool>,
    /// Este processo recebe os hooks (é o dono do pipe).
    pub owns_pipe: bool,
    /// Começar só com o ícone na bandeja.
    pub background: bool,
    /// Atalhos globais (ou o motivo de não haver).
    pub hotkeys: Result<Hotkeys, String>,
}

pub struct GmkApp {
    pub worker: WorkerHandle,
    pub settings: AppSettings,
    tray: Option<Tray>,
    quit: Arc<AtomicBool>,
    pub owns_pipe: bool,
    /// Quadros em que ainda é preciso esconder a janela (o eframe a mostra após o 1º quadro).
    hide_frames: u8,
    pub page: Page,
    pub claude_status: Option<String>,
    pub hooks_status: Result<hooks::Status, String>,
    pub statusline_status: Result<statusline::Status, String>,
    pub hotkeys: Result<Hotkeys, String>,
    pub registered: Registered,
    /// Últimos números da status line e a prévia da tela de status.
    pub usage: Option<Usage>,
    pub usage_texture: Option<egui::TextureHandle>,
    pub status_message: Option<String>,
    conn: Conn,
    state: Option<DeviceState>,
    /// Telas gravadas no teclado e a que aparece agora.
    pub layout: Layout,
    current: Option<Target>,
    /// As telas do teclado foram enviadas por este app (há cópia delas).
    pub recorded: bool,
    pub busy: Option<Busy>,
    pub message: Option<Message>,
    /// Lista que o usuário está montando para enviar.
    pub drafts: Vec<Draft>,
    pub next_draft_id: u64,
    /// O usuário já mexeu na lista (não trocar pela do teclado).
    pub edited: bool,
    pub library_rect: Option<egui::Rect>,
    pub fit: Fit,
    pub auto_reduce: bool,
    confirm_upload: bool,
    pub library: Library,
    pub clock: Instant,
    pub clock_steps: u8,
    /// Prévias dos relógios e para qual (passos, passo) foram feitas.
    pub clock_previews: Option<((u8, u8), Vec<egui::TextureHandle>)>,
}

impl GmkApp {
    pub fn new(cc: &eframe::CreationContext<'_>, startup: Startup) -> Self {
        let Startup {
            worker,
            settings,
            preload,
            tray,
            quit,
            owns_pipe,
            background,
            hotkeys,
        } = startup;
        let mut app = Self {
            worker,
            settings,
            tray,
            quit,
            owns_pipe,
            hide_frames: if background { 2 } else { 0 },
            page: Page::Screens,
            claude_status: None,
            hooks_status: Err(String::new()),
            statusline_status: Err(String::new()),
            hotkeys,
            registered: Vec::new(),
            usage: None,
            usage_texture: None,
            status_message: None,
            conn: Conn::Unknown,
            state: None,
            layout: Layout::default(),
            current: None,
            recorded: false,
            busy: None,
            message: None,
            drafts: Vec::new(),
            next_draft_id: 0,
            edited: false,
            library_rect: None,
            fit: Fit::Cover,
            auto_reduce: true,
            confirm_upload: false,
            library: Library::open(),
            clock: Instant::now(),
            clock_steps: 24,
            clock_previews: None,
        };
        for path in preload.into_iter().flatten() {
            app.add_file(path, &cc.egui_ctx);
        }
        app.register_shortcuts();
        app.refresh_hooks_status();
        app
    }

    pub fn register_shortcuts(&mut self) {
        self.registered = match &self.hotkeys {
            Ok(h) => h.set(&self.settings.shortcuts),
            Err(_) => Vec::new(),
        };
        for e in self.registered.iter().filter_map(|r| r.as_ref().err()) {
            tracing::warn!(error = %e, "atalho não registrado");
        }
    }

    pub fn save_settings(&mut self) {
        if let Err(e) = self.settings.save() {
            self.message = Some(Message {
                ok: false,
                text: format!("Não deu para salvar a configuração: {e}"),
            });
        }
        self.worker
            .send(Request::ClaudeSettings(self.settings.claude.clone()));
    }

    fn online(&self) -> bool {
        matches!(self.conn, Conn::Connected | Conn::Simulated)
    }

    /// Dá para trocar a tela?
    pub fn can_show(&self) -> bool {
        (self.online() || matches!(self.conn, Conn::Project { .. })) && self.busy.is_none()
    }

    /// Dá para enviar imagens?
    pub fn can_upload(&self) -> bool {
        (self.online() || matches!(self.conn, Conn::Project { upload: true, .. }))
            && self.busy.is_none()
    }

    fn uploading(&self) -> bool {
        self.busy.as_ref().is_some_and(|b| b.what == "Envio")
    }

    pub fn can_command(&self) -> bool {
        self.online() && self.busy.is_none()
    }

    fn on_layout(&mut self, layout: Layout, current: Option<Target>) {
        self.current = current;
        if layout == self.layout {
            return;
        }
        let dir = crate::sent::dir(self.conn == Conn::Simulated);
        self.recorded = Sent::layout(&dir).is_some_and(|l| l == layout);
        self.layout = layout;
        if !self.recorded || self.edited {
            return;
        }
        // Abre a lista com o que já está no teclado, para poder acrescentar ou tirar telas.
        if let Some(sent) = Sent::load(&dir) {
            self.drafts = sent
                .screens
                .into_iter()
                .map(|s| {
                    self.next_draft_id += 1;
                    Draft::from_screen(self.next_draft_id, s)
                })
                .collect();
        }
    }

    fn poll_events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.worker.events.try_recv() {
            match event {
                Event::Conn(conn) => {
                    if !matches!(conn, Conn::Connected | Conn::Simulated) {
                        self.state = None;
                        self.current = None;
                    }
                    self.conn = conn;
                }
                Event::State(state) => self.state = Some(state),
                Event::Config(config) => {
                    if let Some(state) = &mut self.state {
                        state.config = config;
                    }
                }
                Event::Layout(layout, current) => self.on_layout(layout, current),
                Event::Started(what) => {
                    self.busy = Some(Busy {
                        what,
                        started: Instant::now(),
                        progress: None,
                    });
                }
                Event::Progress(p) => {
                    if let Some(busy) = &mut self.busy {
                        busy.progress = Some(p);
                    }
                }
                Event::Finished { what, elapsed } => {
                    self.busy = None;
                    if what != "Leitura" {
                        self.message = Some(Message {
                            ok: true,
                            text: format!("{what}: pronto em {}", format_duration(elapsed)),
                        });
                    }
                }
                Event::Failed(text) => {
                    self.busy = None;
                    self.message = Some(Message { ok: false, text });
                }
                Event::Claude(text) => self.claude_status = Some(text),
                Event::Status(text) => self.status_message = Some(text),
                Event::Usage(usage) => {
                    let img = status::render(&usage, chrono::Local::now());
                    self.usage_texture = Some(texture(ctx, "status", &img));
                    self.usage = Some(usage);
                }
            }
        }
    }

    fn start_upload(&mut self) {
        let screens: Vec<Screen> = self.drafts.iter().filter_map(Draft::to_screen).collect();
        if screens.is_empty() || screens.len() != self.drafts.len() {
            return;
        }
        tracing::info!(layout = ?layout_of(&screens), "envio pedido");
        self.message = None;
        // Daqui em diante a lista é a do teclado.
        self.edited = false;
        self.worker.send(Request::Upload(Box::new(UploadJob {
            screens,
            show: Target::Screen(0),
        })));
    }

    // ---- partes da janela ----

    fn status_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("GMK87 Screen");
            ui.add_space(12.0);
            let (color, text) = match &self.conn {
                Conn::Unknown => (Color32::GRAY, "Procurando o teclado…".to_string()),
                Conn::Connected => (GREEN, "Conectado pelo cabo USB".to_string()),
                Conn::Simulated => (BLUE, "Teclado simulado (--sim)".to_string()),
                Conn::Receiver => (
                    ORANGE,
                    "Receptor 2.4 GHz encontrado: aperte uma tecla para acordar o teclado, ou use o cabo"
                        .to_string(),
                ),
                Conn::Project { wireless: true, .. } => (
                    GREEN,
                    "Conectado pelo 2.4 GHz, com o firmware do projeto".to_string(),
                ),
                Conn::Project { wireless: false, .. } => (
                    GREEN,
                    "Conectado pelo cabo, com o firmware do projeto".to_string(),
                ),
                Conn::Unsupported => (
                    ORANGE,
                    "Teclado sem a interface de configuração. Ligue pelo cabo USB.".to_string(),
                ),
                Conn::NotFound => (RED, "Teclado não encontrado".to_string()),
                Conn::Error(e) => (RED, format!("Erro ao procurar o teclado: {e}")),
            };
            let (dot, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 5.0, color);
            ui.label(text);
            if let Some(state) = &self.state {
                ui.weak(format!(
                    "· hora gravada: {}",
                    state.config.datetime_display()
                ));
            }
        });

        ui.horizontal_wrapped(|ui| {
            let enabled = self.can_command();
            let can_show = self.can_show();
            ui.label("Mostrar agora:");
            let screens = (0..self.layout.screens.len() as u8).map(Target::Screen);
            for target in std::iter::once(Target::Clock).chain(screens) {
                let text = self.layout.target_label(target);
                let button = egui::Button::selectable(self.current == Some(target), text);
                if ui.add_enabled(can_show, button).clicked() {
                    self.worker.send(Request::Show(target));
                }
            }
            ui.separator();
            if ui
                .add_enabled(enabled, egui::Button::new("Sincronizar hora"))
                .on_hover_text("Grava a hora do computador no teclado")
                .clicked()
            {
                self.worker.send(Request::SyncTime);
            }
            if ui
                .add_enabled(can_show, egui::Button::new("Ler de novo"))
                .clicked()
            {
                self.worker.send(Request::Refresh);
            }
            if self.busy.is_some() && !self.uploading() {
                ui.spinner();
            }
        });
    }

    fn send_panel(&mut self, ui: &mut egui::Ui, total: usize) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let over = total > MAX_TOTAL_FRAMES;
            let counter = RichText::new(format!(
                "{} tela(s) na lista · {total} / {MAX_TOTAL_FRAMES} quadros",
                self.drafts.len()
            ))
            .strong();
            ui.label(if over { counter.color(RED) } else { counter });
            if over {
                ui.colored_label(RED, "Passou do limite: tire telas ou reduza quadros.");
            }

            let loading = self.drafts.iter().any(|d| d.slot.is_loading());
            let broken = self.drafts.iter().any(|d| d.slot.error().is_some());
            let ready =
                self.can_upload() && !over && !loading && !broken && !self.drafts.is_empty();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let button = egui::Button::new(RichText::new("Enviar para o teclado").strong())
                    .min_size(Vec2::new(180.0, 30.0));
                let project = matches!(self.conn, Conn::Project { upload: true, .. });
                let hint = if matches!(self.conn, Conn::Project { upload: false, .. }) {
                    "Esta versão do firmware do projeto só troca de tela"
                } else if !project && !self.online() {
                    "Conecte o teclado pelo cabo USB"
                } else if self.drafts.is_empty() {
                    "Adicione pelo menos uma tela"
                } else if broken {
                    "Troque ou remova a tela com erro"
                } else if loading {
                    "Esperando as imagens carregarem"
                } else {
                    "Apaga as telas do teclado e grava as desta lista"
                };
                if ui
                    .add_enabled(ready, button)
                    .on_hover_text(hint)
                    .on_disabled_hover_text(hint)
                    .clicked()
                {
                    self.confirm_upload = true;
                }
                ui.weak(if project {
                    "só os quadros que mudaram são enviados".to_string()
                } else {
                    format!("≈ {:.0} s de envio", total as f32 * UPLOAD_SECS_PER_FRAME)
                });
            });
        });

        if let Some(busy) = self.busy.as_ref().filter(|b| b.what == "Envio") {
            let secs = busy.started.elapsed().as_secs_f32();
            let (fraction, text) = match busy.progress {
                None => (
                    0.0,
                    format!(
                        "Apagando a memória do teclado… {secs:.0} s (não desconecte o teclado)"
                    ),
                ),
                Some(p) => {
                    let f = p.fraction();
                    let rest = if f > 0.01 {
                        format!(" · faltam ~{:.0} s", secs / f * (1.0 - f))
                    } else {
                        String::new()
                    };
                    (
                        f,
                        format!(
                            "Enviando quadros: {:.0}%{rest} (não desconecte o teclado)",
                            f * 100.0
                        ),
                    )
                }
            };
            ui.add(egui::ProgressBar::new(fraction).text(text).animate(true));
        }

        if let Some(message) = &self.message {
            ui.colored_label(if message.ok { GREEN } else { RED }, &message.text);
        }
        ui.add_space(4.0);
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context, total: usize) {
        if !self.confirm_upload {
            return;
        }
        let simulated = self.conn == Conn::Simulated;
        let project = matches!(self.conn, Conn::Project { .. });
        let modal = egui::Modal::new(egui::Id::unique("confirm_upload")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading("Enviar para o teclado?");
            ui.add_space(6.0);
            ui.label(
                "O envio apaga todas as imagens que estão no teclado. Ele não deixa ler essas \
                 imagens de volta, então elas não podem ser recuperadas de lá.",
            );
            ui.label(if project {
                format!(
                    "{} tela(s), {total} quadros. Só os que mudaram são regravados, cerca de 1 s \
                     cada (fotos, uns 10 s); não desligue o teclado nesse tempo.",
                    self.drafts.len()
                )
            } else {
                format!(
                    "{} tela(s), {total} quadros. Leva cerca de {:.0} s; não desconecte o teclado \
                     nesse tempo.",
                    self.drafts.len(),
                    total as f32 * UPLOAD_SECS_PER_FRAME
                )
            });
            if simulated {
                ui.colored_label(BLUE, "Modo simulado: nada é gravado de verdade.");
            }
            ui.add_space(8.0);
            let mut choice = None;
            ui.horizontal(|ui| {
                if ui
                    .button(RichText::new("Apagar e enviar").strong())
                    .clicked()
                {
                    choice = Some(true);
                }
                if ui.button("Cancelar").clicked() {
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
                self.confirm_upload = false;
                self.start_upload();
            }
            Some(false) => self.confirm_upload = false,
            None => {}
        }
    }

    /// Há algo que só funciona com o app aberto? Então fechar a janela só a esconde.
    fn needs_background(&self) -> bool {
        self.settings.claude.enabled
            || !self.settings.shortcuts.is_empty()
            || self
                .layout
                .screens
                .iter()
                .any(|s| s.kind == ScreenKind::Clock)
    }

    fn handle_close(&mut self, ctx: &egui::Context) {
        if self.uploading() {
            // Fechar no meio do envio deixaria a tela sem imagens.
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.message = Some(Message {
                ok: false,
                text: "Espere o envio terminar antes de fechar.".into(),
            });
        } else if self.tray.is_some()
            && self.owns_pipe
            && self.needs_background()
            && !self.quit.load(Ordering::SeqCst)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            tracing::info!("janela escondida; o app continua na bandeja");
        }
    }
}

impl eframe::App for GmkApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_events(&ctx);
        self.handle_drops(&ctx);

        if self.hide_frames > 0 {
            self.hide_frames -= 1;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            ctx.request_repaint();
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            self.handle_close(&ctx);
        }

        let total = self.prepare_drafts(&ctx);

        egui::Panel::top("status").show(ui, |ui| {
            ui.add_space(4.0);
            self.status_panel(ui);
            ui.add_space(4.0);
        });
        egui::Panel::bottom("send").show(ui, |ui| self.send_panel(ui, total));
        egui::Panel::left("nav")
            .resizable(false)
            .default_size(130.0)
            .show(ui, |ui| {
                ui.add_space(6.0);
                for (page, label) in Page::ALL {
                    let text = RichText::new(label).size(16.0);
                    if ui.selectable_label(self.page == page, text).clicked() {
                        self.page = page;
                    }
                    ui.add_space(2.0);
                }
            });
        self.library_rect = None;
        if self.page == Page::Screens {
            egui::Panel::right("library")
                .resizable(true)
                .default_size(220.0)
                .show(ui, |ui| self.library_panel(ui, &ctx));
        }
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(self.page as u8)
                .auto_shrink([false, false])
                .show(ui, |ui| match self.page {
                    Page::Screens => self.screens_page(ui, &ctx),
                    Page::Clocks => self.clocks_page(ui, &ctx),
                    Page::Shortcuts => self.shortcuts_page(ui),
                    Page::Claude => self.claude_page(ui, &ctx),
                });
        });

        self.confirm_dialog(&ctx, total);

        // Anima as prévias e atualiza o tempo do envio.
        let next = if self.page == Page::Screens {
            self.drafts
                .iter()
                .filter(|d| d.slot.frames() > 1)
                .map(|d| u64::from(d.delay()))
                .min()
                .unwrap_or(1000)
        } else {
            1000
        };
        let next = if self.busy.is_some() {
            next.min(250)
        } else {
            next
        };
        ctx.request_repaint_after(Duration::from_millis(next));
    }
}

/// Textura com pixels nítidos ao ampliar, como na tela do teclado.
pub fn texture(ctx: &egui::Context, name: &str, img: &image::RgbImage) -> egui::TextureHandle {
    let size = [img.width() as usize, img.height() as usize];
    let image = egui::ColorImage::from_rgb(size, img.as_raw());
    ctx.load_texture(name, image, egui::TextureOptions::NEAREST)
}

pub fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn format_duration(d: Duration) -> String {
    let secs = d.as_secs_f32();
    if secs < 1.0 {
        format!("{} ms", d.as_millis())
    } else {
        format!("{secs:.1} s")
    }
}
