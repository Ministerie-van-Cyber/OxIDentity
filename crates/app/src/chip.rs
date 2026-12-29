//! Combine a design's chip program with a record and write it to a card.

use oxidentity_core::{
    NdefTemplate, Project, Record, UID_FIELD,
    fields::{Ctx, expand},
};
use oxidentity_lang::{l, tr};
use oxidentity_nfc::{Card, CardType, Error, Key, KeyType, Transport, block_data, hex, ndef, parse_key};

pub struct Prepared {
    ndef: Option<Vec<u8>>,
    blocks: Vec<(u8, u8, KeyType, Key, [u8; 16])>,
}

pub fn prepare(p: &Project, record: Option<&Record>, number: usize) -> Result<Prepared, String> {
    let ctx = Ctx { record, number, preview: false };
    let ndef = match &p.chip.ndef {
        NdefTemplate::None => None,
        NdefTemplate::Url(t) | NdefTemplate::Text(t) => {
            let v = expand(t, &ctx);
            if v.trim().is_empty() || v.trim().ends_with("://") {
                return Err(l("De NFC-inhoud is leeg", "The NFC content is empty").into());
            }
            Some(if matches!(p.chip.ndef, NdefTemplate::Url(_)) { ndef::uri(v.trim()) } else { ndef::text(&v) })
        }
    };
    let used = ndef.as_ref().map_or(0, |m| Card::ndef_sectors(m.len()));
    let mut blocks = vec![];
    for b in &p.chip.blocks {
        let at = tr!("Sector {} blok {}", "Sector {} block {}", b.sector, b.block);
        if ndef.is_some() && b.sector as usize <= used {
            return Err(tr!(
                "{at}: sector 0 t/m {used} zijn nodig voor de NFC-inhoud. Kies een hogere sector.",
                "{at}: sectors 0 to {used} are needed for the NFC content. Choose a higher sector."
            ));
        }
        let key = parse_key(&b.key).map_err(|e| format!("{at}: {e}"))?;
        let data = block_data(&expand(&b.data, &ctx), b.hex).map_err(|e| format!("{at}: {e}"))?;
        blocks.push((b.sector, b.block, if b.key_b { KeyType::B } else { KeyType::A }, key, data));
    }
    Ok(Prepared { ndef, blocks })
}

/// The NDEF message a design would write for this record, so it can be exported
/// to another tool (such as a Flipper Zero `.nfc` file). `None` when the design
/// has no NFC content.
pub fn ndef_message(p: &Project, record: Option<&Record>, number: usize) -> Result<Option<Vec<u8>>, String> {
    Ok(prepare(p, record, number)?.ndef)
}

/// Write one card. Returns its serial number.
pub fn encode(t: &mut dyn Transport, p: &Project, record: Option<&Record>, number: usize) -> Result<String, String> {
    let mut card = Card::new(t);
    let uid = hex(&card.uid().map_err(|e| e.to_string())?);
    // The serial number of this very card may be part of what is written.
    let mut rec = record.cloned().unwrap_or_default();
    rec.insert(UID_FIELD.into(), uid.clone());
    let prep = prepare(p, Some(&rec), number)?;
    if !prep.blocks.is_empty() && card.kind.sectors() == 0 {
        return Err(tr!(
            "Blokken schrijven kan alleen op MIFARE Classic; dit is: {}",
            "Blocks can only be written to MIFARE Classic; this is: {}",
            card.kind.label()
        ));
    }
    for (s, b, kt, key, data) in &prep.blocks {
        card.write_block(*s, *b, *kt, key, data)
            .map_err(|e| tr!("Sector {s} blok {b}: {e}", "Sector {s} block {b}: {e}"))?;
    }
    if let Some(m) = &prep.ndef {
        card.write_ndef(m).map_err(|e| e.to_string())?;
    }
    Ok(uid)
}

/// Readable summary of whatever is on a card.
pub fn describe(t: &mut dyn Transport, keys: &[Key]) -> Result<(String, String), Error> {
    let mut card = Card::new(t);
    let uid = hex(&card.uid()?);
    let mut out =
        tr!("Type: {}\nSerienummer (UID): {uid}\n", "Type: {}\nSerial number (UID): {uid}\n", card.kind.label());
    match card.read_ndef() {
        Ok(m) => out.push_str(&tr!("NFC-inhoud: {}\n", "NFC content: {}\n", ndef::describe(&m))),
        Err(Error::NoCard) => return Err(Error::NoCard),
        Err(_) => out.push_str(l("NFC-inhoud: geen\n", "NFC content: none\n")),
    }
    if matches!(card.kind, CardType::ClassicMini | CardType::Classic1K | CardType::Classic4K) {
        out.push('\n');
        for (s, data) in card.dump(keys)? {
            match data {
                None => out.push_str(&tr!("Sector {s:2}: andere sleutel\n", "Sector {s:2}: different key\n")),
                Some(blocks) => {
                    for (b, d) in blocks.iter().enumerate() {
                        let text: String =
                            d.iter().map(|c| if (32..127).contains(c) { *c as char } else { '.' }).collect();
                        let label = if b == 0 { format!("Sector {s:2}") } else { " ".repeat(9) };
                        out.push_str(&format!("{label}  {b:2}  {}  {text}\n", hex(d)));
                    }
                }
            }
        }
    }
    Ok((uid, out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxidentity_core::BlockWrite;
    use oxidentity_nfc::sim::Sim;

    fn project() -> (Project, Record) {
        let mut p = Project::default();
        p.chip.ndef = NdefTemplate::Url("https://pas.example/{Nummer}?u={_uid}".into());
        p.chip.blocks.push(BlockWrite { sector: 5, ..Default::default() });
        (p, [("Nummer".to_string(), "10023".to_string())].into())
    }

    #[test]
    fn full_card() {
        let (p, r) = project();
        let mut s = Sim::classic();
        // Twice: a card can be rewritten.
        for _ in 0..2 {
            assert_eq!(encode(&mut s, &p, Some(&r), 1).unwrap(), "DEAD1001");
        }
        let (_, d) = describe(&mut s, &[]).unwrap();
        assert!(d.contains("https://pas.example/10023?u=DEAD1001"), "{d}");
        assert!(d.contains("10023..........."), "{d}");
    }

    #[test]
    fn conflicts_write_nothing() {
        let (mut p, r) = project();
        p.chip.blocks[0].sector = 1;
        let mut s = Sim::classic();
        assert!(encode(&mut s, &p, Some(&r), 1).is_err());
        p.chip.blocks[0].sector = 5;
        let mut n = Sim::ntag213();
        assert!(encode(&mut n, &p, Some(&r), 1).is_err());
        assert_eq!((s.writes, n.writes), (0, 0));
    }
}
