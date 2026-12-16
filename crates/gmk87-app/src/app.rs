//! Janela principal: menu de cima, teclado desenhado, barra de baixo (envio) e estado. As páginas ficam
//! em `lights_page.rs`, `keys_page.rs`, `screens_page.rs`, `other_pages.rs` e `claude_page.rs`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText, Sense, Vec2};
use gmk87_proto::lighting::{Lighting, Rgb};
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
use crate::{board, keycodes, theme};

/// Estimativa de envio, medida no spike S3: ~0,38 s apagando + ~2,3 s de dados por quadro.
const UPLOAD_SECS_PER_FRAME: f32 = 2.7;

pub use crate::theme::{BLUE, GREEN, ORANGE, RED};

/// Espera entre dois envios de luzes enquanto o usuário arrasta um controle.
const KEYBOARD_INTERVAL: Duration = Duration::from_millis(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Lights,
    Keys,
    Screens,
    Clocks,
    Shortcuts,
    Claude,
}

impl Page {
    const ALL: [(Self, &'static str); 6] = [
        (Self::Lights, "Luzes"),
        (Self::Keys, "Teclas"),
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
    /// Página inicial, pelo nome no menu.
    pub page: Option<String>,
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
    pub conn: Conn,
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
    /// Cor do pincel na pintura por tecla.
    pub paint: Rgb,
    /// Tecla escolhida e camada, na página "Teclas".
    pub key: Option<u8>,
    pub layer: u8,
    /// Funções lidas do teclado, por camada.
    pub keymap: Option<Vec<Vec<u16>>>,
    pub keyboard_error: Option<String>,
    /// Luzes ou teclas mudaram e ainda não foram mandadas nem salvas.
    pub keyboard_dirty: bool,
    keyboard_sent: Instant,
    keyboard_unsaved: bool,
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
            page,
        } = startup;
        theme::apply(&cc.egui_ctx);
        let mut app = Self {
            worker,
            settings,
            tray,
            quit,
            owns_pipe,
            hide_frames: if background { 2 } else { 0 },
            page: Page::ALL
                .into_iter()
                .find(|(_, name)| page.as_ref().is_some_and(|p| p.eq_ignore_ascii_case(name)))
                .map_or(Page::Lights, |(p, _)| p),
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
            paint: [0, 255, 255],
            key: None,
            layer: 0,
            keymap: None,
            keyboard_error: None,
            keyboard_dirty: false,
            keyboard_sent: Instant::now(),
            keyboard_unsaved: false,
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
                    if !matches!(conn, Conn::Project { .. }) {
                        self.keymap = None;
                    }
                    self.conn = conn;
                }
                Event::State(state) => {
                    if !self.settings.keyboard.lights_set {
                        let lights = Lighting::from_config(&state.config);
                        self.settings.keyboard.set_lighting(&lights);
                    }
                    self.state = Some(state);
                }
                Event::Lights(lights) if !self.settings.keyboard.lights_set => {
                    self.settings.keyboard.set_lighting(&lights);
                }
                Event::Lights(_) => {}
                Event::Keys(layers) => self.keymap = Some(layers),
                Event::Keyboard(result) => self.keyboard_error = result.err(),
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

    /// Estado da conexão: cor, texto curto e explicação.
    fn connection(&self) -> (Color32, &'static str, String) {
        match &self.conn {
            Conn::Unknown => (theme::MUTED, "Procurando…", String::new()),
            Conn::Connected => (
                GREEN,
                "Cabo USB",
                "Firmware original. Cor por tecla e troca de teclas precisam do firmware do projeto."
                    .into(),
            ),
            Conn::Simulated => (BLUE, "Simulado", "Nada vai para um teclado de verdade.".into()),
            Conn::Receiver => (
                ORANGE,
                "Teclado dormindo?",
                "O receptor 2.4 GHz está ligado. Aperte uma tecla para acordar o teclado, ou use o \
                 cabo."
                    .into(),
            ),
            Conn::Project { wireless, .. } => (
                GREEN,
                if *wireless { "Sem fio, 2.4 GHz" } else { "Cabo USB" },
                "Com o firmware do projeto.".into(),
            ),
            Conn::Unsupported => (ORANGE, "Use o cabo USB", "Interface não encontrada.".into()),
            Conn::NotFound => (RED, "Teclado não encontrado", String::new()),
            Conn::Error(e) => (RED, "Erro na busca", e.clone()),
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.set_min_height(42.0);
            ui.label(RichText::new("GMK87").font(theme::legend(22.0)));
            ui.add_space(14.0);
            ui.spacing_mut().item_spacing.x = 2.0;
            for (page, label) in Page::ALL {
                if theme::tab(ui, self.page == page, label).clicked() {
                    self.page = page;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (color, text, hint) = self.connection();
                let label = ui.label(RichText::new(text).color(theme::MUTED));
                if !hint.is_empty() {
                    label.on_hover_text(hint);
                }
                let (dot, _) = ui.allocate_exact_size(Vec2::new(18.0, 12.0), Sense::hover());
                ui.painter().circle_filled(dot.center(), 4.5, color);
                if self.busy.is_some() && !self.uploading() {
                    ui.spinner();
                }
            });
        });
    }

    /// O que aparece no teclado agora, e os comandos da tela.
    fn show_now(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            let can_show = self.can_show();
            ui.label("Mostrar agora");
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
                .add_enabled(self.can_command(), egui::Button::new("Sincronizar hora"))
                .on_hover_text("Grava a hora do computador no teclado")
                .on_disabled_hover_text("Só pelo cabo, com o firmware original")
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
        });
    }

    /// Imagem que está na tela do teclado, se o app a conhece.
    fn screen_texture(&self) -> Option<&egui::TextureHandle> {
        let Some(Target::Screen(i)) = self.current else {
            return None;
        };
        if !self.recorded || self.edited {
            return None;
        }
        self.drafts
            .get(usize::from(i))?
            .texture(self.clock.elapsed().as_millis() as u64)
    }

    /// O teclado desenhado, nas páginas em que ele é o controle.
    fn keyboard_view(&mut self, ui: &mut egui::Ui) {
        // Deixa espaço para os controles embaixo.
        let room = ui.ctx().content_rect().height() * 0.46;
        let width = ui
            .available_width()
            .min(1120.0)
            .min(room / board::height_for(1.0));
        let keys = self.page == Page::Keys;
        let (lights, layer) = (self.light_colors(), self.layer);
        let touch = {
            let label = |p: u8| keycodes::short(self.key_code(if keys { layer } else { 0 }, p));
            let changed = |p: u8| keys && self.settings.keyboard.remap(layer, p).is_some();
            let view = board::View {
                lights: &lights,
                labels: &label,
                selected: self.key.filter(|_| keys),
                changed: &changed,
                screen: self.screen_texture(),
                clock: chrono::Local::now().format("%H:%M").to_string(),
            };
            ui.vertical_centered(|ui| board::show(ui, width, &view))
                .inner
        };
        if touch.screen {
            self.page = Page::Screens;
        } else if keys {
            self.keys_touch(&touch);
        } else {
            self.lights_touch(&touch);
        }
    }

    /// Manda e salva luzes e teclas, sem uma mensagem por pixel arrastado.
    fn drive_keyboard(&mut self, ctx: &egui::Context) {
        if self.keyboard_dirty && self.keyboard_sent.elapsed() >= KEYBOARD_INTERVAL {
            self.keyboard_dirty = false;
            self.keyboard_unsaved = true;
            self.keyboard_sent = Instant::now();
            let settings = Box::new(self.settings.keyboard.clone());
            self.worker.send(Request::Keyboard(settings));
        }
        if self.keyboard_unsaved && !ctx.input(|i| i.pointer.any_down()) {
            self.keyboard_unsaved = false;
            if let Err(e) = self.settings.save() {
                self.keyboard_error = Some(format!("não deu para salvar a configuração: {e}"));
            }
        }
        if self.keyboard_dirty || self.keyboard_unsaved {
            ctx.request_repaint_after(KEYBOARD_INTERVAL);
        }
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
                let button =
                    theme::primary("Enviar para o teclado").min_size(Vec2::new(180.0, 34.0));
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
                if ui.add(theme::primary("Apagar e enviar")).clicked() {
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

        let space = |x, y| egui::Margin::symmetric(x, y);
        let bar = egui::Frame::new().fill(theme::PANEL);
        egui::Panel::top("menu")
            .frame(bar.inner_margin(space(20, 4)))
            .show(ui, |ui| self.top_bar(ui));
        if self.page == Page::Screens || self.busy.is_some() || self.message.is_some() {
            egui::Panel::bottom("send")
                .frame(bar.inner_margin(space(20, 6)))
                .show(ui, |ui| self.send_panel(ui, total));
        }
        let back = egui::Frame::new().fill(theme::BG);
        if matches!(self.page, Page::Lights | Page::Keys) {
            egui::Panel::top("teclado")
                .frame(back.inner_margin(space(20, 16)))
                .show_separator_line(false)
                .show(ui, |ui| self.keyboard_view(ui));
        }
        self.library_rect = None;
        if self.page == Page::Screens {
            egui::Panel::right("library")
                .resizable(true)
                .default_size(220.0)
                .show(ui, |ui| self.library_panel(ui, &ctx));
        }
        let page = back.inner_margin(space(20, 12));
        egui::CentralPanel::default().frame(page).show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(self.page as u8)
                .auto_shrink([false, false])
                .show(ui, |ui| match self.page {
                    Page::Lights => self.lights_page(ui),
                    Page::Keys => self.keys_page(ui),
                    Page::Screens => {
                        self.show_now(ui);
                        ui.add_space(6.0);
                        self.screens_page(ui, &ctx);
                    }
                    Page::Clocks => self.clocks_page(ui, &ctx),
                    Page::Shortcuts => self.shortcuts_page(ui),
                    Page::Claude => self.claude_page(ui, &ctx),
                });
        });

        self.confirm_dialog(&ctx, total);
        self.drive_keyboard(&ctx);

        // Anima as prévias e atualiza o tempo do envio.
        let next = if matches!(self.page, Page::Lights | Page::Keys) {
            33
        } else if self.page == Page::Screens {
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
