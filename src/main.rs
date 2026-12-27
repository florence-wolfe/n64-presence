// A release build on Windows is a tray app: no console window of its own.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! N64 Presence: Discord Rich Presence for what a Nintendo 64 is playing from a SummerCart64 plugged into this
//! computer's USB, from an icon in the menu bar (a Mac) or the taskbar (Windows).
//!
//! `n64-presence --scan` says once, on the command line, what the console is playing, without telling Discord.

mod discord;
mod icon;
mod igdb;
mod login;
mod rom;
mod sc64;
mod watcher;

use std::sync::Arc;
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use icon::icon;
use tray_icon::{TrayIcon, TrayIconBuilder};
use watcher::{INTERVAL, Settings, Status, Watcher};

enum UserEvent {
    Status(Status),
    Menu(MenuEvent),
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--scan") {
        let status = Watcher::new(false).tick();
        println!("{}", status.cart);
        if let Some(game) = status.game {
            println!("{game}");
        }
        return;
    }

    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    #[cfg(target_os = "macos")]
    {
        // no Dock icon: it's a menu bar app
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        event_loop.set_activation_policy(ActivationPolicy::Accessory);
    }
    let proxy = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(Arc::new(move |event| {
        let _ = proxy.send_event(UserEvent::Menu(event));
    })));
    let proxy = event_loop.create_proxy();
    std::thread::spawn(move || {
        let mut watcher = Watcher::new(true);
        while proxy.send_event(UserEvent::Status(watcher.tick())).is_ok() {
            std::thread::sleep(INTERVAL);
        }
    });

    let cart = MenuItem::new("Looking for the SummerCart64…", false, None);
    let game = MenuItem::new("", false, None);
    let discord = MenuItem::new("", false, None);
    let start_at_login = CheckMenuItem::new("Start at Login", true, login::enabled(), None);
    let settings = MenuItem::new("Open Settings File", true, None);
    let quit = MenuItem::new("Quit N64 Presence", true, None);
    let menu = Menu::new();
    menu.append_items(&[&cart, &discord, &PredefinedMenuItem::separator(), &start_at_login, &settings, &quit]).unwrap();
    let mut game_shown = false;
    let mut tray: Option<TrayIcon> = None;
    let mut icon_playing = false;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            // A Mac's menu bar takes the icon once the event loop runs.
            Event::NewEvents(StartCause::Init) => {
                let builder = TrayIconBuilder::new().with_menu(Box::new(menu.clone())).with_tooltip("N64 Presence");
                #[cfg(target_os = "macos")]
                let builder = builder.with_icon_templated(icon(false));
                #[cfg(not(target_os = "macos"))]
                let builder = builder.with_icon(icon(false));
                tray = Some(builder.build().expect("can't put the icon in the menu bar or taskbar"));
            }
            Event::UserEvent(UserEvent::Status(status)) => {
                cart.set_text(&status.cart);
                discord.set_text(&status.discord);
                // the game's line, under the cartridge's, while one is played
                match status.game {
                    Some(text) => {
                        game.set_text(text);
                        if !game_shown {
                            let _ = menu.insert(&game, 1);
                            game_shown = true;
                        }
                    }
                    None if game_shown => {
                        let _ = menu.remove(&game);
                        game_shown = false;
                    }
                    None => {}
                }
                if let Some(tray) = &tray {
                    if status.playing != icon_playing {
                        show_icon(tray, status.playing);
                        icon_playing = status.playing;
                    }
                    let _ = tray.set_tooltip(Some(format!("N64 Presence: {}", status.cart)));
                }
            }
            // (the menu has ticked it, or unticked it, already)
            Event::UserEvent(UserEvent::Menu(event)) if event.id == *start_at_login.id() => {
                if let Err(e) = login::set(start_at_login.is_checked()) {
                    eprintln!("Start at Login: {e}");
                }
                // as it is, done or not (on a Mac, maybe waiting for the player in System Settings)
                start_at_login.set_checked(login::enabled());
            }
            Event::UserEvent(UserEvent::Menu(event)) if event.id == *settings.id() => open_settings(),
            Event::UserEvent(UserEvent::Menu(event)) if event.id == *quit.id() => *control_flow = ControlFlow::Exit,
            _ => {}
        }
    });
}

/// Shows the icon for whether a game is `playing`: on a Mac the green one as it is, the other as a template,
/// which the menu bar makes white or black.
fn show_icon(tray: &TrayIcon, playing: bool) {
    #[cfg(target_os = "macos")]
    let _ = if playing { tray.set_icon(Some(icon(true))) } else { tray.set_icon_templated(Some(icon(false))) };
    #[cfg(not(target_os = "macos"))]
    let _ = tray.set_icon(Some(icon(playing)));
}

/// Opens the settings file (made, if there's none) in a text editor.
fn open_settings() {
    let _ = Settings::load();
    let path = Settings::path();
    #[cfg(target_os = "macos")]
    let opened = std::process::Command::new("open").arg("-t").arg(&path).spawn();
    #[cfg(windows)]
    let opened = std::process::Command::new("notepad").arg(&path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let opened = std::process::Command::new("xdg-open").arg(&path).spawn();
    if let Err(e) = opened {
        eprintln!("Can't open {}: {e}", path.display());
    }
}
