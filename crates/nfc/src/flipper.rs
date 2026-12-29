//! Read and write Flipper Zero `.nfc` dump files.
//!
//! A Flipper Zero is not a PC/SC reader: the host cannot send it APDUs. What it
//! does do well is read and write cards on its own and keep them as `.nfc`
//! text files. This module converts between those files and the card data
//! OxIDentity already works with, so a card can travel either way:
//!
//! * read a card on the Flipper, open the `.nfc` file here to see or reuse it;
//! * build a `.nfc` file here, copy it to the Flipper and write it to a card.
//!
//! MIFARE Classic files are written in the current format (Version 4), NTAG /
//! Ultralight files in the long-standing Version 2 form; both are what this
//! firmware reads and writes itself.

use crate::{CardType, Error, Result, first_block, ndef, parse_hex, sector_blocks};
use oxidentity_lang::{l, tr};

/// Hex bytes with a space between them, as a `.nfc` file writes them.
fn sp(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(" ")
}

/// A contactless card as a Flipper `.nfc` file holds it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dump {
    pub kind: CardType,
    pub uid: Vec<u8>,
    /// ATQA and SAK as the file stores them; kept verbatim.
    pub atqa: [u8; 2],
    pub sak: u8,
    /// MIFARE Classic: one entry per block in order, `None` for `??` (unknown).
    pub blocks: Vec<Option<[u8; 16]>>,
    /// NTAG / Ultralight: one entry per 4-byte page.
    pub pages: Vec<[u8; 4]>,
    /// Extra NTAG lines (Signature, Mifare version, counters) kept for saving.
    extra: Vec<(String, String)>,
}

/// The three NTAG kinds we can build a file for: name, total pages, CC size
/// byte and the eight CAPABILITY/version bytes the Flipper writes.
struct Ntag {
    name: &'static str,
    pages: usize,
    cc_size: u8,
    version: [u8; 8],
}
const NTAGS: [Ntag; 3] = [
    Ntag { name: "NTAG213", pages: 45, cc_size: 0x12, version: [0x00, 0x04, 0x04, 0x02, 0x01, 0x00, 0x0F, 0x03] },
    Ntag { name: "NTAG215", pages: 135, cc_size: 0x3E, version: [0x00, 0x04, 0x04, 0x02, 0x01, 0x00, 0x11, 0x03] },
    Ntag { name: "NTAG216", pages: 231, cc_size: 0x6D, version: [0x00, 0x04, 0x04, 0x02, 0x01, 0x00, 0x13, 0x03] },
];

fn classic_type(kind: CardType) -> Option<&'static str> {
    match kind {
        CardType::ClassicMini => Some("Mini"),
        CardType::Classic1K => Some("1K"),
        CardType::Classic4K => Some("4K"),
        _ => None,
    }
}

/// Number of blocks on a MIFARE Classic card of this kind.
fn classic_blocks(kind: CardType) -> usize {
    (0..kind.sectors()).map(|s| sector_blocks(s) as usize).sum()
}

fn parse16(s: &str) -> Option<Option<[u8; 16]>> {
    if s.split_whitespace().any(|t| t.contains('?')) {
        return Some(None); // '??': the Flipper never read this block.
    }
    let b = parse_hex(s).ok()?;
    (b.len() == 16).then(|| Some(b.try_into().unwrap()))
}

fn bad(s: impl Into<String>) -> Error {
    Error::Msg(s.into())
}

impl Dump {
    /// Parse the text of a `.nfc` file.
    pub fn parse(text: &str) -> Result<Dump> {
        if !text.contains("Filetype: Flipper NFC device") {
            return Err(bad(l("Dit is geen Flipper .nfc-bestand", "This is not a Flipper .nfc file")));
        }
        let mut d = Dump::default();
        let mut classic_name = None;
        // Blocks and pages may arrive out of order; place them by index.
        let mut blocks: Vec<(usize, Option<[u8; 16]>)> = vec![];
        let mut pages: Vec<(usize, [u8; 4])> = vec![];
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, val)) = line.split_once(':') else { continue };
            let (key, val) = (key.trim(), val.trim());
            match key {
                "Device type" => {
                    d.kind = match val {
                        "Mifare Classic" => CardType::Classic1K, // refined by "Mifare Classic type"
                        v if v.starts_with("NTAG") || v.contains("Ultralight") => CardType::Ultralight,
                        _ => CardType::Unknown,
                    };
                    if d.kind == CardType::Ultralight {
                        d.extra.push(("Device type".into(), val.into()));
                    }
                }
                "Mifare Classic type" => {
                    classic_name = Some(val.to_string());
                    d.kind = match val {
                        "Mini" => CardType::ClassicMini,
                        "4K" => CardType::Classic4K,
                        _ => CardType::Classic1K,
                    };
                }
                "UID" => d.uid = parse_hex(val).map_err(|_| bad(tr!("Ongeldige UID: {val}", "Invalid UID: {val}")))?,
                "ATQA" => {
                    let b = parse_hex(val).unwrap_or_default();
                    d.atqa = [b.first().copied().unwrap_or(0), b.get(1).copied().unwrap_or(0)];
                }
                "SAK" => d.sak = parse_hex(val).ok().and_then(|b| b.first().copied()).unwrap_or(0),
                _ if key.starts_with("Block ") => {
                    let i: usize = key[6..].parse().map_err(|_| bad(l("Fout bloknummer", "Bad block number")))?;
                    let b = parse16(val).ok_or_else(|| bad(tr!("Fout in blok {i}", "Bad block {i}")))?;
                    blocks.push((i, b));
                }
                _ if key.starts_with("Page ") => {
                    let i: usize = key[5..].parse().map_err(|_| bad(l("Fout paginanummer", "Bad page number")))?;
                    let raw = parse_hex(val).map_err(|_| bad(tr!("Fout in pagina {i}", "Bad page {i}")))?;
                    let mut p = [0u8; 4];
                    p[..raw.len().min(4)].copy_from_slice(&raw[..raw.len().min(4)]);
                    pages.push((i, p));
                }
                // Keep NTAG side data so a loaded file can be saved again whole.
                "Signature" | "Mifare version" | "Pages total" => d.extra.push((key.into(), val.into())),
                _ if key.starts_with("Counter ") || key.starts_with("Tearing ") => {
                    d.extra.push((key.into(), val.into()))
                }
                _ => {}
            }
        }
        if let Some(n) = classic_name {
            classic_name_check(&n)?;
        }
        // Place blocks and pages at their own index; a missing line is a gap.
        if !blocks.is_empty() {
            let len = (blocks.iter().map(|(i, _)| *i).max().unwrap() + 1).max(classic_blocks(d.kind));
            d.blocks = vec![None; len];
            for (i, b) in blocks {
                if i < len {
                    d.blocks[i] = b;
                }
            }
        }
        if !pages.is_empty() {
            let len = pages.iter().map(|(i, _)| *i).max().unwrap() + 1;
            d.pages = vec![[0u8; 4]; len];
            for (i, p) in pages {
                d.pages[i] = p;
            }
        }
        Ok(d)
    }

    /// A MIFARE Classic card from a full dump (block-ordered, with trailers), as
    /// [`crate::Card::read_all`] produces.
    pub fn from_classic(kind: CardType, uid: &[u8], dump: &[u8]) -> Result<Dump> {
        if classic_type(kind).is_none() {
            return Err(bad(tr!("{} is geen MIFARE Classic", "{} is not MIFARE Classic", kind.label())));
        }
        if dump.len() != classic_blocks(kind) * 16 {
            return Err(bad(l("De dump past niet bij dit kaarttype", "The dump does not fit this card type")));
        }
        let (sak, atqa) = match kind {
            CardType::Classic4K => (0x18, [0x00, 0x02]),
            _ => (0x08, [0x00, 0x04]),
        };
        Ok(Dump {
            kind,
            uid: uid.to_vec(),
            atqa,
            sak,
            blocks: dump.as_chunks::<16>().0.iter().map(|c| Some(*c)).collect(),
            pages: vec![],
            extra: vec![],
        })
    }

    /// The full dump bytes for writing back to a card. Fails if any block is
    /// unknown (`??`), since those cannot be written blind.
    pub fn classic_dump(&self) -> Result<Vec<u8>> {
        let mut out = Vec::with_capacity(self.blocks.len() * 16);
        for (i, b) in self.blocks.iter().enumerate() {
            match b {
                Some(d) => out.extend_from_slice(d),
                None => {
                    return Err(bad(tr!(
                        "Blok {i} is onbekend en kan niet worden geschreven",
                        "Block {i} is unknown and cannot be written"
                    )));
                }
            }
        }
        Ok(out)
    }

    /// Build an NTAG file that holds one NDEF message, ready for the Flipper to
    /// write to an NTAG or compatible card. The smallest NTAG that fits is used.
    pub fn from_ndef(message: &[u8]) -> Result<Dump> {
        let tlv = ndef::to_tlv(message);
        let n = NTAGS.iter().find(|n| 4 + tlv.len().div_ceil(4) + 5 <= n.pages).ok_or_else(|| {
            bad(l("De NFC-inhoud is te groot voor een NTAG", "The NFC content is too big for an NTAG"))
        })?;
        let mut pages = vec![[0u8; 4]; n.pages];
        // Pages 0-2: a plausible UID with its check bytes; the Flipper replaces
        // this with the target card's own UID when it writes.
        let uid = crate::Card::random_uid();
        let u: Vec<u8> = uid.iter().cycle().take(7).copied().collect();
        pages[0] = [u[0], u[1], u[2], 0x88 ^ u[0] ^ u[1] ^ u[2]];
        pages[1] = [u[3], u[4], u[5], u[6]];
        pages[2][0] = u[3] ^ u[4] ^ u[5] ^ u[6];
        pages[2][1] = 0x48; // internal byte as NTAG ships
        pages[3] = [0xE1, 0x10, n.cc_size, 0x00]; // capability container
        for (i, chunk) in tlv.chunks(4).enumerate() {
            pages[4 + i][..chunk.len()].copy_from_slice(chunk);
        }
        let extra = vec![
            ("Device type".into(), n.name.into()),
            ("Signature".into(), sp(&[0u8; 32])),
            ("Mifare version".into(), sp(&n.version)),
            ("Counter 0".into(), "0".into()),
            ("Tearing 0".into(), "00".into()),
            ("Counter 1".into(), "0".into()),
            ("Tearing 1".into(), "00".into()),
            ("Counter 2".into(), "0".into()),
            ("Tearing 2".into(), "00".into()),
            ("Pages total".into(), n.pages.to_string()),
        ];
        Ok(Dump { kind: CardType::Ultralight, uid: u, atqa: [0x44, 0x00], sak: 0x00, blocks: vec![], pages, extra })
    }

    /// The NDEF message on the card, if any. NTAG / Ultralight only.
    pub fn ndef(&self) -> Option<Vec<u8>> {
        if self.kind != CardType::Ultralight || self.pages.len() < 5 {
            return None;
        }
        let mut mem = vec![];
        for p in &self.pages[4..] {
            mem.extend_from_slice(p);
        }
        ndef::from_tlv(&mem)
    }

    fn extra(&self, key: &str) -> Option<&str> {
        self.extra.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    /// The `.nfc` file text.
    pub fn to_text(&self) -> String {
        let mut s = String::from("Filetype: Flipper NFC device\n");
        if let Some(name) = classic_type(self.kind) {
            s.push_str("Version: 4\n");
            s.push_str(DEVICE_COMMENT);
            s.push_str("Device type: Mifare Classic\n");
            s.push_str("# UID is common for all formats\n");
            s.push_str(&format!("UID: {}\n", sp(&self.uid)));
            s.push_str("# ISO14443-3A specific data\n");
            s.push_str(&format!("ATQA: {}\n", sp(&self.atqa)));
            s.push_str(&format!("SAK: {}\n", sp(&[self.sak])));
            s.push_str("# Mifare Classic specific data\n");
            s.push_str(&format!("Mifare Classic type: {name}\n"));
            s.push_str("Data format version: 2\n");
            s.push_str("# Mifare Classic blocks, '??' means unknown data\n");
            for (i, b) in self.blocks.iter().enumerate() {
                let row = b.map_or_else(|| "?? ".repeat(16).trim_end().to_string(), |d| sp(&d));
                s.push_str(&format!("Block {i}: {row}\n"));
            }
        } else {
            // NTAG / Ultralight, Version 2 form.
            s.push_str("Version: 2\n");
            let name = self.extra("Device type").unwrap_or("NTAG216");
            s.push_str(&format!("Device type: {name}\n"));
            s.push_str(&format!("UID: {}\n", sp(&self.uid)));
            s.push_str(&format!("ATQA: {}\n", sp(&self.atqa)));
            s.push_str(&format!("SAK: {}\n", sp(&[self.sak])));
            for key in ["Signature", "Mifare version"] {
                if let Some(v) = self.extra(key) {
                    s.push_str(&format!("{key}: {v}\n"));
                }
            }
            for i in 0..3 {
                s.push_str(&format!("Counter {i}: {}\n", self.extra(&format!("Counter {i}")).unwrap_or("0")));
                s.push_str(&format!("Tearing {i}: {}\n", self.extra(&format!("Tearing {i}")).unwrap_or("00")));
            }
            s.push_str(&format!(
                "Pages total: {}\n",
                self.extra("Pages total").unwrap_or(&self.pages.len().to_string())
            ));
            for (i, p) in self.pages.iter().enumerate() {
                s.push_str(&format!("Page {i}: {}\n", sp(p)));
            }
        }
        s
    }

    /// Readable summary, like [`crate::chip::describe`] but from a file.
    pub fn describe(&self) -> String {
        let mut out = tr!("Type: {}\n", "Type: {}\n", self.kind.label());
        out.push_str(&tr!("Serienummer (UID): {}\n", "Serial number (UID): {}\n", sp(&self.uid)));
        match self.ndef() {
            Some(m) => out.push_str(&tr!("NFC-inhoud: {}\n", "NFC content: {}\n", ndef::describe(&m))),
            None if self.kind == CardType::Ultralight => out.push_str(l("NFC-inhoud: geen\n", "NFC content: none\n")),
            None => {}
        }
        if classic_type(self.kind).is_some() {
            let unknown = self.blocks.iter().filter(|b| b.is_none()).count();
            out.push_str(&tr!(
                "{} blokken, waarvan {unknown} onbekend\n",
                "{} blocks, {unknown} of them unknown\n",
                self.blocks.len()
            ));
            for s in 0..self.kind.sectors() {
                for b in 0..sector_blocks(s) {
                    let abs = (first_block(s) + b) as usize;
                    if let Some(Some(d)) = self.blocks.get(abs) {
                        let text: String =
                            d.iter().map(|c| if (32..127).contains(c) { *c as char } else { '.' }).collect();
                        let label = if b == 0 { format!("Sector {s:2}") } else { " ".repeat(9) };
                        out.push_str(&format!("{label}  {abs:3}  {}  {text}\n", sp(d)));
                    }
                }
            }
        } else {
            out.push_str(&tr!("{} pagina's\n", "{} pages\n", self.pages.len()));
        }
        out
    }
}

fn classic_name_check(n: &str) -> Result<()> {
    match n {
        "Mini" | "1K" | "4K" => Ok(()),
        other => Err(bad(tr!("Onbekend MIFARE Classic-type: {other}", "Unknown MIFARE Classic type: {other}"))),
    }
}

const DEVICE_COMMENT: &str = "# Device type can be ISO14443-3A, ISO14443-3B, ISO14443-4A, ISO14443-4B, ISO15693-3, FeliCa, NTAG/Ultralight, Mifare Classic, Mifare Plus, Mifare DESFire, SLIX, ST25TB, NTAG4xx, Type 4 Tag, EMV, Texkom\n";

#[cfg(test)]
mod tests {
    use super::*;

    const CLASSIC: &str = "Filetype: Flipper NFC device\nVersion: 4\n# Device type can be a lot\nDevice type: Mifare Classic\nUID: 14 02 40 1C\nATQA: 00 04\nSAK: 08\nMifare Classic type: 1K\nData format version: 2\nBlock 0: 14 02 40 1C 4A 88 04 00 C8 05 00 20 00 00 00 20\nBlock 3: A0 A1 A2 A3 A4 A5 78 77 88 C1 ?? ?? ?? ?? ?? ??\n";

    #[test]
    fn parse_classic() {
        let d = Dump::parse(CLASSIC).unwrap();
        assert_eq!(d.kind, CardType::Classic1K);
        assert_eq!(d.uid, [0x14, 0x02, 0x40, 0x1C]);
        assert_eq!(d.sak, 0x08);
        assert_eq!(d.blocks[0].unwrap()[0], 0x14);
        assert_eq!(d.blocks[3], None); // held a '??'
    }

    #[test]
    fn classic_dump_round_trip() {
        let uid = [0xDE, 0xAD, 0xBE, 0xEF];
        let bytes: Vec<u8> = (0..classic_blocks(CardType::Classic1K) * 16).map(|i| i as u8).collect();
        let d = Dump::from_classic(CardType::Classic1K, &uid, &bytes).unwrap();
        let text = d.to_text();
        assert!(text.contains("Mifare Classic type: 1K"));
        let back = Dump::parse(&text).unwrap();
        assert_eq!(back.classic_dump().unwrap(), bytes);
        assert_eq!(back.uid, uid);
    }

    #[test]
    fn unknown_block_cannot_be_written() {
        assert!(Dump::parse(CLASSIC).unwrap().classic_dump().is_err());
    }

    #[test]
    fn ndef_round_trip_through_ntag() {
        let msg = ndef::uri("https://pas.example/10023");
        let d = Dump::from_ndef(&msg).unwrap();
        assert_eq!(d.kind, CardType::Ultralight);
        assert_eq!(d.pages[3], [0xE1, 0x10, 0x12, 0x00]); // fits in an NTAG213
        let text = d.to_text();
        assert!(text.contains("Device type: NTAG213"));
        let back = Dump::parse(&text).unwrap();
        assert_eq!(back.ndef().as_deref(), Some(msg.as_slice()));
        assert_eq!(ndef::describe(&back.ndef().unwrap()), "https://pas.example/10023");
    }

    #[test]
    fn big_ndef_picks_a_bigger_ntag() {
        let d = Dump::from_ndef(&ndef::text(&"x".repeat(300))).unwrap();
        assert_eq!(d.extra("Device type"), Some("NTAG215"));
        assert_eq!(d.pages[3][2], 0x3E);
    }

    #[test]
    fn rejects_other_files() {
        assert!(Dump::parse("hello world").is_err());
    }
}
