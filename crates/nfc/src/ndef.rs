//! NDEF messages with a single record.

const PREFIXES: [(u8, &str); 6] =
    [(2, "https://www."), (1, "http://www."), (4, "https://"), (3, "http://"), (5, "tel:"), (6, "mailto:")];

fn record(kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut v = if payload.len() < 256 {
        vec![0xD1, 1, payload.len() as u8]
    } else {
        let mut v = vec![0xC1, 1];
        v.extend((payload.len() as u32).to_be_bytes());
        v
    };
    v.push(kind);
    v.extend(payload);
    v
}

pub fn uri(u: &str) -> Vec<u8> {
    let (code, rest) = PREFIXES.iter().find_map(|(c, p)| u.strip_prefix(p).map(|r| (*c, r))).unwrap_or((0, u));
    let mut p = vec![code];
    p.extend(rest.as_bytes());
    record(b'U', &p)
}

pub fn text(t: &str) -> Vec<u8> {
    let mut p = vec![2];
    p.extend(b"nl");
    p.extend(t.as_bytes());
    record(b'T', &p)
}

pub(crate) fn tlv_len(n: usize) -> usize {
    n + if n < 255 { 3 } else { 5 }
}

pub(crate) fn to_tlv(m: &[u8]) -> Vec<u8> {
    let mut v = vec![0x03];
    if m.len() < 255 {
        v.push(m.len() as u8);
    } else {
        v.push(0xFF);
        v.extend((m.len() as u16).to_be_bytes());
    }
    v.extend(m);
    v.push(0xFE);
    v
}

pub(crate) fn from_tlv(d: &[u8]) -> Option<Vec<u8>> {
    let mut i = 0;
    loop {
        let t = *d.get(i)?;
        if t == 0 {
            i += 1;
            continue;
        }
        if t == 0xFE {
            return None;
        }
        let mut len = *d.get(i + 1)? as usize;
        i += 2;
        if len == 255 {
            len = u16::from_be_bytes([*d.get(i)?, *d.get(i + 1)?]) as usize;
            i += 2;
        }
        let body = d.get(i..i + len)?;
        if t == 3 {
            return Some(body.to_vec());
        }
        i += len;
    }
}

/// Human readable form of the first record.
pub fn describe(m: &[u8]) -> String {
    let parse = || -> Option<String> {
        let flags = *m.first()?;
        let tlen = *m.get(1)? as usize;
        let (plen, mut i) = if flags & 0x10 != 0 {
            (*m.get(2)? as usize, 3)
        } else {
            (u32::from_be_bytes(m.get(2..6)?.try_into().ok()?) as usize, 6)
        };
        if flags & 0x08 != 0 {
            i += 1 + *m.get(i)? as usize;
        }
        let kind = m.get(i..i + tlen)?;
        let p = m.get(i + tlen..(i + tlen).checked_add(plen)?)?;
        match kind {
            b"U" => {
                let prefix = PREFIXES.iter().find(|(c, _)| Some(c) == p.first()).map_or("", |x| x.1);
                Some(format!("{prefix}{}", String::from_utf8_lossy(p.get(1..)?)))
            }
            b"T" => Some(String::from_utf8_lossy(p.get(1 + (*p.first()? & 0x3F) as usize..)?).into_owned()),
            k => Some(format!("[{}] {plen} bytes", String::from_utf8_lossy(k))),
        }
    };
    parse().unwrap_or_else(|| format!("{} bytes", m.len()))
}
