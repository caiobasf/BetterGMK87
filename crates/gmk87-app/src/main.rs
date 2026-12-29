//! BetterGMK87: window app for the Zuoya GMK87 keyboard, plus the `event`, `hooks`,
//! `statusline` and `export-*` subcommands. See CODE_NOTES_APP_SYSTEM.md, "main.rs".

// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod app_update;
mod autoswitch;
mod board;
mod board_export;
mod canvas;
mod changelog;
mod claude;
mod clock_designs;
mod clock_face;
mod clock_live;
mod clocks_page;
mod computer;
mod crash;
mod doom;
mod editor;
mod effects;
mod extras_page;
mod factory_reset;
mod firmware_backup;
mod firmware_install;
mod firmware_page;
mod firmware_versions;
mod font;
mod games_page;
mod gmblock;
mod goodbye;
mod gradient;
mod hooks;
mod hooks_page;
mod hotkey;
mod i18n;
mod ipc;
mod keyboard_settings;
mod keycodes;
mod keyhook;
mod keys_page;
mod layers;
mod library;
mod light_widgets;
mod lights_page;
mod logging;
mod mascot;
mod minigame;
mod nowplaying;
mod other_pages;
mod profile_icons;
mod profiles_page;
mod report_page;
mod screens;
mod screens_page;
mod sent;
mod settings_page;
mod setup_screen;
mod shortcuts;
mod slot;
mod sound;
mod spectrum;
mod splash;
mod status;
mod statusline;
mod theme;
mod tray;
mod typing;
mod wave;
mod worker;

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{mpsc, Arc, OnceLock};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::claude::{AppSettings, ClaudeState};
use crate::ipc::{Message, Server};
use crate::worker::Request;

fn main() -> eframe::Result {
    let mut args = std::env::args().skip(1).peekable();
    match args.peek().map(String::as_str) {
        Some("event") => {
            args.next();
            std::process::exit(run_event(args.next()));
        }
        Some("hooks") => {
            args.next();
            std::process::exit(run_hooks(args.next().as_deref()));
        }
        Some("export-anim") => {
            args.next();
            let dir = PathBuf::from(args.next().unwrap_or_else(|| ".".into()));
            std::process::exit(match export_animations(&dir) {
                Ok(()) => {
                    println!("animations written to {}", dir.display());
                    0
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    1
                }
            });
        }
        Some("export-board") => {
            args.next();
            let dir = PathBuf::from(args.next().unwrap_or_else(|| ".".into()));
            std::process::exit(match board_export::run(&dir) {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("error: {e}");
                    1
                }
            });
        }
        Some("export-clocks") => {
            args.next();
            let out = PathBuf::from(args.next().unwrap_or_else(|| "clocks.png".into()));
            std::process::exit(match export_clocks(&out) {
                Ok(()) => {
                    println!("previews written to {}", out.display());
                    0
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    1
                }
            });
        }
        // For the installer: the answer given there, and the cleanup before the files go away.
        Some("crash-reports") => {
            args.next();
            std::process::exit(set_crash_reports(args.next().as_deref()));
        }
        Some("uninstall") => std::process::exit(forget_this_app()),
        Some("setup-screen") => {
            args.next();
            std::process::exit(setup_screen::run(args, window_icon()));
        }
        Some("goodbye") => {
            args.next();
            std::process::exit(goodbye::run(args.next().as_deref(), window_icon()));
        }
        Some("statusline") => {
            args.next();
            let code = match args.next() {
                None => statusline::run(),
                Some(action) => run_statusline_admin(&action),
            };
            std::process::exit(code);
        }
        _ => {}
    }

    let mut simulated = false;
    let mut absent = false;
    let mut background = false;
    let mut page = None;
    let mut verbose = 0u8;
    let mut preload: [Option<PathBuf>; 2] = [None, None];
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--sim" => simulated = true,
            "--sim-absent" => (simulated, absent) = (true, true),
            "--background" => background = true,
            "--page" => page = args.next(),
            "-v" => verbose += 1,
            "-vv" => verbose += 2,
            "--slot0" => preload[0] = args.next().map(PathBuf::from),
            "--slot1" => preload[1] = args.next().map(PathBuf::from),
            other => eprintln!("warning: ignored argument: {other}"),
        }
    }
    if !simulated {
        if ipc::old_version_running() {
            if !background {
                i18n::set(AppSettings::load().language);
                rfd::MessageDialog::new()
                    .set_level(rfd::MessageLevel::Warning)
                    .set_title("BetterGMK87")
                    .set_description(i18n::t("The previous version (gmk87-claude.exe) is still open. Quit it from its tray icon, then open BetterGMK87 again."))
                    .show();
            }
            return Ok(());
        }
        // Before the log file is created in there.
        if let Err(e) = gmk87_proto::data_dir::migrate() {
            eprintln!("warning: still using the old data folder: {e}");
        }
    }
    let _guard = logging::init(verbose);

    // The pipe is the single-instance lock; messages bypass the (possibly hidden) window.
    let ctx_slot: Arc<OnceLock<egui::Context>> = Arc::default();
    let worker_tx: Arc<OnceLock<mpsc::Sender<Request>>> = Arc::default();
    let server = {
        let (ctx_slot, worker_tx) = (ctx_slot.clone(), worker_tx.clone());
        ipc::start_server(move |message| match message {
            Message::Event { state, hook } => {
                if let Some(tx) = worker_tx.get() {
                    let _ = tx.send(Request::Claude { state, hook });
                }
            }
            Message::Show => {
                if let Some(ctx) = ctx_slot.get() {
                    tray::start_window(ctx);
                }
            }
            Message::Usage { usage } => {
                if let Some(tx) = worker_tx.get() {
                    let _ = tx.send(Request::Usage(usage));
                }
            }
        })
    };
    let owns_pipe = match server {
        Ok(Server::Started) => true,
        Ok(Server::AlreadyRunning) if simulated => {
            tracing::warn!("another app already receives the hooks; the simulated one runs without them");
            false
        }
        Ok(Server::AlreadyRunning) => {
            tracing::info!("the app is already open; asking it to show the window");
            if !background {
                let _ = ipc::send(&Message::Show, Duration::from_secs(1));
            }
            return Ok(());
        }
        Err(e) => {
            tracing::warn!(error = %e, "no channel for the Claude Code hooks");
            false
        }
    };
    tracing::info!(simulated, background, owns_pipe, "opening the app");

    if !simulated {
        ipc::mark_running();
    }
    let settings = AppSettings::load();
    crash::watch(settings.crash_reports);
    let notify_slot = ctx_slot.clone();
    let worker = worker::spawn(simulated, absent, &settings, move || {
        if let Some(ctx) = notify_slot.get() {
            ctx.request_repaint();
        }
    });
    let _ = worker_tx.set(worker.sender());

    // Only the instance that owns the pipe registers the global hotkeys.
    let hotkeys = if owns_pipe {
        let tx = worker.sender();
        hotkey::Hotkeys::start(move |action| {
            let _ = tx.send(Request::Shortcut(action));
        })
    } else {
        Err("another copy of the app is already using the shortcuts".into())
    };
    if let Err(e) = &hotkeys {
        tracing::warn!(error = %e, "no global shortcuts");
    }

    let icon = window_icon();
    let mut viewport = egui::ViewportBuilder::default();
    if let Some(icon) = &icon {
        viewport = viewport.with_icon(icon.clone());
    }
    let options = eframe::NativeOptions {
        viewport: viewport
            .with_title(if simulated {
                "BetterGMK87 (simulated)"
            } else {
                "BetterGMK87"
            })
            .with_inner_size([1240.0, 880.0])
            .with_min_inner_size([940.0, 620.0])
            // Always fills the main monitor, the one Windows puts at (0, 0).
            .with_position(tray::MAIN_MONITOR)
            .with_maximized(true)
            .with_drag_and_drop(true)
            // The title bar is drawn by the app.
            .with_decorations(false)
            .with_visible(!background),
        ..Default::default()
    };
    let result = eframe::run_native(
        "BetterGMK87",
        options,
        Box::new(move |cc| {
            let _ = ctx_slot.set(cc.egui_ctx.clone());
            let quit = Arc::new(AtomicBool::new(false));
            let tray = icon.as_ref().and_then(|icon| {
                tray::create(&cc.egui_ctx, icon, quit.clone())
                    .map_err(|e| tracing::warn!(error = %e, "no tray icon"))
                    .ok()
            });
            Ok(Box::new(app::GmkApp::new(
                cc,
                app::Startup {
                    worker,
                    settings,
                    preload,
                    tray,
                    quit,
                    owns_pipe,
                    background,
                    hotkeys,
                    page,
                },
            )))
        }),
    );
    if let Err(e) = &result {
        tracing::error!(error = %e, "the window did not open");
    }
    result
}

/// `crash-reports on|off`. The app must be closed, or it writes its own copy of the settings back.
fn set_crash_reports(choice: Option<&str>) -> i32 {
    let on = match choice {
        Some("on") => true,
        Some("off") => false,
        _ => {
            eprintln!("usage: BetterGMK87 crash-reports <on|off>");
            return 1;
        }
    };
    if let Err(e) = gmk87_proto::data_dir::migrate() {
        eprintln!("warning: still using the old data folder: {e}");
    }
    let mut settings = AppSettings::load();
    settings.crash_reports = on;
    crash::set_enabled(on);
    match settings.save() {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

/// `uninstall`: takes out of Claude Code's settings the commands that call this copy of the app,
/// which would fail once it is gone. Another copy's stay.
fn forget_this_app() -> i32 {
    let result = (|| -> std::io::Result<()> {
        let exe = std::env::current_exe()?;
        let Some(path) = hooks::settings_path() else {
            return Ok(());
        };
        let mut settings = hooks::read(&path)?;
        if hooks::calls(&settings, &exe) {
            hooks::remove(&mut settings);
            hooks::write(&path, &settings)?;
        }
        if statusline::file_status(&exe)? == statusline::Status::Installed {
            statusline::remove_file()?;
        }
        Ok(())
    })();
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

/// Called by the hooks. Never blocks Claude Code: exits 0 even when the app is unreachable.
fn run_event(state: Option<String>) -> i32 {
    let state: ClaudeState = match state.as_deref().map(str::parse) {
        Some(Ok(s)) => s,
        Some(Err(e)) => {
            eprintln!("error: {e}");
            return 1;
        }
        None => {
            eprintln!("usage: BetterGMK87 event <working|waiting|idle>");
            return 1;
        }
    };
    let message = Message::Event {
        state,
        hook: hook_event_from_stdin(),
    };
    match ipc::send(&message, Duration::from_millis(500)) {
        Ok(true) => 0,
        Ok(false) => {
            // No app open: start it in the background and retry for 5 s.
            if let Err(e) = spawn_background() {
                eprintln!("warning: could not start the app: {e}");
                return 0;
            }
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(100));
                if let Ok(true) = ipc::send(&message, Duration::from_millis(200)) {
                    return 0;
                }
            }
            eprintln!("warning: the app did not respond");
            0
        }
        Err(e) => {
            eprintln!("warning: failed to talk to the app: {e}");
            0
        }
    }
}

/// `hooks [status|install|remove]`: the panel buttons, for scripts. Returns the exit code.
fn run_hooks(action: Option<&str>) -> i32 {
    let result = (|| -> std::io::Result<String> {
        let exe = std::env::current_exe()?;
        let path = hooks::settings_path()
            .ok_or_else(|| std::io::Error::other("could not find the user folder"))?;
        let mut settings = hooks::read(&path)?;
        let describe = |s: &serde_json::Value| match hooks::status(s, &exe) {
            hooks::Status::Missing => "not installed",
            hooks::Status::Installed => "installed",
            hooks::Status::Outdated => "outdated (reinstall)",
        };
        match action.unwrap_or("status") {
            "status" => Ok(format!(
                "hooks {} in {}",
                describe(&settings),
                path.display()
            )),
            "install" => {
                if hooks::path_has_spaces(&exe) {
                    return Err(std::io::Error::other(
                        "the .exe path has a space; move it to a folder without spaces",
                    ));
                }
                hooks::install(&mut settings, &exe)?;
                hooks::write(&path, &settings)?;
                Ok(format!(
                    "hooks {} in {} (previous copy in settings.json.gmk87-backup)",
                    describe(&settings),
                    path.display()
                ))
            }
            "remove" => {
                hooks::remove(&mut settings);
                hooks::write(&path, &settings)?;
                Ok(format!(
                    "hooks {} in {}",
                    describe(&settings),
                    path.display()
                ))
            }
            other => Err(std::io::Error::other(format!(
                "unknown action: {other} (use status, install or remove)"
            ))),
        }
    })();
    match result {
        Ok(text) => {
            println!("{text}");
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

/// `export-clocks OUTPUT.png`: the keyboard's clocks, then the live ones as the video shows them.
fn export_clocks(out: &std::path::Path) -> anyhow::Result<()> {
    use chrono::TimeZone;
    let now = chrono::Local
        .with_ymd_and_hms(2026, 12, 22, 21, 47, 36)
        .single()
        .ok_or_else(|| anyhow::anyhow!("date"))?;
    let parts = clock_designs::Parts::default();
    let moment = clock_live::Moment {
        now,
        load: computer::Load { cpu: 34, memory: 61 },
        battery: Some((90, false)),
    };
    let own = clock_designs::Design::ALL
        .into_iter()
        .map(|d| clock_face::preview(&d.build(&parts), now.naive_local(), 4, 6));
    let live = clock_live::LiveFace::ALL
        .into_iter()
        .map(|f| nowplaying::on_video(&clock_live::render(f, &parts, &moment)));
    let mut sheet = image::RgbImage::from_pixel(4 * 244 + 4, 4 * 139 + 4, image::Rgb([90; 3]));
    for (i, img) in own.chain(live).enumerate() {
        let (x, y) = (i as i64 % 4 * 244 + 4, i as i64 / 4 * 139 + 4);
        image::imageops::replace(&mut sheet, &img, x, y);
    }
    sheet.save(out)?;
    Ok(())
}

/// `export-anim FOLDER`: writes the mascot scene GIFs and the `claude-frames.png` sheet.
fn export_animations(dir: &std::path::Path) -> anyhow::Result<()> {
    use image::RgbImage;

    std::fs::create_dir_all(dir)?;
    let scenes = mascot::Scene::ALL;
    let mut sheet: Option<RgbImage> = None;
    for (row, scene) in scenes.iter().enumerate() {
        scene.write_gif(&dir.join(scene.file_name()))?;
        let frames = scene.frames();
        let (w, h) = frames[0].dimensions();
        let sheet = sheet
            .get_or_insert_with(|| RgbImage::new(w * frames.len() as u32, h * scenes.len() as u32));
        for (col, f) in frames.iter().enumerate() {
            image::imageops::replace(
                sheet,
                f,
                i64::from(w) * col as i64,
                i64::from(h) * row as i64,
            );
        }
    }
    if let Some(sheet) = sheet {
        sheet.save(dir.join("claude-frames.png"))?;
    }
    Ok(())
}

/// `statusline status|install|remove`.
fn run_statusline_admin(action: &str) -> i32 {
    let result = (|| -> std::io::Result<String> {
        let exe = std::env::current_exe()?;
        match action {
            "status" => {}
            "install" => {
                if hooks::path_has_spaces(&exe) {
                    return Err(std::io::Error::other(
                        "the .exe path has a space; move it to a folder without spaces",
                    ));
                }
                statusline::install_file(&exe)?;
            }
            "remove" => statusline::remove_file()?,
            other => {
                return Err(std::io::Error::other(format!(
                    "unknown action: {other} (use status, install or remove)"
                )))
            }
        }
        Ok(match statusline::file_status(&exe)? {
            statusline::Status::Missing => "status line: none".into(),
            statusline::Status::Other => "status line: from another program (not the app's)".into(),
            statusline::Status::Installed => "status line: installed".into(),
            statusline::Status::Outdated => "status line: outdated (reinstall)".into(),
        })
    })();
    match result {
        Ok(text) => {
            println!("{text}");
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

/// Event name from the JSON Claude Code sends on stdin (for the log only).
fn hook_event_from_stdin() -> Option<String> {
    use std::io::{IsTerminal, Read};
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        return None;
    }
    let mut text = String::new();
    stdin.lock().take(1 << 20).read_to_string(&mut text).ok()?;
    let value: serde_json::Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let event = value.get("hook_event_name")?.as_str()?;
    match value.get("notification_type").and_then(|v| v.as_str()) {
        Some(kind) => Some(format!("{event}:{kind}")),
        None => Some(event.to_string()),
    }
}

fn spawn_background() -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--background")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Detached, so it does not die with the hook's terminal.
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    cmd.spawn().map(|_| ())
}

/// Window, taskbar and tray icon (the .exe's own icon comes from build.rs).
fn window_icon() -> Option<egui::IconData> {
    const PNG: &[u8] = include_bytes!("../../../assets/icon/BetterGMK87.png");
    match image::load_from_memory_with_format(PNG, image::ImageFormat::Png) {
        Ok(img) => {
            let img = img.into_rgba8();
            Some(egui::IconData {
                width: img.width(),
                height: img.height(),
                rgba: img.into_raw(),
            })
        }
        Err(e) => {
            tracing::warn!(error = %e, "invalid window icon");
            None
        }
    }
}
