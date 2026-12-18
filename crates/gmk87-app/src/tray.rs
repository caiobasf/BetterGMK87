//! Tray icon: keeps the app alive in the background for the shortcuts, the clocks and the
//! Claude Code hooks.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::i18n::{self, t, Language};

/// Must stay alive for as long as the icon should be shown.
pub struct Tray {
    _icon: TrayIcon,
    open: MenuItem,
    exit: MenuItem,
    /// Language the menu items are currently written in.
    language: Language,
}

impl Tray {
    /// Rewrites the menu when the interface language changes.
    pub fn sync_language(&mut self) {
        let now = i18n::current();
        if now != self.language {
            self.language = now;
            self.open.set_text(t("Abrir GMK87 Screen"));
            self.exit.set_text(t("Sair"));
        }
    }
}

/// Shows the window (from any thread).
pub fn show_window(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    ctx.request_repaint();
}

/// Creates the icon. `quit` becomes `true` when the user chooses "Sair" (closing the window
/// only hides it while there is a tray icon).
pub fn create(
    ctx: &egui::Context,
    icon: &egui::IconData,
    quit: Arc<AtomicBool>,
) -> Result<Tray, String> {
    let open = MenuItem::new(t("Abrir GMK87 Screen"), true, None);
    let exit = MenuItem::new(t("Sair"), true, None);
    let menu = Menu::new();
    menu.append_items(&[&open, &PredefinedMenuItem::separator(), &exit])
        .map_err(|e| e.to_string())?;

    let image =
        Icon::from_rgba(icon.rgba.clone(), icon.width, icon.height).map_err(|e| e.to_string())?;
    let tray = TrayIconBuilder::new()
        .with_tooltip("GMK87 Screen")
        .with_icon(image)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
        .map_err(|e| e.to_string())?;

    let (open_id, exit_id) = (open.id().clone(), exit.id().clone());
    let menu_ctx = ctx.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        if event.id == open_id {
            show_window(&menu_ctx);
        } else if event.id == exit_id {
            quit.store(true, Ordering::SeqCst);
            // Show before closing: with the window hidden the request may not be processed.
            show_window(&menu_ctx);
            menu_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            menu_ctx.request_repaint();
        }
    })));
    let click_ctx = ctx.clone();
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        let open = matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } | TrayIconEvent::DoubleClick { .. }
        );
        if open {
            show_window(&click_ctx);
        }
    }));
    Ok(Tray {
        _icon: tray,
        open,
        exit,
        language: i18n::current(),
    })
}
