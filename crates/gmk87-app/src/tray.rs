//! Ícone na bandeja: mantém o app vivo em segundo plano para os atalhos, os relógios e os hooks do Claude Code.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// Precisa ficar vivo enquanto o ícone deve aparecer.
pub struct Tray {
    _icon: TrayIcon,
}

/// Mostra a janela (de qualquer thread).
pub fn show_window(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    ctx.request_repaint();
}

/// Cria o ícone. `quit` vira `true` quando o usuário escolhe "Sair" (fechar a janela só
/// esconde enquanto há ícone na bandeja).
pub fn create(
    ctx: &egui::Context,
    icon: &egui::IconData,
    quit: Arc<AtomicBool>,
) -> Result<Tray, String> {
    let open = MenuItem::new("Abrir GMK87 Screen", true, None);
    let exit = MenuItem::new("Sair", true, None);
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
            // Mostra antes de fechar: com a janela escondida o pedido pode não ser processado.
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
    Ok(Tray { _icon: tray })
}
