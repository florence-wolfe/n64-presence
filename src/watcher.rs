//! What's being played, from the cartridge every few seconds, and what Discord is told of it.

use crate::discord::{self, APPLICATION_ID, Discord, Presence, activity};
use crate::igdb::{self, Igdb, MINIMUM_MATCH};
use crate::rom::{self, Catalog, Header};
use crate::sc64::{self, Cart};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

/// How often the cartridge is asked.
pub const INTERVAL: Duration = Duration::from_secs(5);
/// How long after IGDB failed (unreachable, or no keys yet) a game is looked up again.
const LOOK_UP_AGAIN: u64 = 60;
/// How often Discord is sent what it shows already: one that was quit and opened again has forgotten it.
const SHOW_AGAIN: Duration = Duration::from_secs(60);
/// The apps that use the cartridge's USB link themselves, which isn't for two: this app leaves it alone while one
/// is open. sm64coopdx-console's and sm64-splitscreen-online's netplay apps, and sc64deployer.
const CART_APPS: [&str; 3] = ["sm64coopdx-console-online", "sm64-online", "sc64deployer"];

/// What the menu shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    /// What the cartridge says: "Playing Super Mario 64", "The console is off".
    pub cart: String,
    /// How the game was named, while one is played.
    pub game: Option<String>,
    pub discord: String,
    pub playing: bool,
}

/// The game being played.
#[derive(Clone, Debug, PartialEq)]
struct Playing {
    header: Option<Header>,
    presence: Presence,
    /// Its title, as the catalogs have it: what IGDB is asked for. For a ROM hack, the game it was made from.
    title: Option<String>,
    /// Whether it's a ROM the catalog doesn't know with a game's code: a ROM hack, shown by its own name on the
    /// cover of the game it was made from.
    hack: bool,
    /// How it was named: "IGDB: Super Mario 64 (100% alike)".
    about: String,
    /// When to look it up on IGDB again (Unix time).
    look_up_at: Option<u64>,
}

/// IGDB's game likest a title.
type LookUp<'a> = dyn FnMut(&str) -> Result<Option<igdb::Game>, String> + 'a;

/// What's known of the console.
struct Seen {
    catalog: Catalog,
    playing: Option<Playing>,
}

impl Seen {
    /// Takes in what the cartridge said at `now` (Unix time), looking new games up with `look_up`; returns what the
    /// menu says of it.
    fn update(&mut self, cart: Cart, now: u64, look_up: &mut LookUp) -> String {
        match cart {
            Cart::Missing => {
                self.playing = None;
                "No SummerCart64 plugged in".into()
            }
            Cart::ConsoleOff => {
                self.playing = None;
                "The console is off".into()
            }
            // what's shown stays as it was
            Cart::Unavailable(why) => format!("Can't ask the SummerCart64: {why}"),
            Cart::Running(Some(header)) if header.is_menu() => {
                self.playing = None;
                "In the SummerCart64's menu".into()
            }
            Cart::Running(header) => {
                if self.playing.as_ref().is_some_and(|playing| playing.header == header) {
                    let playing = self.playing.as_mut().unwrap();
                    if playing.look_up_at.is_some_and(|at| now >= at) {
                        playing.look_up(now, look_up);
                    }
                } else {
                    self.playing = Some(self.identify(header, now, look_up));
                }
                let playing = self.playing.as_ref().unwrap();
                match &playing.presence.title {
                    Some(title) => format!("Playing {title}"),
                    None => "Playing a game".into(),
                }
            }
        }
    }

    /// The game with `header`, started at `now`.
    fn identify(&self, header: Option<Header>, now: u64, look_up: &mut LookUp) -> Playing {
        let mut playing = Playing {
            header: header.clone(),
            presence: Presence { title: None, url: None, cover: None, cover_name: None, since: now },
            title: None,
            hack: false,
            about: "No ROM header where the game's would be".into(),
            look_up_at: None,
        };
        let Some(header) = header else {
            return playing;
        };
        // a hack's own name, which a known ROM's title replaces
        playing.presence.title = Some(header.name.clone());
        if let Some(good_name) = self.catalog.good_name(&header) {
            let title = rom::title(good_name);
            playing.presence.title = Some(title.clone());
            playing.title = Some(title);
        } else if let Some(release) = self.catalog.release(&header) {
            // A ROM hack keeps the code of the game it was made from (or it's a dump of that game mupen64plus's
            // catalog hasn't got).
            playing.title = Some(rom::title(release));
            playing.hack = true;
        } else {
            // Homebrew, a build of your own: its header's name, nothing more.
            playing.about = format!("Not a game the catalogs know ({} {}): no art", header.code, header.checksums());
            return playing;
        }
        playing.look_up(now, look_up);
        playing
    }
}

impl Playing {
    fn look_up(&mut self, now: u64, look_up: &mut LookUp) {
        let Some(title) = self.title.clone() else {
            return;
        };
        self.look_up_at = None;
        let found = match look_up(&title) {
            Ok(Some(game)) if game.matched >= MINIMUM_MATCH => {
                let found = format!("IGDB: {} ({:.0}% alike)", game.name, game.matched * 100.0);
                if self.hack {
                    // its own name on the game's cover, not that game's title or page
                    self.presence.cover = game.cover;
                    self.presence.cover_name = Some(game.name);
                } else {
                    let name = Some(game.name);
                    self.presence = Presence { title: name.clone(), url: game.url, cover: game.cover, cover_name: name, ..self.presence.clone() };
                }
                found
            }
            Ok(Some(game)) => format!("{title}: IGDB's closest is {} ({:.0}% alike): no art", game.name, game.matched * 100.0),
            Ok(None) => format!("{title}: not on IGDB"),
            Err(e) => {
                self.look_up_at = Some(now + LOOK_UP_AGAIN);
                format!("{title}: {e}")
            }
        };
        self.about = match (&self.header, self.hack) {
            (Some(header), true) => format!("Based on {title} ({}). {found}", header.code),
            _ => found,
        };
    }
}

/// The player's settings: their Twitch app's keys, for IGDB.
#[derive(Debug, Default, PartialEq)]
pub struct Settings {
    pub twitch_client_id: String,
    pub twitch_client_secret: String,
}

impl Settings {
    pub fn path() -> PathBuf {
        let folder = if cfg!(windows) {
            PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
        } else if cfg!(target_os = "macos") {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/Application Support")
        } else {
            std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"))
        };
        folder.join("N64 Presence").join("settings.json")
    }

    /// The settings file's, which is made, empty, if there's none.
    pub fn load() -> Result<Settings, String> {
        let path = Settings::path();
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Settings::write_empty(&path).map_err(|e| format!("Can't make {}: {e}", path.display()))?;
                return Ok(Settings::default());
            }
            Err(e) => return Err(format!("Can't read {}: {e}", path.display())),
        };
        let settings: Value = serde_json::from_str(&text).map_err(|e| format!("The settings file isn't JSON: {e}"))?;
        let key = |name: &str| settings[name].as_str().unwrap_or_default().trim().to_string();
        Ok(Settings { twitch_client_id: key("twitch_client_id"), twitch_client_secret: key("twitch_client_secret") })
    }

    fn write_empty(path: &std::path::Path) -> std::io::Result<()> {
        std::fs::create_dir_all(path.parent().unwrap())?;
        let empty = json!({
            "about": "For box art and links from IGDB: a Twitch app's client ID and secret (dev.twitch.tv/console, Register Your Application, Client Type Confidential).",
            "twitch_client_id": "",
            "twitch_client_secret": "",
        });
        std::fs::write(path, serde_json::to_string_pretty(&empty).unwrap() + "\n")?;
        // the secret is the player's alone
        #[cfg(unix)]
        std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
        Ok(())
    }
}

pub struct Watcher {
    seen: Seen,
    igdb: Option<Igdb>,
    system: System,
    /// Whether to tell Discord (not when just looking: --scan).
    tell_discord: bool,
    discord: Option<Discord>,
    /// What Discord shows from this app (None: nothing), and when it was sent.
    shown: Option<Presence>,
    shown_at: Instant,
    discord_status: String,
}

impl Watcher {
    pub fn new(tell_discord: bool) -> Watcher {
        Watcher {
            seen: Seen { catalog: Catalog::built_in(), playing: None },
            igdb: None,
            system: System::new(),
            tell_discord,
            discord: None,
            shown: None,
            shown_at: Instant::now(),
            discord_status: String::new(),
        }
    }

    pub fn tick(&mut self) -> Status {
        let settings = Settings::load();
        let keys = settings.as_ref().map(|s| (s.twitch_client_id.clone(), s.twitch_client_secret.clone())).unwrap_or_default();
        if keys.0.is_empty() || keys.1.is_empty() {
            self.igdb = None;
        } else if !self.igdb.as_ref().is_some_and(|igdb| igdb.has_keys(&keys.0, &keys.1)) {
            self.igdb = Some(Igdb::new(&keys.0, &keys.1));
        }
        let cart = match self.cart_app() {
            Some(app) => Cart::Unavailable(format!("{app} is using it")),
            None => sc64::scan(),
        };
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        let igdb = &mut self.igdb;
        let settings_error = settings.err();
        let cart = self.seen.update(cart, now, &mut |title| match igdb {
            Some(igdb) => igdb.closest(title),
            None => Err(settings_error.clone().unwrap_or_else(|| "no Twitch keys in the settings file for IGDB".into())),
        });
        if self.tell_discord {
            self.show();
        }
        Status {
            cart,
            game: self.seen.playing.as_ref().map(|p| p.about.clone()),
            discord: self.discord_status.clone(),
            playing: self.seen.playing.is_some(),
        }
    }

    /// The first of CART_APPS that's open.
    fn cart_app(&mut self) -> Option<String> {
        self.system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
        self.system.processes().values().find_map(|process| {
            let name = process.name().to_string_lossy();
            let name = name.strip_suffix(".exe").unwrap_or(&name);
            CART_APPS.contains(&name).then(|| name.to_string())
        })
    }

    /// Tells Discord what's being played, if that's changed.
    fn show(&mut self) {
        let wanted = self.seen.playing.as_ref().map(|p| p.presence.clone());
        if APPLICATION_ID.is_empty() {
            self.discord_status = "Discord: this build has no Discord application ID".into();
            return;
        }
        if self.discord.is_none() {
            if wanted.is_none() {
                // nothing to show: Discord forgets a closed connection's presence
                self.discord_status = "Discord: showing nothing".into();
                return;
            }
            match Discord::connect(APPLICATION_ID) {
                Ok(discord) => {
                    self.discord = Some(discord);
                    self.shown = None;
                }
                Err(discord::Error::Lost(e) | discord::Error::Refused(e)) => {
                    self.discord_status = format!("Discord: {e}");
                    return;
                }
            }
        }
        if wanted == self.shown && self.shown_at.elapsed() < SHOW_AGAIN {
            return;
        }
        let discord = self.discord.as_mut().unwrap();
        self.discord_status = match discord.set_activity(wanted.as_ref().map(activity).as_ref()) {
            Ok(()) => match &wanted {
                Some(_) => "Discord: showing it".into(),
                None => "Discord: showing nothing".into(),
            },
            Err(discord::Error::Refused(e)) => format!("Discord refused it: {e}"),
            Err(discord::Error::Lost(e)) => {
                self.discord = None;
                self.shown = None;
                format!("Discord: {e}")
            }
        };
        if self.discord.is_some() {
            self.shown = wanted;
            self.shown_at = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rom::tests::header_bytes;

    const MARIO: [u32; 2] = [0x635A2BFF, 0x8B022326];

    fn seen() -> Seen {
        let ini = "[X]\nGoodName=Super Mario 64 (U) [!]\nCRC=635A2BFF 8B022326\n";
        let dat = "game (\n\tname \"Super Mario 64 (USA)\"\n\tserial \"NSME\"\n)\n";
        Seen { catalog: Catalog::parse(ini, dat), playing: None }
    }

    fn running(name: &[u8], crc: [u32; 2]) -> Cart {
        Cart::Running(Header::parse(&header_bytes(name, b"NSME", crc)))
    }

    /// Nothing but a title, from when it started.
    fn named(title: &str, since: u64) -> Presence {
        Presence { title: Some(title.into()), url: None, cover: None, cover_name: None, since }
    }

    fn igdb_game(name: &str, matched: f64) -> igdb::Game {
        igdb::Game { name: name.into(), url: Some("https://igdb/sm64".into()), cover: Some("https://igdb/sm64.jpg".into()), matched }
    }

    #[test]
    fn a_known_rom_alike_enough_to_igdb_s_game_gets_its_art() {
        let mut seen = seen();
        let mut asked = vec![];
        let said = seen.update(running(b"SUPER MARIO 64", MARIO), 100, &mut |title| {
            asked.push(title.to_string());
            Ok(Some(igdb_game("Super Mario 64", 1.0)))
        });
        assert_eq!(asked, ["Super Mario 64"]);
        assert_eq!(said, "Playing Super Mario 64");
        let playing = seen.playing.as_ref().unwrap();
        assert_eq!(playing.presence, Presence {
            title: Some("Super Mario 64".into()),
            url: Some("https://igdb/sm64".into()),
            cover: Some("https://igdb/sm64.jpg".into()),
            cover_name: Some("Super Mario 64".into()),
            since: 100,
        });
        // the same game, seconds later: not looked up again, its time going on from when it started
        seen.update(running(b"SUPER MARIO 64", MARIO), 105, &mut |_| panic!("looked up again"));
        assert_eq!(seen.playing.as_ref().unwrap().presence.since, 100);
    }

    #[test]
    fn a_game_less_alike_than_the_minimum_gets_no_art() {
        let mut seen = seen();
        seen.update(running(b"SUPER MARIO 64", MARIO), 100, &mut |_| Ok(Some(igdb_game("Super Mario Sixty", 0.79))));
        let playing = seen.playing.unwrap();
        assert_eq!(playing.presence, named("Super Mario 64", 100));
        assert!(playing.about.contains("79% alike"), "{}", playing.about);
    }

    #[test]
    fn a_rom_hack_is_its_own_name_on_the_cover_of_the_game_it_was_made_from() {
        // Usamune's practice ROM: Super Mario 64's code, its own name and checksums.
        let mut seen = seen();
        let mut asked = vec![];
        let said = seen.update(running(b"SM64 USAMUNE v1.94u", [0x71F2BEDD, 0xDE7D0F32]), 100, &mut |title| {
            asked.push(title.to_string());
            Ok(Some(igdb_game("Super Mario 64", 1.0)))
        });
        assert_eq!(asked, ["Super Mario 64"]);
        assert_eq!(said, "Playing SM64 USAMUNE v1.94u");
        let playing = seen.playing.unwrap();
        assert_eq!(playing.presence, Presence {
            cover: Some("https://igdb/sm64.jpg".into()),
            cover_name: Some("Super Mario 64".into()),
            ..named("SM64 USAMUNE v1.94u", 100)
        });
        assert_eq!(playing.about, "Based on Super Mario 64 (NSME). IGDB: Super Mario 64 (100% alike)");
    }

    #[test]
    fn a_rom_hack_whose_game_isn_t_alike_enough_is_its_name_alone() {
        let mut seen = seen();
        seen.update(running(b"SM64 USAMUNE v1.94u", [1, 2]), 100, &mut |_| Ok(Some(igdb_game("Super Mario Sixty", 0.79))));
        assert_eq!(seen.playing.unwrap().presence, named("SM64 USAMUNE v1.94u", 100));
    }

    #[test]
    fn a_rom_with_a_code_no_game_has_is_its_header_s_name_not_looked_up() {
        // Homebrew, or a build of your own.
        let mut seen = seen();
        let homebrew = Cart::Running(Header::parse(&header_bytes(b"MY GAME", b"NZZE", [1, 2])));
        let said = seen.update(homebrew, 100, &mut |_| panic!("looked up"));
        assert_eq!(said, "Playing MY GAME");
        let playing = seen.playing.unwrap();
        assert_eq!(playing.presence, named("MY GAME", 100));
        assert!(playing.about.contains("Not a game the catalogs know (NZZE 00000001 00000002)"), "{}", playing.about);
    }

    #[test]
    fn a_failed_look_up_is_tried_again_a_minute_on() {
        let mut seen = seen();
        seen.update(running(b"SUPER MARIO 64", MARIO), 100, &mut |_| Err("IGDB: no network".into()));
        assert_eq!(seen.playing.as_ref().unwrap().presence.cover, None);
        seen.update(running(b"SUPER MARIO 64", MARIO), 150, &mut |_| panic!("looked up too soon"));
        seen.update(running(b"SUPER MARIO 64", MARIO), 160, &mut |_| Ok(Some(igdb_game("Super Mario 64", 1.0))));
        let playing = seen.playing.unwrap();
        assert_eq!(playing.presence.cover.as_deref(), Some("https://igdb/sm64.jpg"));
        assert_eq!(playing.presence.since, 100);
    }

    #[test]
    fn the_menu_and_the_console_off_show_nothing_and_a_busy_cart_changes_nothing() {
        let mut seen = seen();
        let mut look_up = |_: &str| Ok(None);
        seen.update(running(b"SUPER MARIO 64", MARIO), 100, &mut look_up);
        assert!(seen.update(Cart::Unavailable("sc64deployer is using it".into()), 105, &mut look_up).contains("sc64deployer"));
        assert!(seen.playing.is_some(), "the game the netplay app is using the cartridge for is still shown");
        seen.update(Cart::Running(Header::parse(&header_bytes(b"N64FlashcartMenu", b"NEDE", [0, 0]))), 110, &mut look_up);
        assert_eq!(seen.playing, None);
        seen.update(running(b"SUPER MARIO 64", MARIO), 120, &mut look_up);
        assert_eq!(seen.playing.as_ref().unwrap().presence.since, 120, "a game started again starts its time again");
        assert_eq!(seen.update(Cart::ConsoleOff, 130, &mut look_up), "The console is off");
        assert_eq!(seen.playing, None);
        seen.update(running(b"SUPER MARIO 64", MARIO), 140, &mut look_up);
        seen.update(Cart::Missing, 150, &mut look_up);
        assert_eq!(seen.playing, None);
    }
}
