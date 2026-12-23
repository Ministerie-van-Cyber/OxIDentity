//! Which cards have been printed. Kept with the person, in fields that start
//! with an underscore, so it travels with the project.

use crate::{Project, Record, UID_FIELD};
use std::collections::HashMap;

/// When the card was last printed, as `2026-12-31 23:59`.
pub const PRINTED_FIELD: &str = "_printed";
pub const PRINTS_FIELD: &str = "_prints";
/// Everything we keep ourselves, in display order.
pub const KEPT: [&str; 3] = [UID_FIELD, PRINTED_FIELD, PRINTS_FIELD];

pub fn now() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()
}

pub fn printed(r: &Record) -> bool {
    r.get(PRINTED_FIELD).is_some_and(|v| !v.is_empty())
}

/// "31-12-2026 23:59 (2x)", or nothing.
pub fn label(r: &Record) -> String {
    let Some(at) = r.get(PRINTED_FIELD).filter(|v| !v.is_empty()) else { return String::new() };
    let at = chrono::NaiveDateTime::parse_from_str(at, "%Y-%m-%d %H:%M")
        .map_or(at.clone(), |d| d.format("%d-%m-%Y %H:%M").to_string());
    match r.get(PRINTS_FIELD).and_then(|n| n.parse::<u32>().ok()) {
        Some(n) if n > 1 => format!("{at} ({n}×)"),
        _ => at,
    }
}

pub fn set_printed(r: &mut Record, at: &str, times: u32) {
    let n = r.get(PRINTS_FIELD).and_then(|n| n.parse::<u32>().ok()).unwrap_or(0);
    r.insert(PRINTED_FIELD.into(), at.into());
    r.insert(PRINTS_FIELD.into(), n.saturating_add(times).to_string());
}

pub fn clear_printed(r: &mut Record) {
    r.remove(PRINTED_FIELD);
    r.remove(PRINTS_FIELD);
}

/// What the user filled in.
fn own(r: &Record) -> Vec<(&String, &String)> {
    r.iter().filter(|(k, v)| !k.starts_with('_') && !v.is_empty()).collect()
}

/// Where a card is now, as rows may have moved since it was looked up.
pub fn find(p: &Project, index: usize, card: &Record) -> Option<usize> {
    let card = own(card);
    if p.records.get(index).is_some_and(|r| own(r) == card) {
        return Some(index);
    }
    p.records.iter().position(|r| own(r) == card)
}

/// Give people who are in both lists, with exactly the same data, what we kept
/// about them.
pub(crate) fn carry_over(old: &[Record], new: &mut [Record]) {
    let mut known: HashMap<_, Vec<&Record>> = HashMap::new();
    for r in old.iter().rev() {
        known.entry(own(r)).or_default().push(r);
    }
    let found: Vec<_> = new.iter().map(|r| known.get_mut(&own(r)).and_then(Vec::pop)).collect();
    for (r, o) in new.iter_mut().zip(found) {
        r.extend(KEPT.iter().filter_map(|k| Some((k.to_string(), o?.get(*k)?.clone()))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{Table, import};

    fn table(names: &[&str]) -> Table {
        Table { columns: vec!["Naam".into()], rows: names.iter().map(|n| vec![n.to_string()]).collect() }
    }

    #[test]
    fn prints_are_kept() {
        let mut p = Project::default();
        import(&mut p, &table(&["An", "Bo", "Bo"]), None, false);
        let bo = p.records[1].clone();
        set_printed(&mut p.records[1], "2026-12-31 23:59", 1);
        assert_eq!(label(&p.records[1]), "31-12-2026 23:59");
        set_printed(&mut p.records[1], "2027-01-02 08:00", 2);
        assert_eq!(label(&p.records[1]), "02-01-2027 08:00 (3×)");
        assert!(!printed(&p.records[0]) && label(&p.records[0]).is_empty());

        // A new version of the list keeps what is known about the same people.
        import(&mut p, &table(&["Cis", "Bo", "An", "Bo"]), None, false);
        assert_eq!(p.records.iter().map(printed).collect::<Vec<_>>(), [false, true, false, false]);
        assert_eq!(find(&p, 1, &bo), Some(1));
        assert_eq!(find(&p, 0, &bo), Some(1));
        p.records.clear();
        assert_eq!(find(&p, 0, &bo), None);
    }

    #[test]
    fn peek_reads_only_the_first_card() {
        let png = |c: u8| {
            let mut x = tiny_skia::Pixmap::new(4, 4).unwrap();
            x.fill(tiny_skia::Color::from_rgba8(c, 0, 0, 255));
            x.encode_png().unwrap()
        };
        let mut p = Project::default();
        for c in [1, 2] {
            let id = p.assets.add_image(&png(c)).unwrap();
            p.records.push(Record::from([("Foto".into(), id)]));
        }
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a.roest");
        crate::file::save(&p.into(), &f).unwrap();
        let q = crate::file::peek(&f).unwrap().cards.remove(0);
        assert_eq!((q.records.len(), q.assets.len()), (2, 1));
        assert!(q.assets.get(&q.records[0]["Foto"]).is_some());
    }
}
