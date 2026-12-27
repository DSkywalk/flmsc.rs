//! Icon next to the clock, there while the app can go on without its window.

use super::commands::{Command, Commands};
use crate::player::Player;

/// Name of the entries of the menu.
const SHOW: &str = "Abrir FL.music";
const TOGGLE: &str = "Reproducir / Pausa";
const NEXT: &str = "Siguiente";
const PREVIOUS: &str = "Anterior";
const QUIT: &str = "Salir";

/// Does what an entry of the menu says.
fn attend(label: &str, player: &Player, commands: &Commands) {
    match label {
        SHOW => commands.send(Command::Raise),
        TOGGLE => player.toggle_playing(),
        NEXT => player.next(),
        PREVIOUS => player.previous(),
        QUIT => commands.send(Command::Quit),
        _ => {}
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use crate::ui::images::{LOGO, render_svg};
    use ksni::blocking::{Handle, TrayMethods};
    use ksni::menu::{MenuItem, StandardItem};

    /// What the icon needs to work.
    struct Icon {
        player: Player,
        commands: Commands,
    }

    impl ksni::Tray for Icon {
        /// Name for the desktop.
        fn id(&self) -> String {
            "fl-music".into()
        }

        /// Name for the user.
        fn title(&self) -> String {
            "FL.music".into()
        }

        /// Draws the icon.
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            let image = render_svg(LOGO, 48);
            let argb = |pixel: &eframe::egui::Color32| {
                let [r, g, b, a] = pixel.to_srgba_unmultiplied();
                [a, r, g, b]
            };
            let data = image.pixels().iter().flat_map(argb).collect();
            vec![ksni::Icon { width: 48, height: 48, data }]
        }

        /// Shows the window when the icon is clicked.
        fn activate(&mut self, _x: i32, _y: i32) {
            self.commands.send(Command::Raise);
        }

        /// Gives the entries of the menu.
        fn menu(&self) -> Vec<MenuItem<Self>> {
            let item = |label: &'static str| {
                let activate = move |icon: &mut Self| attend(label, &icon.player, &icon.commands);
                let label = label.into();
                StandardItem { label, activate: Box::new(activate), ..Default::default() }.into()
            };
            let mut items: Vec<MenuItem<Self>> = [SHOW, TOGGLE, NEXT, PREVIOUS].map(item).into();
            items.extend([MenuItem::Separator, item(QUIT)]);
            items
        }
    }

    /// The icon; it goes away when this is dropped.
    pub struct Tray {
        handle: Handle<Icon>,
    }

    impl Tray {
        /// Shows the icon. Returns None if the desktop has no place for it.
        pub fn new(player: Player, commands: Commands) -> Option<Self> {
            match (Icon { player, commands }).spawn() {
                Ok(handle) => Some(Self { handle }),
                Err(error) => {
                    eprintln!("There won't be an icon next to the clock: {error}");
                    None
                }
            }
        }
    }

    impl Drop for Tray {
        /// Takes the icon away.
        fn drop(&mut self) {
            self.handle.shutdown().wait();
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod platform {
    use super::*;
    use crate::ui::images::{LOGO, render_svg};
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use std::sync::Arc;
    use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    /// The icon; it goes away when this is dropped.
    pub struct Tray {
        _icon: TrayIcon,
    }

    impl Tray {
        /// Shows the icon. Returns None if the desktop has no place for it.
        pub fn new(player: Player, commands: Commands) -> Option<Self> {
            let menu = Menu::new();
            for label in [SHOW, TOGGLE, NEXT, PREVIOUS] {
                menu.append(&MenuItem::with_id(label, label, true, None)).ok()?;
            }
            menu.append(&PredefinedMenuItem::separator()).ok()?;
            menu.append(&MenuItem::with_id(QUIT, QUIT, true, None)).ok()?;
            let raise = commands.clone();
            MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
                attend(&event.id.0, &player, &commands);
            })));
            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                let (button, state) = match event {
                    TrayIconEvent::Click { button, button_state, .. } => (button, button_state),
                    _ => return,
                };
                if button == MouseButton::Left && state == MouseButtonState::Up {
                    raise.send(Command::Raise);
                }
            }));
            let image = render_svg(LOGO, 32);
            let rgba = image.pixels().iter().flat_map(|pixel| pixel.to_srgba_unmultiplied());
            let icon = tray_icon::Icon::from_rgba(rgba.collect(), 32, 32).ok()?;
            let builder = TrayIconBuilder::new().with_menu(Box::new(menu)).with_icon(icon);
            let icon = builder.with_menu_on_left_click(false).with_tooltip("FL.music").build().ok()?;
            Some(Self { _icon: icon })
        }
    }
}

pub use platform::Tray;
