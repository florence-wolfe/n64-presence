//! Discord's Rich Presence, through the Discord app's local IPC: a Unix socket (a Mac's) or a named pipe
//! (Windows'), discord-ipc-0 to 9, carrying frames of a little-endian opcode and length, then JSON.

use serde_json::{Value, json};
use std::io::{Read, Write};

/// The Discord application whose presence this is: "Playing <its name>" is what Discord shows when no game's
/// title is in the presence.
pub const APPLICATION_ID: &str = "1586826534373826735";

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;
/// The longest frame Discord is believed: anything longer is the link out of step.
const LONGEST_FRAME: usize = 1 << 20;

/// What Discord shows for the game being played.
#[derive(Clone, Debug, PartialEq)]
pub struct Presence {
    /// Its title, if it has one.
    pub title: Option<String>,
    /// Its page.
    pub url: Option<String>,
    /// Its box art: for a ROM hack, the game's it was made from.
    pub cover: Option<String>,
    /// The name of the game the box art is of: the art's hover text.
    pub cover_name: Option<String>,
    /// When it started (Unix time, in seconds): Discord counts the time played from then.
    pub since: u64,
}

/// Text as Discord takes it in an activity: 2 to 128 characters.
fn fitted(text: &Option<String>) -> Option<String> {
    text.as_ref().filter(|t| t.chars().count() >= 2).map(|t| t.chars().take(128).collect())
}

/// The activity Discord is sent for `presence`: "Playing <title>" in the member list, the cover and page when
/// there are, and the time played.
pub fn activity(presence: &Presence) -> Value {
    let mut activity = json!({"type": 0, "timestamps": {"start": presence.since}});
    if let Some(title) = fitted(&presence.title) {
        activity["details"] = json!(title);
        // its status in the member list: the game's title, not the application's name
        activity["status_display_type"] = json!(2);
        if let Some(url) = &presence.url {
            activity["details_url"] = json!(url);
        }
    }
    if let Some(cover) = &presence.cover {
        activity["assets"] = json!({"large_image": cover});
        if let Some(name) = fitted(&presence.cover_name) {
            activity["assets"]["large_text"] = json!(name);
        }
        if let Some(url) = &presence.url {
            activity["assets"]["large_url"] = json!(url);
        }
    }
    if let Some(url) = &presence.url {
        activity["buttons"] = json!([{"label": "View on IGDB", "url": url}]);
    }
    activity
}

#[derive(Debug, PartialEq)]
pub enum Error {
    /// The connection is gone, or Discord closed it.
    Lost(String),
    /// Discord refused what it was sent; the connection is fine.
    Refused(String),
}

trait Pipe: Read + Write + Send {}
impl<T: Read + Write + Send> Pipe for T {}

pub struct Discord {
    pipe: Box<dyn Pipe>,
    nonce: u64,
}

impl Discord {
    /// Connects to the Discord app, as the application `client_id`.
    pub fn connect(client_id: &str) -> Result<Discord, Error> {
        let pipe = open_pipe().ok_or_else(|| Error::Lost("Discord isn't running".into()))?;
        Discord::over(pipe, client_id)
    }

    fn over(pipe: Box<dyn Pipe>, client_id: &str) -> Result<Discord, Error> {
        let mut discord = Discord { pipe, nonce: 0 };
        discord.send(HANDSHAKE, &json!({"v": 1, "client_id": client_id}))?;
        match discord.receive()? {
            (FRAME, reply) if reply["evt"] == "READY" => Ok(discord),
            (_, reply) => Err(Error::Lost(message(&reply, "Discord refused the connection"))),
        }
    }

    /// Shows `activity` as the player's, or none.
    pub fn set_activity(&mut self, activity: Option<&Value>) -> Result<(), Error> {
        self.nonce += 1;
        let nonce = self.nonce.to_string();
        let mut args = json!({"pid": std::process::id()});
        if let Some(activity) = activity {
            args["activity"] = activity.clone();
        }
        self.send(FRAME, &json!({"cmd": "SET_ACTIVITY", "args": args, "nonce": nonce}))?;
        loop {
            match self.receive()? {
                (PING, reply) => self.send(PONG, &reply)?,
                (CLOSE, reply) => return Err(Error::Lost(message(&reply, "Discord closed the connection"))),
                (_, reply) if reply["nonce"] == nonce.as_str() => {
                    return if reply["evt"] == "ERROR" {
                        Err(Error::Refused(message(&reply["data"], "Discord refused the presence")))
                    } else {
                        Ok(())
                    };
                }
                _ => {}
            }
        }
    }

    fn send(&mut self, op: u32, payload: &Value) -> Result<(), Error> {
        self.pipe.write_all(&frame(op, payload)).and_then(|()| self.pipe.flush()).map_err(lost)
    }

    fn receive(&mut self) -> Result<(u32, Value), Error> {
        let mut header = [0u8; 8];
        self.pipe.read_exact(&mut header).map_err(lost)?;
        let op = u32::from_le_bytes(header[..4].try_into().unwrap());
        let length = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
        if length > LONGEST_FRAME {
            return Err(Error::Lost("Discord's link is out of step".into()));
        }
        let mut body = vec![0u8; length];
        self.pipe.read_exact(&mut body).map_err(lost)?;
        Ok((op, serde_json::from_slice(&body).unwrap_or(Value::Null)))
    }
}

fn lost(e: std::io::Error) -> Error {
    Error::Lost(format!("lost Discord: {e}"))
}

/// Discord's message in `reply`, or `otherwise`.
fn message(reply: &Value, otherwise: &str) -> String {
    reply["message"].as_str().unwrap_or(otherwise).to_string()
}

fn frame(op: u32, payload: &Value) -> Vec<u8> {
    let body = payload.to_string().into_bytes();
    [&op.to_le_bytes()[..], &(body.len() as u32).to_le_bytes(), &body].concat()
}

/// The Discord app's socket, in the temporary folder its environment gives it: on a Mac, the user's (which
/// this app's own environment needn't name: opened by a program whose TMPDIR was /tmp, it looked there).
#[cfg(unix)]
fn open_pipe() -> Option<Box<dyn Pipe>> {
    let named = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"].iter().filter_map(|v| std::env::var(v).ok());
    let folders: Vec<String> = user_temp_folder().into_iter().chain(named).chain(["/tmp".into()]).collect();
    for folder in &folders {
        for i in 0..10 {
            if let Ok(socket) = std::os::unix::net::UnixStream::connect(std::path::Path::new(folder).join(format!("discord-ipc-{i}"))) {
                let timeout = Some(std::time::Duration::from_secs(5));
                socket.set_read_timeout(timeout).ok()?;
                socket.set_write_timeout(timeout).ok()?;
                return Some(Box::new(socket));
            }
        }
    }
    None
}

/// The user's temporary folder (/var/folders/…/T/), which a Mac's TMPDIR normally is.
#[cfg(target_os = "macos")]
fn user_temp_folder() -> Option<String> {
    let mut folder = vec![0u8; 1024];
    // its length, with the NUL that ends it
    let length = unsafe { libc::confstr(libc::_CS_DARWIN_USER_TEMP_DIR, folder.as_mut_ptr().cast(), folder.len()) };
    if length == 0 || length > folder.len() {
        return None;
    }
    folder.truncate(length - 1);
    String::from_utf8(folder).ok()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn user_temp_folder() -> Option<String> {
    None
}

#[cfg(windows)]
fn open_pipe() -> Option<Box<dyn Pipe>> {
    (0..10)
        .find_map(|i| std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{i}")).ok())
        .map(|pipe| Box::new(pipe) as Box<dyn Pipe>)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> Presence {
        Presence {
            title: Some("Super Mario 64".into()),
            url: Some("https://www.igdb.com/games/super-mario-64".into()),
            cover: Some("https://images.igdb.com/igdb/image/upload/t_cover_big/co721v.jpg".into()),
            cover_name: Some("Super Mario 64".into()),
            since: 1_798_000_000,
        }
    }

    #[test]
    fn a_frame_is_its_opcode_and_length_then_its_json() {
        assert_eq!(frame(1, &json!({"a": 1})), [1, 0, 0, 0, 7, 0, 0, 0, b'{', b'"', b'a', b'"', b':', b'1', b'}']);
    }

    #[test]
    fn a_game_on_igdb_has_its_title_cover_and_page() {
        let url = "https://www.igdb.com/games/super-mario-64";
        assert_eq!(activity(&game()), json!({
            "type": 0,
            "timestamps": {"start": 1_798_000_000u64},
            "details": "Super Mario 64",
            "status_display_type": 2,
            "details_url": url,
            "assets": {"large_image": "https://images.igdb.com/igdb/image/upload/t_cover_big/co721v.jpg", "large_text": "Super Mario 64", "large_url": url},
            "buttons": [{"label": "View on IGDB", "url": url}],
        }));
    }

    #[test]
    fn a_rom_hack_has_its_own_name_on_its_game_s_cover() {
        let hack = Presence { title: Some("SM64 USAMUNE v1.94u".into()), url: None, ..game() };
        assert_eq!(activity(&hack), json!({
            "type": 0,
            "timestamps": {"start": 1_798_000_000u64},
            "details": "SM64 USAMUNE v1.94u",
            "status_display_type": 2,
            "assets": {"large_image": "https://images.igdb.com/igdb/image/upload/t_cover_big/co721v.jpg", "large_text": "Super Mario 64"},
        }));
    }

    #[test]
    fn a_rom_without_a_match_has_only_its_name() {
        let rom = Presence { title: Some("SM64 SPLITSCREEN".into()), url: None, cover: None, cover_name: None, since: 5 };
        assert_eq!(activity(&rom), json!({"type": 0, "timestamps": {"start": 5}, "details": "SM64 SPLITSCREEN", "status_display_type": 2}));
        // Discord takes 2 to 128 characters of details.
        let short = Presence { title: Some("X".into()), ..rom.clone() };
        assert_eq!(activity(&short), json!({"type": 0, "timestamps": {"start": 5}}));
        let long = Presence { title: Some("y".repeat(200)), ..rom };
        assert_eq!(activity(&long)["details"].as_str().unwrap().len(), 128);
    }

    /// The frames Discord's side got, as (opcode, JSON).
    #[cfg(unix)]
    type Got = std::thread::JoinHandle<Vec<(u32, Value)>>;

    /// Discord's side of the IPC, on the other end of a socket, answering each frame with the next of `answers`.
    #[cfg(unix)]
    fn discord_answering(answers: Vec<(u32, Value)>) -> (Box<dyn Pipe>, Got) {
        let (app, mut discord) = std::os::unix::net::UnixStream::pair().unwrap();
        let side = std::thread::spawn(move || {
            let mut got = vec![];
            for (op, mut answer) in answers {
                let mut header = [0u8; 8];
                discord.read_exact(&mut header).unwrap();
                let mut body = vec![0u8; u32::from_le_bytes(header[4..].try_into().unwrap()) as usize];
                discord.read_exact(&mut body).unwrap();
                let frame_got: Value = serde_json::from_slice(&body).unwrap();
                if answer["nonce"] == "same" {
                    answer["nonce"] = frame_got["nonce"].clone();
                }
                got.push((u32::from_le_bytes(header[..4].try_into().unwrap()), frame_got));
                discord.write_all(&frame(op, &answer)).unwrap();
            }
            got
        });
        (Box::new(app), side)
    }

    #[cfg(unix)]
    #[test]
    fn the_app_says_hello_then_sets_and_clears_the_activity() {
        let (pipe, side) = discord_answering(vec![
            (FRAME, json!({"cmd": "DISPATCH", "evt": "READY", "data": {"v": 1}})),
            (FRAME, json!({"cmd": "SET_ACTIVITY", "evt": null, "nonce": "same"})),
            (FRAME, json!({"cmd": "SET_ACTIVITY", "evt": "ERROR", "data": {"code": 4000, "message": "child \"activity\" fails"}, "nonce": "same"})),
            (FRAME, json!({"cmd": "SET_ACTIVITY", "evt": null, "nonce": "same"})),
        ]);
        let mut discord = Discord::over(pipe, "123").unwrap();
        assert_eq!(discord.set_activity(Some(&activity(&game()))), Ok(()));
        assert_eq!(discord.set_activity(Some(&json!({}))), Err(Error::Refused("child \"activity\" fails".into())));
        assert_eq!(discord.set_activity(None), Ok(()));
        let got = side.join().unwrap();
        assert_eq!(got[0], (HANDSHAKE, json!({"v": 1, "client_id": "123"})));
        assert_eq!(got[1].1["cmd"], "SET_ACTIVITY");
        assert_eq!(got[1].1["args"]["activity"]["details"], "Super Mario 64");
        assert_eq!(got[1].1["args"]["pid"], std::process::id());
        assert_eq!(got[3].1["args"], json!({"pid": std::process::id()}), "a cleared activity is none");
    }

    /// With the Discord app running: it's found, and it refuses an application that doesn't exist (as it would
    /// a build's wrong APPLICATION_ID) rather than not answering, whatever TMPDIR is (/tmp in Claude's shell).
    /// `cargo test -- --ignored real_discord`
    #[test]
    #[ignore]
    fn real_discord_refuses_a_made_up_application() {
        match Discord::connect("1") {
            Err(Error::Lost(e)) => assert!(e.to_lowercase().contains("client id"), "{e}"),
            other => panic!("{:?}", other.err()),
        }
    }

    /// With the Discord app running: it takes a game's presence (an external cover, the links, the button, the
    /// member list's title), shown for a few seconds, then none. `cargo test -- --ignored real_discord`
    #[test]
    #[ignore]
    fn real_discord_takes_a_game_s_presence() {
        let mut discord = Discord::connect(APPLICATION_ID).unwrap_or_else(|e| panic!("{e:?}"));
        let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        assert_eq!(discord.set_activity(Some(&activity(&Presence { since, ..game() }))), Ok(()));
        std::thread::sleep(std::time::Duration::from_secs(3));
        assert_eq!(discord.set_activity(None), Ok(()));
    }

    #[cfg(unix)]
    #[test]
    fn a_wrong_application_id_is_refused() {
        let (pipe, _side) = discord_answering(vec![(CLOSE, json!({"code": 4000, "message": "Invalid Client ID"}))]);
        assert_eq!(Discord::over(pipe, "nope").err(), Some(Error::Lost("Invalid Client ID".into())));
    }
}
