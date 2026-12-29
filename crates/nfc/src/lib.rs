//! Contactless cards through any PC/SC reader.
//!
//! * MIFARE Classic / Mini / Plus SL1: raw blocks, sector keys, NDEF
//! * MIFARE Ultralight and NTAG21x: NDEF
//! * ISO 14443-4 cards with an NDEF application (DESFire, NTAG 424): NDEF

use oxidentity_lang::{l, tr};
pub mod flipper;
pub mod ndef;
pub mod reader;
pub mod sim;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("{what}: {0}", what = l("Kaartlezer", "Card reader"))]
    Reader(String),
    #[error("{}", l("Geen kaart op de lezer", "No card on the reader"))]
    NoCard,
    #[error("{what} {0}", what = l("De sleutel past niet op sector", "The key does not fit sector"))]
    Auth(u8),
    #[error("{what} (code {0:04X})", what = l("De kaart weigerde de opdracht", "The card refused the command"))]
    Status(u16),
    #[error("{0}")]
    Msg(String),
}
pub type Result<T, E = Error> = std::result::Result<T, E>;

fn msg<T>(s: impl Into<String>) -> Result<T> {
    Err(Error::Msg(s.into()))
}

pub trait Transport {
    fn transmit(&mut self, apdu: &[u8]) -> Result<Vec<u8>>;
    fn atr(&self) -> Vec<u8>;
    /// Wake the card again; a failed MIFARE login puts it to sleep.
    fn reset(&mut self) -> Result<()>;
}

pub type Key = [u8; 6];
/// Sector number and its blocks, or `None` when no key fits.
pub type Sector = (u8, Option<Vec<[u8; 16]>>);
pub const DEFAULT_KEY: Key = [0xFF; 6];
pub const MAD_KEY: Key = [0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5];
pub const NDEF_KEY: Key = [0xD3, 0xF7, 0xD3, 0xF7, 0xD3, 0xF7];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyType {
    A,
    B,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CardType {
    ClassicMini,
    Classic1K,
    Classic4K,
    /// MIFARE Ultralight and NTAG21x answer identically here.
    Ultralight,
    /// Smart card with its own file system, such as DESFire.
    Iso14443_4,
    #[default]
    Unknown,
}

impl CardType {
    pub fn from_atr(atr: &[u8]) -> CardType {
        // PC/SC part 3: storage cards carry the RID A0 00 00 03 06, a standard
        // byte and a two-byte card name.
        const RID: [u8; 5] = [0xA0, 0x00, 0x00, 0x03, 0x06];
        if let Some(i) = atr.windows(5).position(|w| w == RID) {
            return match atr.get(i + 6..i + 8) {
                Some([0x00, 0x01]) => CardType::Classic1K,
                Some([0x00, 0x02]) => CardType::Classic4K,
                Some([0x00, 0x03]) | Some([0x00, 0x3A]) => CardType::Ultralight,
                Some([0x00, 0x26]) => CardType::ClassicMini,
                _ => CardType::Unknown,
            };
        }
        if atr.starts_with(&[0x3B]) && atr.len() >= 4 { CardType::Iso14443_4 } else { CardType::Unknown }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::ClassicMini => "MIFARE Mini",
            Self::Classic1K => "MIFARE Classic 1K",
            Self::Classic4K => "MIFARE Classic 4K",
            Self::Ultralight => "MIFARE Ultralight / NTAG",
            Self::Iso14443_4 => l("ISO 14443-4 (bijv. DESFire)", "ISO 14443-4 (e.g. DESFire)"),
            Self::Unknown => l("Onbekende kaart", "Unknown card"),
        }
    }
    pub fn sectors(self) -> u8 {
        match self {
            Self::ClassicMini => 5,
            Self::Classic1K => 16,
            Self::Classic4K => 40,
            _ => 0,
        }
    }
}

pub fn sector_blocks(sector: u8) -> u8 {
    if sector < 32 { 4 } else { 16 }
}
pub fn first_block(sector: u8) -> u8 {
    if sector < 32 { sector * 4 } else { 128 + (sector - 32) * 16 }
}

/// Access rules for a sector whose keys are replaced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// As delivered: key A does everything, key B is only readable data.
    Open,
    /// Key A and B read, only key B writes and changes keys.
    WriteWithB,
}

impl Access {
    fn bytes(self) -> [u8; 4] {
        match self {
            Access::Open => [0xFF, 0x07, 0x80, 0x69],
            Access::WriteWithB => [0x08, 0x77, 0x8F, 0x69],
        }
    }
}

/// What to put in the data blocks when a card is reset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// Leave the data as it is.
    Keep,
    /// All zeros: a blank card.
    Zero,
    /// Fresh random bytes, so nothing of the old content shows through.
    Random,
}

/// What `restore` managed to do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Restored {
    /// Sectors given the default key again.
    pub reset: Vec<u8>,
    /// Sectors where no known key fits, or the keys cannot be changed.
    pub locked: Vec<u8>,
}

/// Keys that turn up again and again on MIFARE Classic cards: the factory
/// default, the NFC and directory keys, and well-known transport keys that
/// have been published for years. A used card very often still carries one of
/// these. All are public knowledge; none of this breaks the Crypto1 cipher.
pub const WELL_KNOWN: &[Key] = &[
    [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF],
    [0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5],
    [0xD3, 0xF7, 0xD3, 0xF7, 0xD3, 0xF7],
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
    [0xA0, 0xB0, 0xC0, 0xD0, 0xE0, 0xF0],
    [0xA1, 0xB1, 0xC1, 0xD1, 0xE1, 0xF1],
    [0xB0, 0xB1, 0xB2, 0xB3, 0xB4, 0xB5],
    [0x4D, 0x3A, 0x99, 0xC3, 0x51, 0xDD],
    [0x1A, 0x98, 0x2C, 0x7E, 0x45, 0x9A],
    [0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF],
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x01],
    [0x71, 0x4C, 0x5C, 0x88, 0x6E, 0x97],
    [0x58, 0x7E, 0xE5, 0xF9, 0x35, 0x0F],
    [0xA0, 0x47, 0x8C, 0xC3, 0x90, 0x91],
    [0x53, 0x3C, 0xB6, 0xC7, 0x23, 0xF6],
    [0x8F, 0xD0, 0xA4, 0xF2, 0x56, 0xE9],
    [0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC],
    [0x11, 0x22, 0x33, 0x44, 0x55, 0x66],
    [0x66, 0x55, 0x44, 0x33, 0x22, 0x11],
    [0x12, 0x34, 0x56, 0x78, 0x90, 0x12],
    [0x00, 0x11, 0x22, 0x33, 0x44, 0x55],
    [0xAB, 0xCD, 0xEF, 0x12, 0x34, 0x56],
    [0x44, 0x44, 0x44, 0x44, 0x44, 0x44],
    [0x6C, 0x78, 0x90, 0x6C, 0x78, 0x90],
];

/// A sector and the keys that were found to work on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cracked {
    pub sector: u8,
    pub a: Option<Key>,
    pub b: Option<Key>,
}

impl Cracked {
    pub fn any(&self) -> Option<(KeyType, Key)> {
        self.a.map(|k| (KeyType::A, k)).or(self.b.map(|k| (KeyType::B, k)))
    }
}

/// Four-byte passwords that NTAG21x / Ultralight-C cards are often left on:
/// the factory value and a handful of lazy defaults. Public knowledge.
pub const NTAG_PWDS: &[[u8; 4]] = &[
    [0xFF, 0xFF, 0xFF, 0xFF],
    [0x00, 0x00, 0x00, 0x00],
    [0x11, 0x11, 0x11, 0x11],
    [0x12, 0x34, 0x56, 0x78],
    [0x12, 0x34, 0xAB, 0xCD],
    [0xAA, 0xAA, 0xAA, 0xAA],
    [0x01, 0x23, 0x45, 0x67],
    [0x11, 0x22, 0x33, 0x44],
];

/// What a quick look at a card turns up, to decide whether it can be encoded or
/// handled in the lab.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inspect {
    pub kind: CardType,
    /// We hold a key (or need none), so the card can be written.
    pub writable: bool,
    /// The lab could get in: known MIFARE keys, or a known NTAG password.
    pub crackable: bool,
    /// Some sectors (or the card) use a key we do not have.
    pub protected: bool,
    pub note: String,
}

/// Every access bit is stored twice, once inverted. A mismatch locks the
/// sector forever, so this is checked before each trailer write.
pub fn access_bits_valid(b: &[u8]) -> bool {
    let (c1, c2, c3) = (b[1] >> 4, b[2] & 15, b[2] >> 4);
    b[0] & 15 == !c1 & 15 && b[0] >> 4 == !c2 & 15 && b[1] & 15 == !c3 & 15
}

pub struct Card<'a> {
    t: &'a mut dyn Transport,
    pub kind: CardType,
}

impl<'a> Card<'a> {
    pub fn new(t: &'a mut dyn Transport) -> Self {
        let kind = CardType::from_atr(&t.atr());
        Card { t, kind }
    }

    fn cmd(&mut self, apdu: &[u8]) -> Result<Vec<u8>> {
        let mut r = self.t.transmit(apdu)?;
        if r.len() < 2 {
            return Err(Error::Reader(l("onvolledig antwoord", "incomplete reply").into()));
        }
        let sw2 = r.pop().unwrap();
        let sw1 = r.pop().unwrap();
        if (sw1, sw2) == (0x90, 0x00) { Ok(r) } else { Err(Error::Status(u16::from_be_bytes([sw1, sw2]))) }
    }

    /// A random 4-byte serial number for a magic card.
    pub fn random_uid() -> Vec<u8> {
        random_block(&[], 0)[..4].to_vec()
    }

    pub fn uid(&mut self) -> Result<Vec<u8>> {
        self.cmd(&[0xFF, 0xCA, 0x00, 0x00, 0x00])
    }

    // ------------------------------------------------------------ Classic

    pub fn login(&mut self, sector: u8, kt: KeyType, key: &Key) -> Result<()> {
        if sector >= self.kind.sectors() {
            return msg(tr!("Deze kaart heeft geen sector {sector}", "This card has no sector {sector}"));
        }
        let mut load = vec![0xFF, 0x82, 0x00, 0x00, 0x06];
        load.extend(key);
        if self.cmd(&load).is_err() {
            // Some readers only accept keys in their non-volatile slot.
            load[2] = 0x20;
            self.cmd(&load)?;
        }
        let k = if kt == KeyType::A { 0x60 } else { 0x61 };
        let r = self.cmd(&[0xFF, 0x86, 0x00, 0x00, 0x05, 0x01, 0x00, first_block(sector), k, 0x00]);
        if let Err(Error::Status(_)) = r {
            self.t.reset()?;
            return Err(Error::Auth(sector));
        }
        r.map(|_| ())
    }

    fn login_any(&mut self, sector: u8, keys: &[(KeyType, Key)]) -> Result<usize> {
        for (i, (t, k)) in keys.iter().enumerate() {
            match self.login(sector, *t, k) {
                Err(Error::Auth(_)) => continue,
                r => return r.map(|_| i),
            }
        }
        Err(Error::Auth(sector))
    }

    /// Requires a login on the sector.
    pub fn read_block(&mut self, block: u8) -> Result<[u8; 16]> {
        let r = self.cmd(&[0xFF, 0xB0, 0x00, block, 0x10])?;
        r.get(..16)
            .and_then(|b| b.try_into().ok())
            .ok_or(Error::Reader(l("onvolledig blok", "incomplete block").into()))
    }

    fn write_raw(&mut self, block: u8, data: &[u8; 16]) -> Result<()> {
        let mut a = vec![0xFF, 0xD6, 0x00, block, 0x10];
        a.extend(data);
        self.cmd(&a).map(|_| ())
    }

    /// Write and read back one data block. Refuses the manufacturer block and
    /// sector trailers.
    pub fn write_block(&mut self, sector: u8, block: u8, kt: KeyType, key: &Key, data: &[u8; 16]) -> Result<()> {
        if sector == 0 && block == 0 {
            return msg(l(
                "Blok 0 van sector 0 bevat het serienummer en kan niet worden beschreven",
                "Block 0 of sector 0 holds the serial number and cannot be written",
            ));
        }
        if block + 1 >= sector_blocks(sector) {
            return msg(l(
                "Het laatste blok van een sector bevat de sleutels. Gebruik \"Sleutels wijzigen\"",
                "The last block of a sector holds the keys. Use \"Change keys\"",
            ));
        }
        self.login(sector, kt, key)?;
        let abs = first_block(sector) + block;
        self.write_raw(abs, data)?;
        match self.read_block(abs) {
            Ok(b) if b != *data => msg(tr!(
                "Controle mislukt: sector {sector} blok {block} bevat iets anders",
                "Check failed: sector {sector} block {block} holds something else"
            )),
            _ => Ok(()),
        }
    }

    pub fn change_keys(&mut self, sector: u8, kt: KeyType, key: &Key, a: &Key, b: &Key, access: Access) -> Result<()> {
        self.login(sector, kt, key)?;
        self.write_trailer(sector, a, access.bytes(), b)?;
        // Prove the new key works while the card is still here.
        let (t, k) = if access == Access::Open { (KeyType::A, a) } else { (KeyType::B, b) };
        self.login(sector, t, k)
    }

    /// Give a used or cracked MIFARE Classic card the factory key
    /// `FFFFFFFFFFFF` again, so it can be written freely, and optionally wipe
    /// the data. `extra` are keys to try besides the well-known ones. Sectors
    /// whose keys cannot be recovered or changed are left untouched and listed.
    pub fn restore(&mut self, extra: &[Key], fill: Fill) -> Result<Restored> {
        if self.kind.sectors() == 0 {
            return msg(tr!(
                "Herstellen kan alleen bij MIFARE Classic, niet bij {}",
                "Restoring only works on MIFARE Classic, not on {}",
                self.kind.label()
            ));
        }
        let keys: Vec<(KeyType, Key)> = extra
            .iter()
            .chain(&[DEFAULT_KEY, NDEF_KEY, MAD_KEY])
            .flat_map(|k| [(KeyType::B, *k), (KeyType::A, *k)])
            .collect();
        let uid = self.uid().unwrap_or_default();
        let mut out = Restored::default();
        for s in 0..self.kind.sectors() {
            if self.login_any(s, &keys).is_err() {
                out.locked.push(s);
                continue;
            }
            // The keys are hidden on read, so set them without looking first.
            if self.write_trailer(s, &DEFAULT_KEY, Access::Open.bytes(), &DEFAULT_KEY).is_err() {
                out.locked.push(s);
                self.t.reset()?;
                continue;
            }
            out.reset.push(s);
            if fill != Fill::Keep {
                // Open access lets key A write every data block.
                self.login(s, KeyType::A, &DEFAULT_KEY)?;
                for b in 0..sector_blocks(s) - 1 {
                    if s == 0 && b == 0 {
                        continue; // The manufacturer block holds the serial number.
                    }
                    let data = match fill {
                        Fill::Random => random_block(&uid, first_block(s) + b),
                        _ => [0; 16],
                    };
                    self.write_raw(first_block(s) + b, &data)?;
                }
            }
        }
        Ok(out)
    }

    /// Write a new serial number to block 0. Works only on "magic" cards that
    /// allow it: a gen2 card takes a plain write, a gen1a card needs its
    /// backdoor first. An ordinary card refuses, which is not an error in it.
    pub fn write_uid(&mut self, uid: &[u8]) -> Result<()> {
        if !matches!(self.kind, CardType::Classic1K | CardType::Classic4K | CardType::ClassicMini) {
            return msg(tr!(
                "Een serienummer schrijven kan niet op {}",
                "A serial number cannot be written to {}",
                self.kind.label()
            ));
        }
        if !matches!(uid.len(), 4 | 7) {
            return msg(l("Een serienummer is 4 of 7 bytes", "A serial number is 4 or 7 bytes"));
        }
        let mut block = [0u8; 16];
        block[..uid.len()].copy_from_slice(uid);
        if uid.len() == 4 {
            // Byte 4 is the check byte: the other three XOR-ed with the first.
            block[4] = uid.iter().fold(0, |a, b| a ^ b);
            block[5] = 0x08; // A common SAK/ATQA tail for 1K.
            block[6] = 0x04;
        }
        // Gen1a: open the backdoor, then write block 0 unauthenticated.
        if self.gen1a_backdoor().is_ok() {
            self.write_raw(0, &block)?;
            self.t.reset()?;
        } else {
            // Gen2: block 0 is writable after a normal login.
            self.login(0, KeyType::B, &DEFAULT_KEY).or_else(|_| self.login(0, KeyType::A, &DEFAULT_KEY))?;
            self.write_raw(0, &block).map_err(|_| {
                Error::Msg(
                    l(
                        "Deze kaart liet het serienummer niet schrijven. Dat lukt alleen met een magic card.",
                        "This card did not allow its serial number to be written. That only works on a magic card.",
                    )
                    .into(),
                )
            })?;
        }
        match self.uid() {
            Ok(u) if u == uid => Ok(()),
            _ => msg(l(
                "Controle mislukt: het serienummer is niet veranderd",
                "Check failed: the serial number did not change",
            )),
        }
    }

    /// The gen1a backdoor: a 7-bit `0x40` then `0x43`, sent raw through the
    /// reader. Succeeds only on a gen1a magic card.
    fn gen1a_backdoor(&mut self) -> Result<()> {
        // ACR122U: InCommunicateThru, with the 7-bit wake-up as its own frame.
        self.t.reset()?;
        self.cmd(&[0xFF, 0x00, 0x00, 0x00, 0x04, 0xD4, 0x42, 0x40, 0x07])?;
        self.cmd(&[0xFF, 0x00, 0x00, 0x00, 0x03, 0xD4, 0x42, 0x43])?;
        Ok(())
    }

    /// Make an ACR122U-style reader beep `times` times. Readers that do not
    /// understand the command are left alone.
    pub fn beep(&mut self, times: u8) -> Result<()> {
        // FF 00 40 <LED> 04 <T1> <T2> <reps> <buzzer>: blink the red LED and
        // sound the buzzer during both phases.
        let apdu = [0xFF, 0x00, 0x40, 0x50, 0x04, 0x02, 0x02, times.max(1), 0x03];
        let _ = self.t.transmit(&apdu);
        Ok(())
    }

    /// Try every key in `dict` on every sector, with key A and key B, and report
    /// what fits. This is a dictionary attack: it only finds keys that are in
    /// the list, it does not break the cipher. `progress(done, total)` may stop
    /// it by returning false.
    pub fn crack(&mut self, dict: &[Key], progress: &mut dyn FnMut(u8, u8, &Cracked) -> bool) -> Result<Vec<Cracked>> {
        let sectors = self.kind.sectors();
        if sectors == 0 {
            return msg(tr!(
                "Kraken kan alleen bij MIFARE Classic, niet bij {}",
                "Cracking only works on MIFARE Classic, not on {}",
                self.kind.label()
            ));
        }
        let mut out = vec![];
        for s in 0..sectors {
            let mut found = Cracked { sector: s, a: None, b: None };
            for key in dict {
                if found.a.is_none() && self.login(s, KeyType::A, key).is_ok() {
                    found.a = Some(*key);
                }
                if found.b.is_none() && self.login(s, KeyType::B, key).is_ok() {
                    found.b = Some(*key);
                }
                if found.a.is_some() && found.b.is_some() {
                    break;
                }
            }
            out.push(found);
            if !progress(s + 1, sectors, &found) {
                break;
            }
        }
        Ok(out)
    }

    /// With the keys from `crack`, write the data (optionally) and then lock the
    /// card with `new_key`: key A and B become `new_key` and only key B may
    /// write. Sectors with no known key are left alone and listed.
    pub fn relock(&mut self, found: &[Cracked], fill: Fill, new_key: &Key) -> Result<Restored> {
        let uid = self.uid().unwrap_or_default();
        let mut out = Restored::default();
        for c in found {
            let s = c.sector;
            let Some((kt, key)) = c.any() else {
                out.locked.push(s);
                continue;
            };
            // Open the sector with the new key first, so the data blocks can be
            // written whatever the old access bits were.
            if self.login(s, kt, &key).is_err()
                || self.write_trailer(s, new_key, Access::Open.bytes(), new_key).is_err()
            {
                out.locked.push(s);
                self.t.reset()?;
                continue;
            }
            if fill != Fill::Keep {
                self.login(s, KeyType::A, new_key)?;
                for b in 0..sector_blocks(s) - 1 {
                    if s == 0 && b == 0 {
                        continue;
                    }
                    let data = if fill == Fill::Random { random_block(&uid, first_block(s) + b) } else { [0; 16] };
                    self.write_raw(first_block(s) + b, &data)?;
                }
            }
            // Now lock it: only key B (also new_key) may write.
            self.login(s, KeyType::A, new_key)?;
            self.write_trailer(s, new_key, Access::WriteWithB.bytes(), new_key)?;
            self.login(s, KeyType::B, new_key)?;
            out.reset.push(s);
        }
        Ok(out)
    }

    /// Take a quick look at the card: its type, whether it can be written, and
    /// whether the lab could open it. Non-destructive.
    pub fn inspect(&mut self, dict: &[Key]) -> Result<Inspect> {
        let kind = self.kind;
        let mut r = Inspect { kind, ..Default::default() };
        match kind {
            CardType::Classic1K | CardType::Classic4K | CardType::ClassicMini => {
                let sectors = kind.sectors();
                let mut open = 0u8;
                for s in 0..sectors {
                    let got = dict.iter().any(|k| self.login(s, KeyType::A, k).is_ok())
                        || dict.iter().any(|k| self.login(s, KeyType::B, k).is_ok());
                    if got {
                        open += 1;
                    }
                }
                self.t.reset()?;
                r.writable = open > 0;
                r.crackable = open > 0;
                r.protected = open < sectors;
                r.note =
                    tr!("{open}/{sectors} sectoren met bekende sleutel", "{open}/{sectors} sectors on a known key");
            }
            CardType::Ultralight => {
                let formatted = self.read_block(3).map(|cc| cc[0] == 0xE1).unwrap_or(false);
                r.writable = formatted;
                r.note = if formatted {
                    l("NTAG/Ultralight: geen sleutel nodig", "NTAG/Ultralight: no key needed").into()
                } else {
                    l("Ultralight: nog niet als NFC-tag geformatteerd", "Ultralight: not formatted as an NFC tag yet")
                        .into()
                };
            }
            CardType::Iso14443_4 => {
                r.note = l("Smartcard (DESFire e.d.): niet te coderen", "Smart card (DESFire etc.): cannot be encoded")
                    .into();
            }
            CardType::Unknown => {
                r.note = l("Onbekende kaart", "Unknown card").into();
            }
        }
        Ok(r)
    }

    /// Authenticate an NTAG21x / Ultralight-C card with a 4-byte password
    /// (PWD_AUTH, 0x1B), sent through the reader's transparent channel. Returns
    /// the card's PACK on success.
    pub fn pwd_auth(&mut self, pwd: [u8; 4]) -> Result<[u8; 2]> {
        let mut a = vec![0xFF, 0x00, 0x00, 0x00, 0x07, 0xD4, 0x42, 0x1B];
        a.extend(pwd);
        let r = self.cmd(&a)?;
        if r.len() >= 5 && r[..3] == [0xD5, 0x43, 0x00] {
            Ok([r[3], r[4]])
        } else {
            msg(l("wachtwoord geweigerd", "password refused"))
        }
    }

    /// Try each password on an NTAG / Ultralight card and return the first that
    /// works. A dictionary attack, not a brute force. `progress` may stop it.
    pub fn ntag_crack(
        &mut self,
        pwds: &[[u8; 4]],
        progress: &mut dyn FnMut(usize, usize) -> bool,
    ) -> Result<Option<[u8; 4]>> {
        if self.kind != CardType::Ultralight {
            return msg(tr!(
                "Wachtwoord kraken kan alleen bij NTAG/Ultralight, niet bij {}",
                "Password cracking only works on NTAG/Ultralight, not on {}",
                self.kind.label()
            ));
        }
        for (i, p) in pwds.iter().enumerate() {
            if self.pwd_auth(*p).is_ok() {
                return Ok(Some(*p));
            }
            let _ = self.t.reset();
            if !progress(i + 1, pwds.len()) {
                break;
            }
        }
        Ok(None)
    }

    /// Read a whole MIFARE Classic card into a dump, using the keys from
    /// [`crack`](Self::crack). Trailers are rebuilt with the found keys and the
    /// card's own access bits, so the copy stays usable. Like a Proxmark dump.
    pub fn read_all(&mut self, found: &[Cracked]) -> Result<Vec<u8>> {
        let sectors = self.kind.sectors();
        if sectors == 0 {
            return msg(tr!(
                "Klonen kan alleen bij MIFARE Classic, niet bij {}",
                "Cloning only works on MIFARE Classic, not on {}",
                self.kind.label()
            ));
        }
        if found.len() != sectors as usize {
            return msg(l("De sleutels horen niet bij deze kaart", "The keys do not match this card"));
        }
        let mut out = vec![];
        for c in found {
            let s = c.sector;
            let (kt, key) = c.any().ok_or_else(|| {
                Error::Msg(tr!(
                    "Sector {s} heeft nog geen sleutel — kraak die eerst",
                    "Sector {s} has no key yet — crack it first"
                ))
            })?;
            self.login(s, kt, &key)?;
            let bl = sector_blocks(s);
            for b in 0..bl - 1 {
                out.extend(self.read_block(first_block(s) + b)?);
            }
            let tr = self.read_block(first_block(s) + bl - 1)?;
            let a = c.a.unwrap_or(key);
            let bk = c.b.unwrap_or(a);
            let mut t = [0u8; 16];
            t[..6].copy_from_slice(&a);
            t[6..10].copy_from_slice(&tr[6..10]);
            t[10..].copy_from_slice(&bk);
            out.extend(t);
        }
        Ok(out)
    }

    /// Write a dump from [`read_all`](Self::read_all) onto the card now on the
    /// reader, authenticating it with `dict` (a blank card is on default keys).
    /// Block 0 (the serial number) is only written on a magic card. Sectors that
    /// cannot be opened or written are listed in `locked`.
    pub fn write_all(&mut self, dump: &[u8], dict: &[Key]) -> Result<Restored> {
        let sectors = self.kind.sectors();
        if sectors == 0 {
            return msg(tr!(
                "Klonen kan alleen bij MIFARE Classic, niet bij {}",
                "Cloning only works on MIFARE Classic, not on {}",
                self.kind.label()
            ));
        }
        let want: usize = (0..sectors).map(|s| sector_blocks(s) as usize).sum::<usize>() * 16;
        if dump.len() != want {
            return msg(l("De kopie past niet op deze kaart", "The copy does not fit this card"));
        }
        let keys: Vec<(KeyType, Key)> = dict.iter().flat_map(|k| [(KeyType::A, *k), (KeyType::B, *k)]).collect();
        let mut out = Restored::default();
        let at = |abs: u8| -> [u8; 16] { dump[abs as usize * 16..][..16].try_into().unwrap() };
        for s in 0..sectors {
            let bl = sector_blocks(s);
            let base = first_block(s);
            if self.login_any(s, &keys).is_err() {
                out.locked.push(s);
                let _ = self.t.reset();
                continue;
            }
            let mut fail = false;
            for b in 0..bl - 1 {
                let abs = base + b;
                let blk = at(abs);
                let r = if abs == 0 { self.write_block0(&blk) } else { self.write_raw(abs, &blk) };
                if r.is_err() {
                    fail = true;
                    break;
                }
            }
            // The trailer last: it changes the keys, so write it after the data.
            if !fail {
                let _ = self.login_any(s, &keys);
                fail = self.write_raw(base + bl - 1, &at(base + bl - 1)).is_err();
            }
            if fail {
                out.locked.push(s);
                let _ = self.t.reset();
            } else {
                out.reset.push(s);
            }
        }
        Ok(out)
    }

    /// Write the manufacturer block (block 0) in full: gen2 magic cards take it
    /// after a login, gen1a cards through the backdoor.
    fn write_block0(&mut self, data: &[u8; 16]) -> Result<()> {
        if self.login(0, KeyType::A, &DEFAULT_KEY).is_ok() && self.write_raw(0, data).is_ok() {
            return Ok(());
        }
        self.t.reset()?;
        self.gen1a_backdoor()?;
        let r = self.write_raw(0, data);
        let _ = self.t.reset();
        r
    }

    fn write_trailer(&mut self, sector: u8, a: &Key, access: [u8; 4], b: &Key) -> Result<()> {
        assert!(access_bits_valid(&access), "invalid access bits would lock the sector");
        let mut d = [0u8; 16];
        d[..6].copy_from_slice(a);
        d[6..10].copy_from_slice(&access);
        d[10..].copy_from_slice(b);
        self.write_raw(first_block(sector) + sector_blocks(sector) - 1, &d)
    }

    /// Read what the given keys (plus the well-known public ones) allow.
    pub fn dump(&mut self, extra: &[Key]) -> Result<Vec<Sector>> {
        let keys: Vec<(KeyType, Key)> = extra
            .iter()
            .chain(&[DEFAULT_KEY, NDEF_KEY, MAD_KEY])
            .flat_map(|k| [(KeyType::A, *k), (KeyType::B, *k)])
            .collect();
        let mut out = vec![];
        for s in 0..self.kind.sectors() {
            let data = match self.login_any(s, &keys) {
                Ok(_) => {
                    let mut v = vec![];
                    for b in 0..sector_blocks(s) {
                        v.push(self.read_block(first_block(s) + b).unwrap_or([0; 16]));
                    }
                    Some(v)
                }
                Err(Error::Auth(_)) => None,
                Err(e) => return Err(e),
            };
            out.push((s, data));
        }
        Ok(out)
    }

    // --------------------------------------------------------------- NDEF

    pub fn write_ndef(&mut self, message: &[u8]) -> Result<()> {
        match self.kind {
            CardType::Classic1K | CardType::Classic4K => self.classic_write_ndef(message),
            CardType::Ultralight => self.type2_write(message),
            CardType::Iso14443_4 => self.type4_write(message),
            k => msg(tr!("NFC-gegevens schrijven kan niet op: {}", "NFC data cannot be written to: {}", k.label())),
        }
    }

    pub fn read_ndef(&mut self) -> Result<Vec<u8>> {
        let tlv = match self.kind {
            CardType::Classic1K | CardType::Classic4K => {
                let mut v = vec![];
                for s in 1..16 {
                    if self.login(s, KeyType::A, &NDEF_KEY).is_err() {
                        break;
                    }
                    for b in 0..3 {
                        v.extend(self.read_block(first_block(s) + b)?);
                    }
                }
                v
            }
            CardType::Ultralight => {
                let size = self.type2_size()?;
                let mut v = vec![];
                while v.len() < size {
                    v.extend(self.read_block(4 + (v.len() / 4) as u8)?);
                }
                v.truncate(size);
                v
            }
            CardType::Iso14443_4 => {
                self.type4_select()?;
                let n = self.cmd(&[0x00, 0xB0, 0x00, 0x00, 0x02])?;
                let n = u16::from_be_bytes([n[0], *n.get(1).unwrap_or(&0)]) as usize;
                let mut v = vec![];
                while v.len() < n {
                    let [hi, lo] = ((v.len() + 2) as u16).to_be_bytes();
                    let r = self.cmd(&[0x00, 0xB0, hi, lo, (n - v.len()).min(0x3B) as u8])?;
                    if r.is_empty() {
                        return Err(Error::Reader(l("leeg antwoord", "empty reply").into()));
                    }
                    v.extend(r);
                }
                return Ok(v);
            }
            k => return msg(tr!("Niet ondersteund: {}", "Not supported: {}", k.label())),
        };
        ndef::from_tlv(&tlv).ok_or(Error::Msg(l("Geen NFC-gegevens op de kaart", "No NFC data on the card").into()))
    }

    /// Sectors an NDEF message of this size needs, starting at sector 1.
    pub fn ndef_sectors(message_len: usize) -> usize {
        ndef::tlv_len(message_len).div_ceil(48)
    }

    fn classic_write_ndef(&mut self, message: &[u8]) -> Result<()> {
        let mut data = ndef::to_tlv(message);
        let n = data.len().div_ceil(48);
        if n > 15 {
            return msg(l("De gegevens passen niet op deze kaart", "The data does not fit on this card"));
        }
        data.resize(n * 48, 0);

        // Check every sector before changing anything.
        let fresh = (KeyType::A, DEFAULT_KEY);
        let ndef_a = (KeyType::A, NDEF_KEY);
        for s in 1..=n as u8 {
            self.login_any(s, &[ndef_a, fresh])?;
        }
        let which = self.login_any(0, &[(KeyType::B, DEFAULT_KEY), fresh])?;
        let mut mad = [[0u8; 16]; 2];
        if self.login(0, KeyType::A, &MAD_KEY).is_ok() {
            mad = [self.read_block(1)?, self.read_block(2)?];
        }

        for s in 1..=n as u8 {
            let was_ndef = self.login_any(s, &[ndef_a, fresh])? == 0;
            for b in 0..3u8 {
                let at = (s as usize - 1) * 48 + b as usize * 16;
                self.write_raw(first_block(s) + b, data[at..at + 16].try_into().unwrap())?;
            }
            if !was_ndef {
                self.write_trailer(s, &NDEF_KEY, [0x7F, 0x07, 0x88, 0x40], &DEFAULT_KEY)?;
            }
        }

        mad[0][1] = 0x01;
        for s in 1..=n {
            let i = s * 2;
            mad[i / 16][i % 16] = 0x03;
            mad[i / 16][i % 16 + 1] = 0xE1;
        }
        mad[0][0] = mad_crc(&mad);
        let k = [(KeyType::B, DEFAULT_KEY), fresh][which];
        self.login(0, k.0, &k.1)?;
        self.write_raw(1, &mad[0])?;
        self.write_raw(2, &mad[1])?;
        self.write_trailer(0, &MAD_KEY, [0x78, 0x77, 0x88, 0xC1], &DEFAULT_KEY)?;
        self.verify(message)
    }

    fn verify(&mut self, message: &[u8]) -> Result<()> {
        if self.read_ndef()? == message {
            Ok(())
        } else {
            msg(l("Controle mislukt: de kaart bevat iets anders", "Check failed: the card holds something else"))
        }
    }

    fn type2_size(&mut self) -> Result<usize> {
        let cc = self.read_block(3)?;
        if cc[0] != 0xE1 {
            return msg(l(
                "Deze Ultralight-kaart is niet als NFC-tag geformatteerd",
                "This Ultralight card is not formatted as an NFC tag",
            ));
        }
        Ok(cc[2] as usize * 8)
    }

    fn type2_write(&mut self, message: &[u8]) -> Result<()> {
        let size = self.type2_size()?;
        let head = self.read_block(4)?;
        // Keep a leading lock-control TLV; it describes the chip.
        let mut data = if head[..2] == [0x01, 0x03] { head[..5].to_vec() } else { vec![] };
        data.extend(ndef::to_tlv(message));
        // The terminator is optional when the message ends exactly at the limit.
        if data.len() == size + 1 {
            data.pop();
        }
        if data.len() > size {
            return msg(tr!(
                "De gegevens zijn te groot voor deze kaart ({size} bytes beschikbaar)",
                "The data is too large for this card ({size} bytes available)"
            ));
        }
        while data.len() % 4 != 0 {
            data.push(0);
        }
        for (i, c) in data.chunks(4).enumerate() {
            let mut a = vec![0xFF, 0xD6, 0x00, 4 + i as u8, 0x04];
            a.extend(c);
            self.cmd(&a).map_err(|e| match e {
                Error::Status(_) => Error::Msg(
                    l("Schrijven mislukt; de kaart is mogelijk vergrendeld", "Writing failed; the card may be locked")
                        .into(),
                ),
                e => e,
            })?;
        }
        self.verify(message)
    }

    /// Select the NDEF file and return its size.
    fn type4_select(&mut self) -> Result<usize> {
        let none = |_| {
            Error::Msg(
                l("Deze chipkaart heeft geen NFC-gegevensgebied (NDEF)", "This smart card has no NFC data area (NDEF)")
                    .into(),
            )
        };
        self.cmd(&[0x00, 0xA4, 0x04, 0x00, 0x07, 0xD2, 0x76, 0x00, 0x00, 0x85, 0x01, 0x01, 0x00]).map_err(none)?;
        self.cmd(&[0x00, 0xA4, 0x00, 0x0C, 0x02, 0xE1, 0x03]).map_err(none)?;
        let cc = self.cmd(&[0x00, 0xB0, 0x00, 0x00, 0x0F])?;
        if cc.len() < 15 || cc[7] != 0x04 {
            return msg(l("Onbekende indeling van het NFC-gegevensgebied", "Unknown layout of the NFC data area"));
        }
        self.cmd(&[0x00, 0xA4, 0x00, 0x0C, 0x02, cc[9], cc[10]])?;
        Ok(u16::from_be_bytes([cc[11], cc[12]]) as usize)
    }

    fn type4_write(&mut self, message: &[u8]) -> Result<()> {
        let size = self.type4_select()?;
        if message.len() + 2 > size {
            return msg(tr!(
                "De gegevens zijn te groot voor deze kaart ({size} bytes beschikbaar)",
                "The data is too large for this card ({size} bytes available)"
            ));
        }
        // Length zero marks the file as empty until all data is in place.
        self.cmd(&[0x00, 0xD6, 0x00, 0x00, 0x02, 0x00, 0x00])?;
        for (i, c) in message.chunks(0x34).enumerate() {
            let [hi, lo] = ((i * 0x34 + 2) as u16).to_be_bytes();
            let mut a = vec![0x00, 0xD6, hi, lo, c.len() as u8];
            a.extend(c);
            self.cmd(&a)?;
        }
        let [hi, lo] = (message.len() as u16).to_be_bytes();
        self.cmd(&[0x00, 0xD6, 0x00, 0x00, 0x02, hi, lo])?;
        self.verify(message)
    }
}

/// CRC-8 of the MIFARE application directory (polynomial 0x1D, preset 0xC7).
fn mad_crc(m: &[[u8; 16]; 2]) -> u8 {
    m.concat()[1..].iter().fold(0xC7, |mut c, b| {
        c ^= b;
        for _ in 0..8 {
            c = if c & 0x80 != 0 { (c << 1) ^ 0x1D } else { c << 1 };
        }
        c
    })
}

/// Sixteen bytes that look random, from the card UID, the block number and the
/// clock. Not for anything that must be unguessable.
fn random_block(uid: &[u8], block: u8) -> [u8; 16] {
    let mut x = 0xcbf2_9ce4_8422_2325u64 ^ block as u64;
    for b in uid.iter().chain(
        &std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
            .to_le_bytes(),
    ) {
        x = (x ^ *b as u64).wrapping_mul(0x100_0000_01b3);
    }
    let mut out = [0u8; 16];
    for c in out.chunks_mut(8) {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        c.copy_from_slice(&x.to_le_bytes()[..c.len()]);
    }
    out
}

pub fn parse_hex(s: &str) -> Result<Vec<u8>> {
    let c: Vec<u8> = s.bytes().filter(|b| !b" :-".contains(b)).collect();
    if !c.len().is_multiple_of(2) || !c.iter().all(u8::is_ascii_hexdigit) {
        return msg(tr!("\"{s}\" is geen geldige hexadecimale waarde", "\"{s}\" is not a valid hexadecimal value"));
    }
    Ok(c.chunks(2).map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap()).collect())
}

pub fn parse_key(s: &str) -> Result<Key> {
    parse_hex(s)?.try_into().map_err(|_| {
        Error::Msg(
            l("Een sleutel bestaat uit 12 hexadecimale tekens", "A key consists of 12 hexadecimal digits").into(),
        )
    })
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

/// One block of data; text is padded with zero bytes.
pub fn block_data(s: &str, is_hex: bool) -> Result<[u8; 16]> {
    let mut v = if is_hex { parse_hex(s)? } else { s.as_bytes().to_vec() };
    if v.len() > 16 {
        return msg(tr!("\"{s}\" past niet in een blok van 16 bytes", "\"{s}\" does not fit in a block of 16 bytes"));
    }
    v.resize(16, 0);
    Ok(v.try_into().unwrap())
}

#[cfg(test)]
mod tests {
    use super::{sim::Sim, *};

    #[test]
    fn mad_crc_known_value() {
        // Directory of a fully NDEF-formatted 1K card.
        let mut m = [[0u8; 16]; 2];
        for i in 1..16 {
            m[i * 2 / 16][i * 2 % 16] = 0x03;
            m[i * 2 / 16][i * 2 % 16 + 1] = 0xE1;
        }
        m[0][1] = 1;
        assert_eq!(mad_crc(&m), 0x14);
    }

    #[test]
    fn access_bits() {
        for b in [Access::Open.bytes(), Access::WriteWithB.bytes(), [0x78, 0x77, 0x88, 0xC1], [0x7F, 0x07, 0x88, 0x40]]
        {
            assert!(access_bits_valid(&b));
        }
        assert!(!access_bits_valid(&[0, 0, 0, 0]));
        assert!(!access_bits_valid(&[0xFF, 0x07, 0x81, 0x69]));
    }

    #[test]
    fn ndef_on_all_types() {
        for mut s in [Sim::classic(), Sim::ntag213(), Sim::type4()] {
            let mut c = Card::new(&mut s);
            for url in ["https://www.example.org/p/1234567890123456789012345678901234567890", "https://a.nl/"] {
                let m = ndef::uri(url);
                c.write_ndef(&m).unwrap();
                assert_eq!(c.read_ndef().unwrap(), m, "{:?}", c.kind);
                assert_eq!(ndef::describe(&m), url);
            }
        }
        let mut s = Sim::ntag213();
        assert!(Card::new(&mut s).write_ndef(&[0; 200]).is_err());
        assert_eq!(s.writes, 0);
    }

    #[test]
    fn restore_makes_a_cracked_card_writable() {
        let secret = [1, 2, 3, 4, 5, 6];
        let mut sim = sim::Sim::cracked(secret);
        let mut c = Card::new(&mut sim);
        // Without the key nothing can be read.
        assert!(c.login(1, KeyType::A, &DEFAULT_KEY).is_err());
        c.t.reset().unwrap();
        // With the recovered key, restore resets every sector and wipes it.
        let r = c.restore(&[secret], Fill::Zero).unwrap();
        assert_eq!(r.reset, (0..16).collect::<Vec<_>>());
        assert!(r.locked.is_empty());
        c.login(5, KeyType::A, &DEFAULT_KEY).unwrap();
        assert_eq!(c.read_block(first_block(5)), Ok([0; 16]));
        // Random fill leaves no zero block and no old 0xAB block.
        c.t.reset().unwrap();
        c.restore(&[], Fill::Random).unwrap();
        c.login(5, KeyType::A, &DEFAULT_KEY).unwrap();
        let b = c.read_block(first_block(5)).unwrap();
        assert!(b != [0; 16] && b != [0xAB; 16]);
    }

    #[test]
    fn restore_reports_locked_sectors() {
        let mut sim = sim::Sim::cracked([9; 6]);
        let mut c = Card::new(&mut sim);
        // The real keys are unknown here, so nothing can be reset.
        let r = c.restore(&[], Fill::Keep).unwrap();
        assert!(r.reset.is_empty() && r.locked == (0..16).collect::<Vec<_>>());
    }

    #[test]
    fn write_uid_on_a_magic_card() {
        let mut sim = sim::Sim::magic();
        let mut c = Card::new(&mut sim);
        c.write_uid(&[0xCA, 0xFE, 0xBA, 0xBE]).unwrap();
        assert_eq!(c.uid().unwrap(), [0xCA, 0xFE, 0xBA, 0xBE]);
        // An ordinary card refuses.
        let mut plain = sim::Sim::classic();
        let mut c = Card::new(&mut plain);
        assert!(c.write_uid(&[1, 2, 3, 4]).is_err());
    }

    #[test]
    fn crack_finds_known_keys_then_relocks() {
        let secret = [0xA0, 0xB0, 0xC0, 0xD0, 0xE0, 0xF0];
        let mut sim = sim::Sim::cracked(secret);
        let mut c = Card::new(&mut sim);
        // The secret is in the dictionary, so every sector is found.
        let found = c.crack(WELL_KNOWN, &mut |_, _, _| true).unwrap();
        assert_eq!(found.len(), 16);
        // With transport access bits only key A can log in, which is enough.
        assert!(found.iter().all(|f| f.a == Some(secret) && f.any().is_some()));

        // Lock the card with a new key and random data; the old key stops working.
        let new = [1, 2, 3, 4, 5, 6];
        let r = c.relock(&found, Fill::Random, &new).unwrap();
        assert_eq!(r.reset.len(), 16);
        assert!(r.locked.is_empty());
        c.t.reset().unwrap();
        assert!(c.login(5, KeyType::A, &secret).is_err());
        c.t.reset().unwrap();
        c.login(5, KeyType::B, &new).unwrap();
        let b = c.read_block(first_block(5)).unwrap();
        assert!(b != [0; 16] && b != [0xAB; 16]);
    }

    #[test]
    fn crack_reports_unknown_sectors_and_can_stop() {
        let mut sim = sim::Sim::cracked([7; 6]);
        let mut c = Card::new(&mut sim);
        // The key is not in the list, so nothing is found; stop after one sector.
        let mut seen = 0;
        let found = c
            .crack(WELL_KNOWN, &mut |_, _, _| {
                seen += 1;
                false
            })
            .unwrap();
        assert_eq!((found.len(), seen), (1, 1));
        assert!(found[0].any().is_none());
        assert!(c.relock(&found, Fill::Keep, &DEFAULT_KEY).unwrap().locked == vec![found[0].sector]);
    }

    #[test]
    fn inspect_reads_type_and_keys() {
        // A fresh Classic card: all sectors on the default key.
        let mut sim = sim::Sim::classic();
        let i = Card::new(&mut sim).inspect(WELL_KNOWN).unwrap();
        assert_eq!(i.kind, CardType::Classic1K);
        assert!(i.writable && i.crackable && !i.protected);

        // A cracked card with an unknown key: nothing opens.
        let mut sim = sim::Sim::cracked([9; 6]);
        let i = Card::new(&mut sim).inspect(WELL_KNOWN).unwrap();
        assert!(!i.writable && !i.crackable && i.protected);

        // An NTAG is writable without a key.
        let mut sim = sim::Sim::ntag213();
        let i = Card::new(&mut sim).inspect(WELL_KNOWN).unwrap();
        assert_eq!(i.kind, CardType::Ultralight);
        assert!(i.writable && !i.crackable);
    }

    #[test]
    fn ntag_password_dictionary() {
        let mut sim = sim::Sim::ntag_locked([0x12, 0x34, 0x56, 0x78]);
        let mut c = Card::new(&mut sim);
        let hit = c.ntag_crack(NTAG_PWDS, &mut |_, _| true).unwrap();
        assert_eq!(hit, Some([0x12, 0x34, 0x56, 0x78]));

        // A password that is not in the list is not found.
        let mut sim = sim::Sim::ntag_locked([0xDE, 0xAD, 0xBE, 0xEF]);
        assert_eq!(Card::new(&mut sim).ntag_crack(NTAG_PWDS, &mut |_, _| true).unwrap(), None);

        // Not a MIFARE Classic job.
        let mut sim = sim::Sim::classic();
        assert!(Card::new(&mut sim).ntag_crack(NTAG_PWDS, &mut |_, _| true).is_err());
    }

    #[test]
    fn clone_card_to_a_magic_card() {
        // Put something recognisable on the source card.
        let mut src = sim::Sim::classic();
        {
            let mut c = Card::new(&mut src);
            c.login(1, KeyType::A, &DEFAULT_KEY).unwrap();
            c.write_raw(first_block(1), &[0xAB; 16]).unwrap();
        }
        let found = Card::new(&mut src).crack(WELL_KNOWN, &mut |_, _, _| true).unwrap();
        let dump = Card::new(&mut src).read_all(&found).unwrap();

        // Copy it onto a blank magic card.
        let mut dst = sim::Sim::magic();
        let res = Card::new(&mut dst).write_all(&dump, &[DEFAULT_KEY]).unwrap();
        assert!(res.locked.is_empty(), "locked: {:?}", res.locked);

        let mut c = Card::new(&mut dst);
        c.login(1, KeyType::A, &DEFAULT_KEY).unwrap();
        assert_eq!(c.read_block(first_block(1)).unwrap(), [0xAB; 16]);

        // The dump of the copy matches the dump of the source.
        let copy = Card::new(&mut dst).read_all(&found).unwrap();
        assert_eq!(copy, dump);
    }

    #[test]
    fn beep_is_sent() {
        let mut sim = sim::Sim::classic();
        Card::new(&mut sim).beep(3).unwrap();
        assert_eq!(sim.beeps, 1);
    }

    #[test]
    fn classic_blocks_and_keys() {
        let mut s = Sim::classic();
        let mut c = Card::new(&mut s);
        assert_eq!(c.uid().unwrap().len(), 4);
        let d = block_data("10023", false).unwrap();
        c.write_block(2, 1, KeyType::A, &DEFAULT_KEY, &d).unwrap();
        assert!(c.write_block(2, 3, KeyType::A, &DEFAULT_KEY, &d).is_err());
        assert!(c.write_block(0, 0, KeyType::A, &DEFAULT_KEY, &d).is_err());
        let (a, b) = ([1; 6], [2; 6]);
        c.change_keys(2, KeyType::A, &DEFAULT_KEY, &a, &b, Access::WriteWithB).unwrap();
        assert_eq!(c.login(2, KeyType::A, &DEFAULT_KEY), Err(Error::Auth(2)));
        assert!(c.write_block(2, 1, KeyType::A, &a, &d).is_err());
        c.write_block(2, 1, KeyType::B, &b, &d).unwrap();
        let dump = c.dump(&[]).unwrap();
        assert!(dump[2].1.is_none() && dump[3].1.is_some());
        assert_eq!(c.dump(&[a]).unwrap()[2].1.as_ref().unwrap()[1], d);
    }

    #[test]
    fn parsing() {
        assert_eq!(parse_key("FF:ff:00 11-22 33").unwrap(), [255, 255, 0, 0x11, 0x22, 0x33]);
        assert!(parse_key("FFFF").is_err());
        assert!(parse_hex("é1").is_err());
        assert!(block_data("12345678901234567", false).is_err());
    }
}
