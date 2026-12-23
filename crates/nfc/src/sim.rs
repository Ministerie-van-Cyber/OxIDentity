//! Simulated cards for tests and for trying the program without a reader.

use crate::*;

enum Chip {
    Classic { blocks: Vec<[u8; 16]>, key: Key, auth: Option<(u8, KeyType)>, magic: bool },
    Type2 { pages: Vec<[u8; 4]>, pwd: Option<[u8; 4]>, authed: bool },
    Type4 { selected: u16, file: Vec<u8> },
}

pub struct Sim {
    chip: Chip,
    pub writes: usize,
    pub beeps: usize,
    uid: Vec<u8>,
}

fn atr(name: u8) -> Vec<u8> {
    vec![0x3B, 0x8F, 0x80, 1, 0x80, 0x4F, 0x0C, 0xA0, 0, 0, 3, 6, 3, 0, name, 0, 0, 0, 0, 0x68]
}

impl Sim {
    pub fn classic() -> Sim {
        let mut blocks = vec![[0u8; 16]; 64];
        for s in 0..16 {
            blocks[s * 4 + 3] =
                [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x07, 0x80, 0x69, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];
        }
        Sim {
            chip: Chip::Classic { blocks, key: [0; 6], auth: None, magic: false },
            writes: 0,
            beeps: 0,
            uid: vec![0xDE, 0xAD, 0x10, 0x01],
        }
    }

    /// A card whose sectors carry a non-default key, as a cracked card would.
    pub fn cracked(key: Key) -> Sim {
        let mut s = Sim::classic();
        if let Chip::Classic { blocks, .. } = &mut s.chip {
            for sec in 0..16 {
                blocks[sec * 4 + 3][..6].copy_from_slice(&key);
                blocks[sec * 4 + 3][10..].copy_from_slice(&key);
                // Put something in the data blocks so a wipe is visible.
                for b in 0..3 {
                    if sec * 4 + b != 0 {
                        blocks[sec * 4 + b] = [0xAB; 16];
                    }
                }
            }
        }
        s
    }

    /// A gen2 magic card: block 0 can be written after a normal login.
    pub fn magic() -> Sim {
        let mut s = Sim::classic();
        if let Chip::Classic { magic, blocks, .. } = &mut s.chip {
            *magic = true;
            blocks[0][..4].copy_from_slice(&[0xDE, 0xAD, 0x10, 0x01]);
        }
        s
    }
    pub fn ntag213() -> Sim {
        let mut pages = vec![[0u8; 4]; 45];
        pages[3] = [0xE1, 0x10, 0x12, 0];
        pages[4] = [0x01, 0x03, 0xA0, 0x0C];
        pages[5] = [0x34, 0x03, 0x00, 0xFE];
        pages[41] = [0, 0, 0, 0xFF]; // CFG0: AUTH0 = 0xFF, no protection
        Sim {
            chip: Chip::Type2 { pages, pwd: None, authed: false },
            writes: 0,
            beeps: 0,
            uid: vec![4, 1, 2, 3, 4, 5, 6],
        }
    }

    /// An NTAG locked with a password, protecting writes from page 4 on.
    pub fn ntag_locked(pwd: [u8; 4]) -> Sim {
        let mut s = Sim::ntag213();
        if let Chip::Type2 { pages, pwd: p, .. } = &mut s.chip {
            pages[41] = [0, 0, 0, 0x04];
            pages[43] = pwd;
            *p = Some(pwd);
        }
        s
    }
    pub fn type4() -> Sim {
        Sim {
            chip: Chip::Type4 { selected: 0, file: vec![0; 256] },
            writes: 0,
            beeps: 0,
            uid: vec![4, 9, 9, 9, 9, 9, 9],
        }
    }
    pub fn set_uid(&mut self, uid: Vec<u8>) {
        self.uid = uid;
    }
}

/// Access condition of block group `g` as C1C2C3.
fn cond(trailer: &[u8; 16], g: usize) -> u8 {
    let b = &trailer[6..9];
    ((b[1] >> (4 + g)) & 1) << 2 | ((b[2] >> g) & 1) << 1 | ((b[2] >> (4 + g)) & 1)
}

impl Transport for Sim {
    fn atr(&self) -> Vec<u8> {
        match self.chip {
            Chip::Classic { .. } => atr(1),
            Chip::Type2 { .. } => atr(3),
            Chip::Type4 { .. } => vec![0x3B, 0x81, 0x80, 0x01, 0x80, 0x80],
        }
    }
    fn reset(&mut self) -> Result<()> {
        if let Chip::Classic { auth, .. } = &mut self.chip {
            *auth = None;
        }
        Ok(())
    }
    fn transmit(&mut self, a: &[u8]) -> Result<Vec<u8>> {
        const FAIL: [u8; 2] = [0x63, 0x00];
        let ok = |mut d: Vec<u8>| {
            d.extend([0x90, 0x00]);
            Ok(d)
        };
        // ACR122U LED/buzzer control: just acknowledge it.
        if a.starts_with(&[0xFF, 0x00, 0x40]) {
            self.beeps += 1;
            return Ok(vec![0x90, 0x00]);
        }
        if a.starts_with(&[0xFF, 0xCA]) {
            // A magic card answers with the serial number written in block 0.
            if let Chip::Classic { blocks, magic: true, .. } = &self.chip {
                return ok(blocks[0][..4].to_vec());
            }
            return ok(self.uid.clone());
        }
        match &mut self.chip {
            Chip::Classic { blocks, key, auth, magic } => match a[..2] {
                [0xFF, 0x82] => {
                    key.copy_from_slice(&a[5..11]);
                    ok(vec![])
                }
                [0xFF, 0x86] => {
                    let s = a[7] / 4;
                    let t = blocks[s as usize * 4 + 3];
                    let kt = if a[8] == 0x60 { KeyType::A } else { KeyType::B };
                    let want = if kt == KeyType::A { &t[..6] } else { &t[10..] };
                    // Key B cannot log in while the access bits make it readable.
                    let b_ok = kt == KeyType::A || !matches!(cond(&t, 3), 0b000..=0b010);
                    if want == key && b_ok {
                        *auth = Some((s, kt));
                        ok(vec![])
                    } else {
                        *auth = None;
                        Ok(FAIL.into())
                    }
                }
                [0xFF, ins @ (0xB0 | 0xD6)] => {
                    let b = a[3];
                    let Some((_, kt)) = auth.filter(|x| x.0 == b / 4) else { return Ok(FAIL.into()) };
                    let c = cond(&blocks[(b | 3) as usize], (b % 4) as usize);
                    if ins == 0xB0 {
                        let mut d = blocks[b as usize];
                        if b % 4 == 3 {
                            d[..6].fill(0);
                        }
                        return ok(d.to_vec());
                    }
                    let is_b = kt == KeyType::B;
                    let allowed = if b % 4 == 3 {
                        match c {
                            0b001 => !is_b,
                            0b011 => is_b,
                            _ => false,
                        }
                    } else {
                        match c {
                            0b000 => true,
                            0b100 | 0b110 | 0b011 => is_b,
                            _ => false,
                        }
                    };
                    if b == 0 && !(*magic && allowed) {
                        return Ok(FAIL.into());
                    }
                    if b != 0 && !allowed {
                        return Ok(FAIL.into());
                    }
                    blocks[b as usize].copy_from_slice(&a[5..21]);
                    self.writes += 1;
                    ok(vec![])
                }
                _ => Ok(vec![0x6D, 0x00]),
            },
            Chip::Type2 { pages, pwd, authed } => {
                // PWD_AUTH (0x1B) through the transparent channel.
                if a.starts_with(&[0xFF, 0x00, 0x00, 0x00]) && a.get(5..8) == Some(&[0xD4, 0x42, 0x1B]) {
                    if pwd.is_none() || pwd.as_ref().map(|p| p[..] == a[8..12]) == Some(true) {
                        *authed = true;
                        return ok(vec![0xD5, 0x43, 0x00, 0x00, 0x00]);
                    }
                    return Ok(FAIL.into());
                }
                let auth0 = pages[41][3] as usize;
                match a[..2] {
                    [0xFF, 0xB0] => {
                        let p = a[3] as usize;
                        ok((p..p + 4).flat_map(|i| pages[i % 45]).collect())
                    }
                    [0xFF, 0xD6] if a[4] == 4 && (4..40).contains(&a[3]) => {
                        if pwd.is_some() && !*authed && a[3] as usize >= auth0 {
                            return Ok(FAIL.into());
                        }
                        pages[a[3] as usize].copy_from_slice(&a[5..9]);
                        self.writes += 1;
                        ok(vec![])
                    }
                    _ => Ok(FAIL.into()),
                }
            }
            Chip::Type4 { selected, file } => match a[..2] {
                [0x00, 0xA4] => {
                    *selected = if a[2] == 4 { 0 } else { u16::from_be_bytes([a[5], a[6]]) };
                    ok(vec![])
                }
                [0x00, ins @ (0xB0 | 0xD6)] => {
                    let cc = [0, 0x0F, 0x20, 0, 0x3B, 0, 0x34, 4, 6, 0xE1, 4, 1, 0, 0, 0];
                    let at = u16::from_be_bytes([a[2], a[3]]) as usize;
                    let n = a[4] as usize;
                    match (*selected, ins) {
                        (0xE103, 0xB0) => ok(cc[at..at + n].to_vec()),
                        (0xE104, 0xB0) => ok(file[at..at + n].to_vec()),
                        (0xE104, _) => {
                            file[at..at + n].copy_from_slice(&a[5..]);
                            self.writes += 1;
                            ok(vec![])
                        }
                        _ => Ok(vec![0x6A, 0x82]),
                    }
                }
                _ => Ok(vec![0x6D, 0x00]),
            },
        }
    }
}
