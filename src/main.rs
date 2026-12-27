// A release build on Windows is a tray app: no console window of its own.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! N64 Presence: Discord Rich Presence for what a Nintendo 64 is playing from a SummerCart64 plugged into this
//! computer's USB, from an icon in the menu bar (a Mac) or the taskbar (Windows).
//!
//! `n64-presence --scan` says once, on the command line, what the console is playing, without telling Discord.

mod discord;
mod igdb;
mod rom;
mod sc64;
mod watcher;

use std::sync::Arc;
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIconBuilder};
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
    let settings = MenuItem::new("Open Settings File", true, None);
    let quit = MenuItem::new("Quit N64 Presence", true, None);
    let menu = Menu::new();
    menu.append_items(&[&cart, &discord, &PredefinedMenuItem::separator(), &settings, &quit]).unwrap();
    let mut game_shown = false;
    let mut tray = None;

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
                    #[cfg(target_os = "macos")]
                    let _ = tray.set_icon_templated(Some(icon(status.playing)));
                    #[cfg(not(target_os = "macos"))]
                    let _ = tray.set_icon(Some(icon(status.playing)));
                    let _ = tray.set_tooltip(Some(format!("N64 Presence: {}", status.cart)));
                }
            }
            Event::UserEvent(UserEvent::Menu(event)) if event.id == *settings.id() => open_settings(),
            Event::UserEvent(UserEvent::Menu(event)) if event.id == *quit.id() => *control_flow = ControlFlow::Exit,
            _ => {}
        }
    });
}

/// The icon, drawn: a ring, filled in while a game is played. A Mac's is a template, which the menu bar colors;
/// Windows' is grey, and green while playing.
fn icon(playing: bool) -> Icon {
    const SIZE: u32 = 32;
    let color = match (cfg!(target_os = "macos"), playing) {
        (true, _) => [0, 0, 0],
        (false, true) => [0x43, 0xB5, 0x81],
        (false, false) => [0xA0, 0xA0, 0xA0],
    };
    let center = SIZE as f32 / 2.0;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let distance = ((x as f32 + 0.5 - center).powi(2) + (y as f32 + 0.5 - center).powi(2)).sqrt();
            // how much of the pixel the disc covers, less the ring's hole: anti-aliased edges
            let disc = (13.5 - distance).clamp(0.0, 1.0);
            let hole = if playing { 0.0 } else { (9.0 - distance).clamp(0.0, 1.0) };
            rgba.extend(color);
            rgba.push(((disc - hole) * 255.0).round() as u8);
        }
    }
    // 32 pixels at 2x: 16 points in a Mac's menu bar (Windows' tray scales it)
    Icon::from_rgba_with_scale(rgba, SIZE, SIZE, 2.0).unwrap()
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
