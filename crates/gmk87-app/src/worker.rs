//! Thread que conversa com o teclado. A interface só manda pedidos e recebe eventos, para
//! nunca travar esperando o USB.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use chrono::Local;
use gmk87_proto::lighting::{self, Lighting, Rgb, LEDS, PER_KEY};
use gmk87_proto::mock::SimulatedKeyboard;
use gmk87_proto::project_upload::{upload_frames, FrameWrite};
use gmk87_proto::upload::{Progress, UploadRequest};
use gmk87_proto::via::read_backup;
use gmk87_proto::{
    list_interfaces, open_keyboard, open_project, project, Animation, Config, DeviceState,
    DisplayMode, Error, Keyboard, ListFilter, Packet, Transport, DEFAULT_FRAME_DELAY_MS,
    MAX_TOTAL_FRAMES, MAX_WRITABLE_REVISION, MIN_FRAME_DELAY_MS, PRODUCT_ID,
};
use tracing::{debug, info, warn};

use crate::autoswitch::{AutoSwitch, Poll};
use crate::claude::{AppSettings, ClaudeSettings, ClaudeState};
use crate::keyboard_settings::{KeyboardSettings, Remap};
use crate::screens::{Layout, ScreenKind, Target};
use crate::sent::{frame_data, layout_of, Screen, Sent, Stored};
use crate::shortcuts::Action;
use crate::status::{self, Usage};

/// De quanto em quanto tempo procurar o teclado quando nada está acontecendo.
const PROBE_INTERVAL: Duration = Duration::from_secs(2);

/// Intervalo entre perguntas "você é o firmware do projeto?" quando o teclado não responde.
const IDENTIFY_INTERVAL: Duration = Duration::from_secs(10);

/// Depois deste tempo sem falar com o teclado sem fio, confere a tela antes de confiar nela: ele
/// pode ter religado e voltado à configuração inicial. Só quando chega um estado do Claude, para
/// não impedir o teclado de dormir.
const PROJECT_STALE: Duration = Duration::from_secs(15);

/// Depois do atalho de teclado, as trocas automáticas esperam este tempo.
const HOTKEY_HOLD: Duration = Duration::from_secs(30);

/// Pedido da interface.
pub enum Request {
    /// Lê informações e configuração.
    Refresh,
    SyncTime,
    Show(Target),
    Upload(Box<UploadJob>),
    /// Estado vindo dos hooks do Claude Code (`hook` é o evento de origem, para o log).
    Claude {
        state: ClaudeState,
        hook: Option<String>,
    },
    /// Nova configuração da integração.
    ClaudeSettings(ClaudeSettings),
    /// Números novos da status line.
    Usage(Usage),
    /// Mandar a tela de status agora (botão na interface).
    StatusNow,
    /// Atalho global.
    Shortcut(Action),
    /// Luzes e teclas escolhidas; só o que mudou vai para o teclado.
    Keyboard(Box<KeyboardSettings>),
    ReadKeys,
}

/// Tudo o que um envio precisa, já convertido. Regrava todas as telas do teclado.
pub struct UploadJob {
    pub screens: Vec<Screen>,
    /// O que mostrar ao terminar.
    pub show: Target,
}

/// Situação da conexão.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Conn {
    /// Ainda não procurou.
    Unknown,
    /// Interface de configuração presente (cabo USB).
    Connected,
    /// Só o receptor 2.4G está ligado, e o teclado não respondeu como firmware do projeto.
    Receiver,
    /// Firmware do projeto: troca de tela (e, nas versões que aceitam, envio de imagens) pelo 2.4G
    /// ou pelo cabo.
    Project {
        wireless: bool,
        upload: bool,
        /// Ajuste completo das luzes, com cor por tecla.
        lights: bool,
    },
    /// Há um aparelho do fabricante, mas sem a interface de configuração.
    Unsupported,
    NotFound,
    Simulated,
    /// A busca por aparelhos HID falhou.
    Error(String),
}

/// O que a thread conta para a interface.
pub enum Event {
    Conn(Conn),
    State(DeviceState),
    Config(Config),
    /// Telas que estão no teclado e qual aparece agora.
    Layout(Layout, Option<Target>),
    /// Começou uma operação.
    Started(String),
    Progress(Progress),
    Finished {
        what: String,
        elapsed: Duration,
    },
    Failed(String),
    /// Texto curto sobre a integração com o Claude Code (último estado, troca feita/adiada).
    Claude(String),
    /// Números novos da status line.
    Usage(Usage),
    /// Texto curto sobre a tela de status.
    Status(String),
    /// Luzes que o teclado já tinha ao conectar.
    Lights(Lighting),
    /// Função de cada tecla, por camada.
    Keys(Vec<Vec<u16>>),
    /// Resultado da última aplicação de luzes e teclas.
    Keyboard(Result<(), String>),
}

/// Ponta da interface: manda pedidos, recebe eventos.
pub struct WorkerHandle {
    tx: Sender<Request>,
    pub events: Receiver<Event>,
}

impl WorkerHandle {
    /// Para outras threads (o servidor do pipe) mandarem pedidos direto, sem passar pela janela.
    pub fn sender(&self) -> Sender<Request> {
        self.tx.clone()
    }

    pub fn send(&self, request: Request) {
        if self.tx.send(request).is_err() {
            warn!("thread do teclado terminou; pedido ignorado");
        }
    }
}

/// Inicia a thread. `notify` é chamado a cada evento (para redesenhar a janela).
pub fn spawn(
    simulated: bool,
    settings: &AppSettings,
    notify: impl Fn() + Send + 'static,
) -> WorkerHandle {
    let (tx, rx) = mpsc::channel();
    let (etx, events) = mpsc::channel();
    let sent_dir = crate::sent::dir(simulated);
    let backend = if simulated {
        Backend::Sim(SlowTransport::new(simulated_keyboard(&sent_dir)))
    } else {
        Backend::Hid
    };
    let status_last = last_status_upload(&sent_dir);
    let (claude, keyboard) = (settings.claude.clone(), settings.keyboard.clone());
    thread::Builder::new()
        .name("gmk87-teclado".into())
        .spawn(move || {
            Worker {
                backend,
                conn: Conn::Unknown,
                events: etx,
                notify: Box::new(notify),
                auto: AutoSwitch::new(claude),
                layout: Layout::default(),
                current: None,
                clock_tried: None,
                last_state: None,
                usage: None,
                status_last,
                sent_dir,
                plain: None,
                identified_at: None,
                project_io: None,
                keyboard,
                applied: Applied::default(),
                keyboard_due: None,
            }
            .run(rx)
        })
        .expect("não deu para criar a thread do teclado");
    WorkerHandle { tx, events }
}

/// Teclado simulado que "lembra" do último envio, como o real.
fn simulated_keyboard(sent_dir: &std::path::Path) -> SimulatedKeyboard {
    let mut sim = SimulatedKeyboard::default();
    if let Some((a, b)) = Sent::layout(sent_dir).and_then(|l| l.upload_counts()) {
        let mut config = Config::from_bytes(sim.config);
        config.set_frame_counts(a, b);
        config.set_display_mode(DisplayMode::Slot0);
        sim.config = *config.as_bytes();
    }
    sim
}

enum Backend {
    /// Abre a interface HID a cada operação e fecha no fim.
    Hid,
    Sim(SlowTransport<SimulatedKeyboard>),
}

struct Worker {
    backend: Backend,
    conn: Conn,
    events: Sender<Event>,
    notify: Box<dyn Fn() + Send>,
    auto: AutoSwitch,
    /// Telas gravadas no teclado.
    layout: Layout,
    /// O que a tela mostra (e o passo, se for um relógio do app), segundo a última config.
    current: Option<(Target, u8)>,
    /// Último passo de relógio tentado, para não repetir uma gravação que falhou.
    clock_tried: Option<(Target, u8)>,
    last_state: Option<ClaudeState>,
    /// Últimos números da status line.
    usage: Option<Usage>,
    /// Último envio da tela de status e os números que ela mostrava.
    status_last: Option<(Instant, Usage)>,
    /// Onde fica a cópia do último envio.
    sent_dir: PathBuf,
    /// Conexão em que o teclado respondeu que **não** é o firmware do projeto.
    plain: Option<Conn>,
    /// Última pergunta de identificação.
    identified_at: Option<Instant>,
    /// Última conversa que deu certo com o firmware do projeto.
    project_io: Option<Instant>,
    /// Luzes e teclas que o usuário quer.
    keyboard: KeyboardSettings,
    applied: Applied,
    /// Quando aplicar o que mudou.
    keyboard_due: Option<Instant>,
}

/// O que já foi mandado nesta conexão.
#[derive(Default)]
struct Applied {
    lighting: Option<Lighting>,
    key_colors: Option<[Rgb; LEDS]>,
    remaps: Vec<Remap>,
}

/// Quando foi o último envio da tela de status (pela data do registro), para não reenviar
/// logo depois de o app abrir de novo.
fn last_status_upload(dir: &std::path::Path) -> Option<(Instant, Usage)> {
    let sent_status = Sent::layout(dir)?
        .screens
        .iter()
        .any(|s| s.kind == ScreenKind::Status);
    if !sent_status {
        return None;
    }
    let modified = std::fs::metadata(dir.join("meta.json"))
        .ok()?
        .modified()
        .ok()?;
    let age = modified.elapsed().unwrap_or_default();
    Some((Instant::now().checked_sub(age)?, Usage::default()))
}

impl Worker {
    fn run(mut self, rx: Receiver<Request>) {
        self.probe();
        let mut next_probe = Instant::now() + PROBE_INTERVAL;
        loop {
            let now = Instant::now();
            let mut wait = next_probe.saturating_duration_since(now);
            if let Some(d) = self.auto.next_wake(now) {
                wait = wait.min(d);
            }
            if let Some(due) = self.keyboard_due.filter(|_| self.can_show()) {
                wait = wait.min(due.saturating_duration_since(now));
            }
            match rx.recv_timeout(wait) {
                Ok(request) => {
                    self.handle(request);
                    // Arrastar um controle manda muitos pedidos: só o último estado importa.
                    while let Ok(request) = rx.try_recv() {
                        self.handle(request);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if Instant::now() >= next_probe {
                self.probe();
                next_probe = Instant::now() + PROBE_INTERVAL;
            }
            self.drive_auto();
            self.drive_clock();
            self.drive_keyboard();
        }
    }

    fn emit(&self, event: Event) {
        let _ = self.events.send(event);
        (self.notify)();
    }

    fn set_conn(&mut self, conn: Conn) -> bool {
        if self.conn == conn {
            return false;
        }
        info!(?conn, "conexão");
        self.conn = conn.clone();
        self.emit(Event::Conn(conn));
        self.reapply_keyboard();
        true
    }

    /// Só lista interfaces (não abre nada). Ao conectar, lê o estado uma vez.
    fn probe(&mut self) {
        let mut newer = false;
        let conn = match &self.backend {
            Backend::Sim(_) => Conn::Simulated,
            Backend::Hid => match list_interfaces(ListFilter::Vendor) {
                Ok(list)
                    if list
                        .iter()
                        .any(|i| i.is_config_interface() && i.revision > MAX_WRITABLE_REVISION) =>
                {
                    newer = true;
                    Conn::Connected
                }
                Ok(list) if list.iter().any(|i| i.is_config_interface()) => Conn::Connected,
                // Sem usage page preenchido, a interface 3 do PID do cabo também serve.
                Ok(list)
                    if list.iter().any(|i| {
                        i.product_id == PRODUCT_ID
                            && i.usage_page == 0
                            && i.interface_number == gmk87_proto::CONFIG_INTERFACE
                    }) =>
                {
                    Conn::Connected
                }
                Ok(list) if list.iter().any(|i| i.is_receiver()) => Conn::Receiver,
                Ok(list) if !list.is_empty() => Conn::Unsupported,
                Ok(_) => Conn::NotFound,
                Err(e) => Conn::Error(e.to_string()),
            },
        };
        if newer || conn == Conn::Receiver {
            return self.probe_project(conn);
        }
        self.plain = None;
        let changed = self.set_conn(conn);
        if changed && matches!(self.conn, Conn::Connected | Conn::Simulated) {
            self.handle(Request::Refresh);
        }
    }

    /// Receptor 2.4G ou firmware novo no cabo: pode ser o do projeto. Pergunta uma vez por conexão;
    /// se o teclado estiver dormindo, de novo a cada [`IDENTIFY_INTERVAL`].
    fn probe_project(&mut self, base: Conn) {
        let wireless = base == Conn::Receiver;
        let known = matches!(self.conn, Conn::Project { wireless: w, .. } if w == wireless);
        if known || self.plain.as_ref() == Some(&base) {
            return;
        }
        if self.conn != base {
            // Conexão nova: pergunta já.
            self.identified_at = None;
        }
        let now = Instant::now();
        if self
            .identified_at
            .is_some_and(|t| now < t + IDENTIFY_INTERVAL)
        {
            return;
        }
        self.identified_at = Some(now);
        self.plain = None;
        match open_project(wireless).and_then(|mut p| project::identify(&mut p)) {
            Ok(info) => {
                info!(version = info.version, wireless, "firmware do projeto");
                self.set_conn(Conn::Project {
                    wireless,
                    upload: info.can_upload,
                    lights: info.can_light,
                });
                self.project_io = Some(Instant::now());
                self.publish(info.config);
                self.read_keyboard(info.can_light);
            }
            Err(e) => {
                debug!(error = %e, ?base, "não é o firmware do projeto, ou não respondeu");
                if matches!(e, Error::NotProjectFirmware) {
                    self.plain = Some(base.clone());
                }
                if self.set_conn(base) && self.conn == Conn::Connected {
                    self.handle(Request::Refresh);
                }
            }
        }
    }

    fn is_project(&self) -> bool {
        matches!(self.conn, Conn::Project { .. })
    }

    /// Dá para trocar a tela agora?
    fn can_show(&self) -> bool {
        self.is_project() || matches!(self.conn, Conn::Connected | Conn::Simulated)
    }

    fn publish(&mut self, config: Config) {
        let event = Event::Config(config);
        self.track(&event);
        self.emit(event);
    }

    /// Lê do firmware do projeto o que a tela mostra.
    fn project_config(&mut self) -> gmk87_proto::Result<Config> {
        let Conn::Project { wireless, .. } = self.conn else {
            return Err(Error::NotProjectFirmware);
        };
        let result = open_project(wireless).and_then(|mut p| project::identify(&mut p));
        self.note_project(result.map(|i| i.config))
    }

    /// Anota o resultado de uma conversa com o firmware do projeto. Se quem respondeu foi outro
    /// firmware (o teclado voltou ao original), a conexão deixa de valer como tal.
    fn note_project<R>(&mut self, result: gmk87_proto::Result<R>) -> gmk87_proto::Result<R> {
        match &result {
            Ok(_) => self.project_io = Some(Instant::now()),
            Err(Error::NotProjectFirmware) => {
                let base = if matches!(self.conn, Conn::Project { wireless: true, .. }) {
                    Conn::Receiver
                } else {
                    Conn::Connected
                };
                self.plain = Some(base.clone());
                self.set_conn(base);
            }
            Err(_) => {}
        }
        result
    }

    /// Mostra uma tela já gravada, pelo caminho que a conexão permite.
    fn show(&mut self, target: Target) -> gmk87_proto::Result<Config> {
        let layout = self.layout.clone();
        let Conn::Project { wireless, .. } = self.conn else {
            return self.with_keyboard(|kb| show_target(kb, &layout, target));
        };
        let step = match target {
            Target::Screen(i) => layout.step_now(i),
            Target::Clock => 0,
        };
        let result = open_project(wireless).and_then(|mut port| {
            let mut config = project::identify(&mut port)?.config;
            layout.place(&mut config, target, step)?;
            if config.frame_delay_ms() < MIN_FRAME_DELAY_MS {
                config.set_frame_delay_ms(DEFAULT_FRAME_DELAY_MS)?;
            }
            project::show(&mut port, &config)?;
            Ok(config)
        });
        self.note_project(result)
    }

    /// Dá para enviar imagens agora?
    fn can_upload(&self) -> bool {
        matches!(
            self.conn,
            Conn::Connected | Conn::Simulated | Conn::Project { upload: true, .. }
        )
    }

    /// Envio pelo firmware do projeto: só os quadros diferentes dos que já estão no teclado.
    fn project_upload(
        &mut self,
        screens: Vec<Screen>,
        show: Target,
    ) -> gmk87_proto::Result<Config> {
        let Conn::Project {
            wireless,
            upload: true,
            ..
        } = self.conn
        else {
            return Err(Error::InvalidValue(
                "esta versão do firmware do projeto só troca de tela".into(),
            ));
        };
        let frames = frame_data(&screens);
        if frames.is_empty() {
            return Err(Error::NoFrames);
        }
        if frames.len() > MAX_TOTAL_FRAMES {
            return Err(Error::TooManyFrames {
                total: frames.len(),
                max: MAX_TOTAL_FRAMES,
            });
        }
        let mut stored = Stored::load(&self.sent_dir);
        let changed: Vec<usize> = (0..frames.len())
            .filter(|&i| !stored.has(i, &frames[i]))
            .collect();
        let (all, new) = (frames.len(), changed.len());
        info!(all, new, wireless, "envio pelo firmware do projeto");
        if !changed.is_empty() {
            let writes: Vec<FrameWrite> = changed
                .iter()
                .map(|&i| FrameWrite {
                    index: i as u8,
                    pixels: &frames[i],
                })
                .collect();
            // Até terminar, não se sabe o que há nesses quadros.
            stored.forget(&changed);
            stored.save(&self.sent_dir);
            let mut done = 0.0;
            let mut last = 0;
            let total = changed.len() * 1000;
            let result = open_project(wireless).and_then(|mut port| {
                upload_frames(&mut port, &writes, |p| {
                    done = p;
                    let sent = (p * 1000.0) as usize;
                    if sent > last + total / 200 || sent == total {
                        last = sent;
                        self.emit(Event::Progress(Progress { sent, total }));
                    }
                })
            });
            for &i in &changed[..(done as usize).min(new)] {
                stored.put(i, &frames[i]);
            }
            stored.save(&self.sent_dir);
            self.note_project(result)?;
        }
        self.layout = layout_of(&screens);
        let sent = Sent {
            screens,
            sent_at: Local::now().format("%d/%m %H:%M").to_string(),
        };
        if let Err(e) = sent.save(&self.sent_dir) {
            warn!(error = %e, "não deu para guardar a cópia do envio");
        }
        self.show(show)
    }

    fn handle(&mut self, request: Request) {
        let request = match request {
            Request::Claude { state, hook } => return self.on_claude(state, hook),
            Request::ClaudeSettings(settings) => {
                info!(?settings, "integração com o Claude Code");
                self.auto.set_settings(settings);
                return;
            }
            Request::Usage(usage) => return self.on_usage(usage),
            Request::StatusNow => return self.refresh_status(true),
            Request::Shortcut(action) => return self.on_shortcut(action),
            Request::Keyboard(settings) => {
                self.keyboard = *settings;
                // No firmware original cada ajuste é gravado na flash: espera o usuário parar.
                let wait = if self.conn == Conn::Connected { 700 } else { 0 };
                self.keyboard_due = Some(Instant::now() + Duration::from_millis(wait));
                return;
            }
            Request::ReadKeys => return self.read_keyboard(false),
            Request::Show(target) => {
                // Escolha manual vale até o estado do Claude mudar.
                self.auto.choose_manually();
                Request::Show(target)
            }
            other => other,
        };
        let started = Instant::now();
        let what = match &request {
            Request::Refresh => "Leitura".to_string(),
            Request::SyncTime => "Acerto da hora".to_string(),
            Request::Show(target) => self.layout.target_label(*target),
            Request::Upload(_) => "Envio".to_string(),
            _ => unreachable!(),
        };
        let writes = !matches!(request, Request::Refresh);
        self.emit(Event::Started(what.clone()));

        let events = self.events.clone();
        let sent_dir = self.sent_dir.clone();
        let result = match request {
            Request::Show(target) => self.show(target).map(Event::Config),
            Request::Refresh if self.is_project() => self.project_config().map(Event::Config),
            Request::Upload(job) if self.is_project() => self
                .project_upload(job.screens, job.show)
                .map(Event::Config),
            _ if self.is_project() => Err(Error::InvalidValue(
                "acertar a hora ainda não funciona com o firmware do projeto".into(),
            )),
            request => self.with_keyboard(|kb| match request {
                Request::Refresh => kb.read_state().map(Event::State),
                Request::SyncTime => kb.sync_time(Local::now().naive_local()).map(Event::Config),
                Request::Upload(job) => {
                    let UploadJob { screens, show } = *job;
                    // Se falhar no meio, não se sabe o que ficou.
                    Stored::unknown().save(&sent_dir);
                    let (first, rest) = join_screens(&screens)?;
                    let request = UploadRequest {
                        slot0: &first,
                        slot1: &rest,
                        delay_ms: screens[0].delay_ms,
                        show: match show {
                            Target::Clock => DisplayMode::Clock,
                            Target::Screen(_) => DisplayMode::Slot0,
                        },
                    };
                    // Um evento por ~0,5% basta; são dezenas de milhares de pacotes.
                    let mut last = usize::MAX;
                    kb.upload(&request, Local::now().naive_local(), |p| {
                        let step = (p.fraction() * 200.0) as usize;
                        if step != last || p.sent == p.total {
                            last = step;
                            let _ = events.send(Event::Progress(p));
                        }
                    })?;
                    let layout = layout_of(&screens);
                    let sent = Sent {
                        screens,
                        sent_at: Local::now().format("%d/%m %H:%M").to_string(),
                    };
                    match sent.save(&sent_dir) {
                        Ok(()) => Stored::from_sent(&sent).save(&sent_dir),
                        Err(e) => warn!(error = %e, "não deu para guardar a cópia do envio"),
                    }
                    // O envio deixa a primeira tela no slot 0 e o resto junto no slot 1.
                    show_target(kb, &layout, show).map(Event::Config)
                }
                _ => unreachable!(),
            }),
        };
        if writes && !self.is_project() {
            // Mesmo se falhou no meio, pode ter gravado algo: conta para o intervalo.
            self.auto.note_write(Instant::now());
        }

        match result {
            Ok(event) => {
                self.track(&event);
                self.emit(event);
                self.emit(Event::Finished {
                    what,
                    elapsed: started.elapsed(),
                });
            }
            Err(e) => {
                warn!(error = %e, "{what} falhou");
                if matches!(e, Error::NotFound) {
                    self.set_conn(Conn::NotFound);
                }
                self.emit(Event::Failed(format!("{what} falhou: {e}")));
            }
        }
    }

    /// Atualiza as telas conhecidas e a tela atual a partir de uma config do teclado.
    fn track(&mut self, event: &Event) {
        let config = match event {
            Event::State(state) => &state.config,
            Event::Config(config) => config,
            _ => return,
        };
        // O registro só vale se combinar com as contagens do teclado; senão outro programa
        // regravou as imagens e só dá para contar com os dois slots.
        self.layout = Sent::layout(&self.sent_dir)
            .filter(|l| self.is_project() || l.matches(config))
            .unwrap_or_else(|| Layout::from_config(config));
        self.current = self.layout.locate(config);
        let current = self.current.map(|(t, _)| t);
        self.emit(Event::Layout(self.layout.clone(), current));
    }

    fn current_target(&self) -> Option<Target> {
        self.current.map(|(t, _)| t)
    }

    fn on_claude(&mut self, state: ClaudeState, hook: Option<String>) {
        let hook = hook.unwrap_or_else(|| "?".into());
        let changed = self.last_state != Some(state);
        self.last_state = Some(state);
        self.recheck_project();
        let target = self.auto.on_state(state);
        // PreToolUse/PostToolUse chegam aos montes; só registra mudanças.
        if changed {
            info!(%state, %hook, "estado do Claude Code");
        } else {
            debug!(%state, %hook, "estado do Claude Code (repetido)");
        }
        if !changed {
            return;
        }
        if state == ClaudeState::Idle {
            // Fim de uma tarefa: bom momento para atualizar a tela de status.
            self.refresh_status(false);
        }
        let now = Local::now().format("%H:%M:%S");
        let text = if !self.auto.settings().enabled {
            format!("{} ({now}) — integração desligada", state.label())
        } else if target.is_none() {
            format!("{} ({now}) — tela não muda", state.label())
        } else {
            format!("{} ({now})", state.label())
        };
        self.emit(Event::Claude(text));
    }

    /// Ver [`PROJECT_STALE`]. Sem resposta, fica como estava: a própria troca vai avisar.
    fn recheck_project(&mut self) {
        let fresh = self.project_io.is_some_and(|t| t.elapsed() < PROJECT_STALE);
        if !self.is_project() || fresh {
            return;
        }
        if let Ok(config) = self.project_config() {
            if self.layout.locate(&config) != self.current {
                info!("a tela do teclado mudou por fora do app");
                self.reapply_keyboard();
                self.publish(config);
            }
        }
    }

    fn on_usage(&mut self, usage: Usage) {
        if self.usage.as_ref() == Some(&usage) {
            return;
        }
        debug!(?usage, "números da status line");
        self.usage = Some(usage.clone());
        self.emit(Event::Usage(usage));
    }

    /// Manda a tela de status (slot 1) junto com os mesmos quadros do slot 0 do último envio.
    /// Sem `force`, só se a opção estiver ligada, o intervalo tiver passado e os números
    /// tiverem mudado.
    fn refresh_status(&mut self, force: bool) {
        let settings = self.auto.settings().clone();
        if !force && !settings.status_enabled {
            return;
        }
        let say = |w: &Self, text: &str| w.emit(Event::Status(text.to_string()));
        if !self.can_upload() {
            if force {
                say(self, "Teclado não conectado.");
            }
            return;
        }
        let Some(usage) = self.usage.clone() else {
            if force {
                say(
                    self,
                    "Ainda não chegaram números da status line do Claude Code.",
                );
            }
            return;
        };
        let last = self.status_last.as_ref().map(|(t, u)| (*t, u));
        if !force && !status::refresh_due(settings.status_interval(), last, &usage, Instant::now())
        {
            return;
        }
        let sent = Sent::load(&self.sent_dir).filter(|s| layout_of(&s.screens) == self.layout);
        let Some(Sent { mut screens, .. }) = sent else {
            say(
                self,
                "Envie as telas por este app uma vez antes: sem a cópia do último envio, as outras seriam apagadas.",
            );
            return;
        };
        let frame = status::render(&usage, Local::now());
        let animation = match Animation::from_frames(vec![frame], vec![1000]) {
            Ok(a) => a,
            Err(e) => {
                warn!(error = %e, "tela de status inválida");
                return;
            }
        };
        match screens.iter_mut().find(|s| s.kind == ScreenKind::Status) {
            Some(s) => s.animation = animation,
            None => {
                let used: usize = screens.iter().map(|s| s.animation.len()).sum();
                if used >= MAX_TOTAL_FRAMES {
                    say(
                        self,
                        "Não há espaço para a tela de status: deixe 1 quadro livre na lista de telas e envie de novo.",
                    );
                    return;
                }
                screens.push(Screen {
                    name: "Status do Claude".into(),
                    kind: ScreenKind::Status,
                    animation,
                    delay_ms: 1000,
                });
            }
        }
        let show = self
            .last_state
            .filter(|_| settings.enabled)
            .and_then(|s| settings.choice(s).target())
            .or(self.current_target())
            .filter(|t| !matches!(t, Target::Screen(i) if usize::from(*i) >= screens.len()))
            .unwrap_or(Target::Clock);
        let frames: usize = screens.iter().map(|s| s.animation.len()).sum();
        info!(force, frames, summary = %usage.summary(), "enviando a tela de status");
        // Anota antes: se falhar, a próxima tentativa espera o intervalo (nada de repetir).
        self.status_last = Some((Instant::now(), usage.clone()));
        say(
            self,
            &format!("Enviando status ({}), {frames} quadros…", usage.summary()),
        );
        self.handle(Request::Upload(Box::new(UploadJob { screens, show })));
    }

    fn on_shortcut(&mut self, action: Action) {
        let current = self.current_target();
        let target = match action {
            Action::Next => self.layout.neighbor(current, true),
            Action::Previous => self.layout.neighbor(current, false),
            Action::Clock => Some(Target::Clock),
            Action::Screen(i) => Some(Target::Screen(i)),
        };
        info!(?action, ?target, "atalho de teclado");
        let Some(target) = target else {
            return;
        };
        if current == Some(target) {
            return;
        }
        self.handle(Request::Show(target));
        self.auto.hold_until(Instant::now() + HOTKEY_HOLD);
    }

    /// Se a tela atual é um relógio do app, avança para o quadro da hora certa.
    fn drive_clock(&mut self) {
        let Some((target @ Target::Screen(i), step)) = self.current else {
            return;
        };
        if !self.can_show() {
            return;
        }
        let next = self.layout.step_now(i);
        if next == step || self.clock_tried == Some((target, next)) {
            return;
        }
        self.clock_tried = Some((target, next));
        match self.show(target) {
            Ok(config) => {
                debug!(step = next, "relógio do app avançou");
                let event = Event::Config(config);
                self.track(&event);
                self.emit(event);
            }
            Err(e) => warn!(error = %e, "relógio do app não avançou"),
        }
    }

    /// O teclado pode ter religado e esquecido luzes e teclas: manda tudo de novo.
    fn reapply_keyboard(&mut self) {
        self.applied = Applied::default();
        self.keyboard_due = Some(Instant::now());
    }

    /// Conta para a interface como o teclado está: teclas e, se for o caso, luzes.
    fn read_keyboard(&mut self, lights: bool) {
        let Conn::Project { wireless, .. } = self.conn else {
            return;
        };
        let lights = lights && !self.keyboard.lights_set;
        let result = open_project(wireless).and_then(|mut port| {
            let light = lights.then(|| lighting::read(&mut port)).transpose()?;
            Ok((light, read_backup(&mut port)?))
        });
        match result {
            Ok((light, keys)) => {
                if let Some(l) = light {
                    self.emit(Event::Lights(l));
                }
                let layer = |l: &Vec<u8>| {
                    l.as_chunks()
                        .0
                        .iter()
                        .map(|b| u16::from_be_bytes(*b))
                        .collect()
                };
                self.emit(Event::Keys(keys.layers.iter().map(layer).collect()));
            }
            Err(e) => warn!(error = %e, "não deu para ler luzes e teclas"),
        }
    }

    /// Manda as luzes e as teclas que mudaram desde a última vez.
    fn drive_keyboard(&mut self) {
        if self.keyboard_due.is_none_or(|t| Instant::now() < t) || !self.can_show() {
            return;
        }
        self.keyboard_due = None;
        let want = self.keyboard.clone();
        let light = want.lighting();
        let colors = want.key_colors();
        let new_light = want.lights_set && self.applied.lighting != Some(light);
        let new_colors =
            want.lights_set && light.effect == PER_KEY && self.applied.key_colors != Some(colors);
        if !new_light && !new_colors && want.remaps == self.applied.remaps {
            return;
        }
        let result = match self.conn {
            Conn::Project {
                wireless, lights, ..
            } => {
                let keys = key_changes(&self.applied.remaps, &want.remaps);
                let result = open_project(wireless).and_then(|mut port| {
                    if new_colors && lights {
                        lighting::set_key_colors(&mut port, &colors)?;
                    }
                    if new_light && lights {
                        lighting::apply(&mut port, &light)?;
                    } else if new_light {
                        lighting::apply_via(&mut port, &light)?;
                    }
                    for (layer, position, code) in keys {
                        lighting::set_key(&mut port, layer, position, code)?;
                    }
                    Ok(())
                });
                self.note_project(result)
            }
            Conn::Simulated if light.effect == PER_KEY => Ok(()),
            _ if new_light => self
                .with_keyboard(|kb| {
                    kb.update_config(|c| {
                        light.write_to(c)?;
                        c.set_datetime(&Local::now().naive_local());
                        Ok(())
                    })
                })
                .map(|_| ()),
            _ => Ok(()),
        };
        if result.is_ok() {
            if new_light {
                self.applied.lighting = Some(light);
            }
            if new_colors {
                self.applied.key_colors = Some(colors);
            }
            self.applied.remaps = want.remaps;
        }
        if let Err(e) = &result {
            warn!(error = %e, "luzes ou teclas não aplicadas");
        }
        self.emit(Event::Keyboard(result.map_err(|e| e.to_string())));
    }

    /// Aplica a troca pendente quando o intervalo permite.
    fn drive_auto(&mut self) {
        if !self.can_show() {
            return;
        }
        let Poll::WriteNow(target, state) = self.auto.poll(self.current_target(), Instant::now())
        else {
            return;
        };
        let started = Instant::now();
        let layout = self.layout.clone();
        let label = layout.target_label(target);
        if matches!(target, Target::Screen(i) if usize::from(i) >= layout.screens.len()) {
            // As telas mudaram depois de configurar: não é erro do teclado.
            debug!(%state, tela = %label, "tela do estado não existe");
            self.emit(Event::Claude(format!(
                "{}: {label}. Escolha outra tela na lista acima.",
                state.label()
            )));
            return;
        }
        let result = self.show(target);
        if self.is_project() {
            // Só muda a RAM do teclado, sem desgaste: não precisa de intervalo entre trocas.
            if result.is_err() {
                self.auto.retry(target, state, Instant::now());
            }
        } else {
            self.auto.note_write(Instant::now());
        }
        let now = Local::now().format("%H:%M:%S");
        match result {
            Ok(config) => {
                info!(
                    %state,
                    tela = %label,
                    ms = started.elapsed().as_millis() as u64,
                    "troca automática"
                );
                let event = Event::Config(config);
                self.track(&event);
                self.emit(event);
                self.emit(Event::Claude(format!(
                    "{}: {label} às {now}",
                    state.label()
                )));
            }
            Err(e) => {
                warn!(error = %e, "troca automática falhou");
                if matches!(e, Error::NotFound) {
                    self.set_conn(Conn::NotFound);
                }
                self.emit(Event::Claude(format!(
                    "{}: troca para {label} falhou ({e})",
                    state.label()
                )));
            }
        }
    }

    fn with_keyboard<R>(
        &mut self,
        op: impl FnOnce(&mut Keyboard<&mut dyn Transport>) -> gmk87_proto::Result<R>,
    ) -> gmk87_proto::Result<R> {
        match &mut self.backend {
            Backend::Sim(sim) => op(&mut Keyboard::new(sim as &mut dyn Transport)),
            Backend::Hid => {
                let mut transport = open_keyboard()?;
                let result = op(&mut Keyboard::new(&mut transport as &mut dyn Transport));
                if result.is_ok() && self.conn != Conn::Connected {
                    self.conn = Conn::Connected;
                    let _ = self.events.send(Event::Conn(Conn::Connected));
                }
                result
            }
        }
    }
}

/// Teclas a mandar para ir de um conjunto de trocas a outro: (camada, posição, função).
fn key_changes(old: &[Remap], new: &[Remap]) -> Vec<(u8, u8, u16)> {
    let same = |a: &Remap, b: &Remap| (a.layer, a.position) == (b.layer, b.position);
    let restored = old
        .iter()
        .filter(|o| !new.iter().any(|n| same(o, n)))
        .map(|o| (o.layer, o.position, o.original));
    let changed = new
        .iter()
        .filter(|n| !old.contains(n))
        .map(|n| (n.layer, n.position, n.code));
    restored.chain(changed).collect()
}

/// Mostra uma tela já gravada: lê a config, muda só o necessário e grava.
fn show_target(
    kb: &mut Keyboard<&mut dyn Transport>,
    layout: &Layout,
    target: Target,
) -> gmk87_proto::Result<Config> {
    let step = match target {
        Target::Screen(i) => layout.step_now(i),
        Target::Clock => 0,
    };
    kb.update_config(|c| {
        layout.apply(c, target, step)?;
        c.set_datetime(&Local::now().naive_local());
        Ok(())
    })
}

/// Divide as telas no que o envio conhece: a primeira no slot 0 e as outras, em sequência,
/// no slot 1 (um quadro preto se não houver outras).
fn join_screens(screens: &[Screen]) -> gmk87_proto::Result<(Animation, Animation)> {
    let (first, rest) = screens.split_first().ok_or(Error::NoFrames)?;
    let rest = if rest.is_empty() {
        Animation::solid([0, 0, 0])
    } else {
        let frames: Vec<_> = rest
            .iter()
            .flat_map(|s| s.animation.frames().iter().cloned())
            .collect();
        let delays = vec![100; frames.len()];
        Animation::from_frames(frames, delays)?
    };
    Ok((first.animation.clone(), rest))
}

/// Deixa o simulador com um ritmo parecido com o real, para a barra de progresso aparecer.
struct SlowTransport<T> {
    inner: T,
    writes: u32,
}

impl<T> SlowTransport<T> {
    fn new(inner: T) -> Self {
        Self { inner, writes: 0 }
    }
}

impl<T: Transport> Transport for SlowTransport<T> {
    fn write(&mut self, packet: &Packet) -> gmk87_proto::Result<()> {
        self.writes = self.writes.wrapping_add(1);
        if self.writes.is_multiple_of(40) {
            thread::sleep(Duration::from_millis(4));
        }
        self.inner.write(packet)
    }

    fn read(&mut self, timeout: Duration) -> gmk87_proto::Result<Option<Vec<u8>>> {
        self.inner.read(timeout)
    }
}
