//! The SummerCart64, through its USB serial port (its docs' 03_usb_interface.md): what the console is running,
//! read without changing anything on the cartridge. How the link is reset and its packets read is
//! sm64coopdx-console's netplay/app/src/sc64.rs's.

use crate::rom::Header;
use serialport::{ClearBuffer, SerialPort, SerialPortType};
use std::io::{Read, Write};
use std::time::{Duration, Instant};

const VID: u16 = 0x0403;
const PID: u16 = 0x6014;
const RESET_TIMEOUT: Duration = Duration::from_secs(1);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(2);
/// The port's timeout, which serialport uses for writes (reads only take what has arrived).
const WRITE_TIMEOUT: Duration = Duration::from_millis(100);
/// Tries at resetting the link and identifying the cartridge: the first sometimes gets no answer (2 scans in
/// 25, 2026-12-27), and the next does.
const OPEN_ATTEMPTS: u32 = 3;
/// How long the identifying command, after a reset, is waited for before trying again: the cartridge answers in
/// a few milliseconds, and the scan holds its port meanwhile.
const IDENTIFY_TIMEOUT: Duration = Duration::from_millis(250);

/// What the cartridge says.
#[derive(Debug, PartialEq)]
pub enum Cart {
    /// None is plugged in.
    Missing,
    /// One is, but it can't be asked now: another app has it, or it didn't answer.
    Unavailable(String),
    ConsoleOff,
    /// The console is on, running the ROM with this header (None: there's no ROM header where it would be).
    Running(Option<Header>),
}

/// Asks the cartridge what the console is running.
pub fn scan() -> Cart {
    let ports = find();
    let mut failures = vec![];
    for name in &ports {
        match ask(name) {
            Ok(cart) => return cart,
            Err(e) => failures.push(format!("{name}: {e}")),
        }
    }
    if failures.is_empty() { Cart::Missing } else { Cart::Unavailable(failures.join("; ")) }
}

fn ask(name: &str) -> Result<Cart, String> {
    // serialport opens it for this app alone (a Mac's TIOCEXCL; Windows' ports are anyway), so an app that
    // opens it meanwhile is refused rather than talking over this one.
    let port = serialport::new(name, 115_200).timeout(WRITE_TIMEOUT).open().map_err(|e| e.to_string())?;
    let mut link = Link { port, incoming: vec![] };
    link.start()?;
    if !console_on(&link.command(b'?', 0, 0)?) {
        return Ok(Cart::ConsoleOff);
    }
    // The ROM the console runs starts the cartridge's memory (its SDRAM, at 0).
    Ok(Cart::Running(Header::parse(&link.command(b'm', 0, 0x40)?)))
}

/// Whether the console is on, from DEBUG_GET's answer: its CIC step (the last byte's top half) is past
/// "unavailable" (0) and "power off" (1), as sc64deployer's is_console_powered_on has it.
pub fn console_on(debug: &[u8]) -> bool {
    debug.len() == 8 && debug[7] >> 4 >= 2
}

/// The cartridge's ports, likeliest first. A Mac can list one cartridge twice: with FTDI's driver installed
/// beside Apple's, the port named after the cartridge's serial number answers and Apple's (usbserial-N)
/// doesn't. So call-out ports (cu) named after the cartridge come first.
fn rank_ports(mut ports: Vec<String>) -> Vec<String> {
    ports.sort_by_key(|name| (!name.contains("/cu."), !name.contains("SC64")));
    ports
}

/// The SummerCart64's serial ports, by its USB ids and name.
fn find() -> Vec<String> {
    let ports = serialport::available_ports().unwrap_or_default();
    let found = ports
        .into_iter()
        .filter(|p| match &p.port_type {
            SerialPortType::UsbPort(usb) => {
                usb.vid == VID
                    && usb.pid == PID
                    && (usb.product.as_deref() == Some("SC64") || usb.serial_number.as_deref().is_some_and(|s| s.starts_with("SC64")))
            }
            _ => false,
        })
        .map(|p| p.port_name)
        .collect();
    rank_ports(found)
}

/// A packet from the cartridge.
#[derive(Debug, PartialEq)]
enum Packet {
    /// The response to a command (`CMP`, `RSP` in the docs), or its error (`ERR`).
    Response { id: u8, error: bool, data: Vec<u8> },
    /// Something the console or the cartridge sent on its own (`PKT`), which this app has no use for.
    Async,
}

/// Takes the complete packets off the front of `buffer`.
fn parse_packets(buffer: &mut Vec<u8>) -> Result<Vec<Packet>, String> {
    let mut packets = vec![];
    let mut at = 0;
    while buffer.len() - at >= 8 {
        let length = u32::from_be_bytes(buffer[at + 4..at + 8].try_into().unwrap()) as usize;
        if buffer.len() - at < 8 + length {
            break;
        }
        let id = buffer[at + 3];
        let data = buffer[at + 8..at + 8 + length].to_vec();
        packets.push(match &buffer[at..at + 3] {
            b"CMP" | b"RSP" => Packet::Response { id, error: false, data },
            b"ERR" => Packet::Response { id, error: true, data },
            b"PKT" => Packet::Async,
            token => return Err(format!("unexpected packet {token:?} from the SummerCart64")),
        });
        at += 8 + length;
    }
    buffer.drain(..at);
    Ok(packets)
}

struct Link {
    port: Box<dyn SerialPort>,
    incoming: Vec<u8>,
}

impl Link {
    /// Resets the link and checks that a SummerCart64 answers.
    fn start(&mut self) -> Result<(), String> {
        let mut attempt = 1;
        loop {
            match self.reset().and_then(|()| self.command_within(IDENTIFY_TIMEOUT, b'v', 0, 0)) {
                Ok(id) if id == b"SCv2" => return Ok(()),
                Ok(id) => return Err(format!("it answers as {id:?}, not a SummerCart64 v2")),
                Err(_) if attempt < OPEN_ATTEMPTS => attempt += 1,
                Err(e) => return Err(e),
            }
        }
    }

    /// Resets the serial link (it can be out of step after an aborted transfer): DTR high until the cartridge
    /// raises DSR, clear the buffers, then DTR low until it drops DSR.
    fn reset(&mut self) -> Result<(), String> {
        for level in [true, false] {
            self.port.write_data_terminal_ready(level).map_err(|e| e.to_string())?;
            let start = Instant::now();
            while self.port.read_data_set_ready().map_err(|e| e.to_string())? != level {
                if start.elapsed() > RESET_TIMEOUT {
                    return Err("the SummerCart64 didn't answer the reset".into());
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            if level {
                self.port.clear(ClearBuffer::All).map_err(|e| e.to_string())?;
                self.incoming.clear();
            }
        }
        Ok(())
    }

    /// Runs a command and waits for its response.
    fn command(&mut self, id: u8, arg0: u32, arg1: u32) -> Result<Vec<u8>, String> {
        self.command_within(RESPONSE_TIMEOUT, id, arg0, arg1)
    }

    fn command_within(&mut self, timeout: Duration, id: u8, arg0: u32, arg1: u32) -> Result<Vec<u8>, String> {
        let mut packet = b"CMD".to_vec();
        packet.push(id);
        packet.extend(arg0.to_be_bytes());
        packet.extend(arg1.to_be_bytes());
        self.port.write_all(&packet).map_err(|e| e.to_string())?;
        let start = Instant::now();
        loop {
            for packet in parse_packets(&mut self.incoming)? {
                if let Packet::Response { id: answered, error, data } = packet
                    && answered == id
                {
                    return if error { Err(format!("command {:?} failed", char::from(id))) } else { Ok(data) };
                }
            }
            if start.elapsed() > timeout {
                return Err(format!("the SummerCart64 didn't answer command {:?}", char::from(id)));
            }
            std::thread::sleep(Duration::from_millis(1)); // reads don't wait
            self.read_waiting()?;
        }
    }

    /// Adds what has arrived on the port to `incoming`, without waiting.
    fn read_waiting(&mut self) -> Result<(), String> {
        let waiting = self.port.bytes_to_read().map_err(|e| e.to_string())? as usize;
        if waiting > 0 {
            let mut buf = vec![0u8; waiting];
            match self.port.read(&mut buf) {
                Ok(n) => self.incoming.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(())
    }
}

/// What's still waiting to go out is dropped: closing the port would wait for the cartridge to take it.
impl Drop for Link {
    fn drop(&mut self) {
        let _ = self.port.clear(ClearBuffer::Output);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(token: &[u8; 3], id: u8, data: &[u8]) -> Vec<u8> {
        [&token[..], &[id], &(data.len() as u32).to_be_bytes(), data].concat()
    }

    #[test]
    fn packets_split_anywhere() {
        let stream = [packet(b"CMP", b'v', b"SCv2"), packet(b"PKT", b'I', b"log\n"), packet(b"ERR", b'm', &[])].concat();
        let mut buffer = vec![];
        let mut packets = vec![];
        for &b in &stream {
            buffer.push(b);
            packets.extend(parse_packets(&mut buffer).unwrap());
        }
        assert_eq!(packets, vec![
            Packet::Response { id: b'v', error: false, data: b"SCv2".to_vec() },
            Packet::Async,
            Packet::Response { id: b'm', error: true, data: vec![] },
        ]);
        assert!(buffer.is_empty());
    }

    #[test]
    fn garbage_is_an_error() {
        let mut buffer = packet(b"XYZ", 0, &[]);
        assert!(parse_packets(&mut buffer).is_err());
    }

    #[test]
    fn the_cic_step_says_whether_the_console_is_on() {
        let debug = |step: u8| [0, 0, 0, 0, 0, 0, 0, step << 4 | 0x5];
        assert!(!console_on(&debug(0))); // unavailable
        assert!(!console_on(&debug(1))); // power off
        assert!(console_on(&debug(8))); // compare algorithm: a game or the menu running
        assert!(!console_on(&[0x80]));
    }

    #[test]
    fn the_port_named_after_the_cartridge_comes_first() {
        let ports = ["/dev/tty.usbserial-SC64AB12", "/dev/cu.usbserial-2", "/dev/cu.usbserial-SC64AB12", "/dev/tty.usbserial-2"];
        let ranked = rank_ports(ports.iter().map(|p| p.to_string()).collect());
        assert_eq!(ranked, ["/dev/cu.usbserial-SC64AB12", "/dev/cu.usbserial-2", "/dev/tty.usbserial-SC64AB12", "/dev/tty.usbserial-2"]);
        assert_eq!(rank_ports(vec!["COM3".into()]), ["COM3"]);
    }

    /// With a real cartridge plugged in: it answers, the console on or off. `cargo test -- --ignored real --nocapture`
    #[test]
    #[ignore]
    fn a_real_cartridge_answers() {
        let cart = scan();
        eprintln!("{cart:?}");
        assert!(matches!(cart, Cart::ConsoleOff | Cart::Running(_)), "{cart:?}");
    }
}
