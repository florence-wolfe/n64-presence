//! What the console is running: the header at its ROM's start, and the name mupen64plus's ROM catalog
//! (resources/mupen64plus.ini, from mupen64plus-core) knows that ROM by.

use std::collections::HashMap;

/// A ROM's header: its first 64 bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    /// The name in it (at 0x20, 20 bytes), as its makers wrote it: "SUPER MARIO 64".
    pub name: String,
    /// Its game code (at 0x3B): the medium, two letters for the game, the region ("NSME").
    pub code: String,
    /// The checksums of its first megabyte of code (at 0x10), which tell releases and revisions apart.
    pub crc: [u32; 2],
}

impl Header {
    /// The header in `bytes`, a ROM's first 64 in the console's byte order (.z64), which is how the cartridge
    /// holds every ROM. None if they aren't one: a ROM starts with 0x80.
    pub fn parse(bytes: &[u8]) -> Option<Header> {
        if bytes.len() < 0x40 || bytes[0] != 0x80 {
            return None;
        }
        let word = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
        Some(Header { name: text(&bytes[0x20..0x34]), code: text(&bytes[0x3B..0x3F]), crc: [word(0x10), word(0x14)] })
    }

    /// The checksums as the catalog writes them: "635A2BFF 8B022326".
    pub fn checksums(&self) -> String {
        format!("{:08X} {:08X}", self.crc[0], self.crc[1])
    }

    /// Whether it's the SummerCart64's menu, which its bootloader loads where a game's ROM goes.
    pub fn is_menu(&self) -> bool {
        self.name == "N64FlashcartMenu"
    }
}

/// A header's text: ASCII padded with spaces or NULs, where Japanese names have half-width katakana (Shift
/// JIS's 0xA1-0xDF, Unicode's U+FF61-U+FF9F).
fn text(bytes: &[u8]) -> String {
    let text: String = bytes
        .iter()
        .map(|&b| match b {
            0x20..=0x7E => char::from(b),
            0xA1..=0xDF => char::from_u32(0xFF61 + u32::from(b - 0xA1)).unwrap(),
            _ => ' ',
        })
        .collect();
    text.trim().to_string()
}

/// mupen64plus's catalog: the GoodN64 name of every ROM it knows ("Super Mario 64 (U) [!]"), by its header's checksums.
pub struct Catalog {
    names: HashMap<String, String>,
}

impl Catalog {
    pub fn built_in() -> Catalog {
        Catalog::parse(include_str!("../resources/mupen64plus.ini"))
    }

    /// The catalog's text: a section a ROM, its name (GoodName) before its checksums (CRC).
    pub fn parse(ini: &str) -> Catalog {
        let mut names = HashMap::new();
        let mut name = None;
        for line in ini.lines().map(str::trim) {
            if line.starts_with('[') {
                name = None;
            } else if let Some(good_name) = line.strip_prefix("GoodName=") {
                name = Some(good_name);
            } else if let (Some(crc), Some(good_name)) = (line.strip_prefix("CRC="), name) {
                // A bad dump can have a good one's checksums (they're of its first megabyte): the verified dump's
                // name ([!]) is the one kept.
                let kept = names.entry(crc.to_uppercase()).or_insert_with(|| good_name.to_string());
                if good_name.contains("[!]") {
                    *kept = good_name.to_string();
                }
            }
        }
        Catalog { names }
    }

    /// The GoodN64 name of the ROM with `header`'s checksums, if the catalog knows it.
    pub fn good_name(&self, header: &Header) -> Option<&str> {
        self.names.get(&header.checksums()).map(String::as_str)
    }
}

/// A GoodN64 name as the game's title: without its tags ("(U)", "(V1.1)", "[!]") and with an article moved back
/// to the front, so "Legend of Zelda, The - Ocarina of Time (U) (V1.2) [!]" is "The Legend of Zelda: Ocarina of Time".
pub fn title(good_name: &str) -> String {
    let end = [good_name.find(" ("), good_name.find(" [")].into_iter().flatten().min().unwrap_or(good_name.len());
    let parts: Vec<String> = good_name[..end]
        .split(" - ")
        .map(|part| {
            for article in ["The", "A", "An"] {
                if let Some(rest) = part.strip_suffix(&format!(", {article}")) {
                    return format!("{article} {rest}");
                }
            }
            part.to_string()
        })
        .collect();
    parts.join(": ")
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A header: `name` at 0x20, `code` at 0x3B, `crc` at 0x10.
    pub fn header_bytes(name: &[u8], code: &[u8; 4], crc: [u32; 2]) -> Vec<u8> {
        let mut bytes = vec![0u8; 0x40];
        bytes[..4].copy_from_slice(&[0x80, 0x37, 0x12, 0x40]);
        bytes[0x10..0x14].copy_from_slice(&crc[0].to_be_bytes());
        bytes[0x14..0x18].copy_from_slice(&crc[1].to_be_bytes());
        bytes[0x20..0x34].fill(b' ');
        bytes[0x20..0x20 + name.len()].copy_from_slice(name);
        bytes[0x3B..0x3F].copy_from_slice(code);
        bytes
    }

    #[test]
    fn a_header_has_the_name_code_and_checksums() {
        // Super Mario 64 (USA)'s, as the cartridge holds it.
        let header = Header::parse(&header_bytes(b"SUPER MARIO 64", b"NSME", [0x635A2BFF, 0x8B022326])).unwrap();
        assert_eq!(header, Header { name: "SUPER MARIO 64".into(), code: "NSME".into(), crc: [0x635A2BFF, 0x8B022326] });
        assert_eq!(header.checksums(), "635A2BFF 8B022326");
        assert!(!header.is_menu());
    }

    #[test]
    fn the_menu_is_known_by_its_header() {
        // The SummerCart64's memory with its menu running (sc64deployer dump 0x0 0x40, 2026-12-27): no checksums.
        let mut bytes = [0u8; 0x40];
        bytes[..12].copy_from_slice(&[0x80, 0x37, 0x12, 0x40, 0, 0, 0, 0, 0x80, 0, 0x04, 0]);
        bytes[0x20..0x30].copy_from_slice(b"N64FlashcartMenu");
        bytes[0x38..0x40].copy_from_slice(&[0x01, 0x00, 0x00, b'N', b'E', b'D', b'E', 0x0B]);
        let header = Header::parse(&bytes).unwrap();
        assert!(header.is_menu());
        assert_eq!(header.code, "NEDE");
    }

    #[test]
    fn memory_without_a_rom_has_no_header() {
        assert_eq!(Header::parse(&[0; 0x40]), None);
        assert_eq!(Header::parse(&[0x80; 0x20]), None);
    }

    #[test]
    fn japanese_names_keep_their_katakana() {
        // ﾏﾘｵ (mario) in half-width katakana.
        let header = Header::parse(&header_bytes(&[0xCF, 0xD8, 0xB5, b' ', b'6', b'4'], b"NXXJ", [1, 2])).unwrap();
        assert_eq!(header.name, "ﾏﾘｵ 64");
    }

    #[test]
    fn titles_lose_their_tags_and_get_their_article_back() {
        assert_eq!(title("Super Mario 64 (U) [!]"), "Super Mario 64");
        assert_eq!(title("Legend of Zelda, The - Ocarina of Time (U) (V1.2) [!]"), "The Legend of Zelda: Ocarina of Time");
        assert_eq!(title("007 - The World is Not Enough (E) (M3) [!]"), "007: The World is Not Enough");
        assert_eq!(title("007 - Goldfinger"), "007: Goldfinger");
    }

    #[test]
    fn a_verified_dump_s_name_wins_its_checksums() {
        let ini = "[A]\nGoodName=Game (U) [b1]\nCRC=0000ABCD 00001234\n\n[B]\nGoodName=Game (U) [!]\nCRC=0000abcd 00001234\n\n[C]\nGoodName=Game (U) [o1]\nCRC=0000ABCD 00001234\n";
        let catalog = Catalog::parse(ini);
        let header = Header { name: String::new(), code: String::new(), crc: [0xABCD, 0x1234] };
        assert_eq!(catalog.good_name(&header), Some("Game (U) [!]"));
        assert_eq!(catalog.good_name(&Header { crc: [1, 2], ..header }), None);
    }

    #[test]
    fn the_built_in_catalog_knows_super_mario_64() {
        let header = Header::parse(&header_bytes(b"SUPER MARIO 64", b"NSME", [0x635A2BFF, 0x8B022326])).unwrap();
        assert_eq!(Catalog::built_in().good_name(&header), Some("Super Mario 64 (U) [!]"));
    }
}
