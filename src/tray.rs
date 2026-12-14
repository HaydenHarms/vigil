use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem},
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};

use crate::{theme::T, win::Window};

pub struct Tray {
    _icon: TrayIcon,
}

impl Tray {
    pub fn new(
        window: Window,
        ctx: eframe::egui::Context,
        quit: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let menu = Menu::new();
        let open = MenuItem::new("Open Vigil", true, None);
        let exit = MenuItem::new("Quit", true, None);
        menu.append_items(&[&open, &exit])?;
        let open_id = open.id().clone();
        let exit_id = exit.id().clone();
        let tray = TrayIconBuilder::new()
            .with_tooltip("Vigil")
            .with_icon(icon()?)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;
        let clicked = window.clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                clicked.show();
            }
        }));
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            if event.id == open_id {
                window.show();
            } else if event.id == exit_id {
                quit.store(true, std::sync::atomic::Ordering::Release);
                window.show();
                ctx.request_repaint();
            }
        }));
        Ok(Self { _icon: tray })
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        TrayIconEvent::set_event_handler(None::<fn(TrayIconEvent)>);
        MenuEvent::set_event_handler(None::<fn(MenuEvent)>);
    }
}

fn icon() -> Result<Icon, tray_icon::BadIcon> {
    Icon::from_rgba(crate::logo::rgba(T.tray_size), T.tray_size, T.tray_size)
}
