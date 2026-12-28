//! Random card numbers, one per card.
//!
//! A number is written into the data of a card once. Printing the card again
//! gives the same number, so it can be linked to a person in another system.

use crate::{Project, Record};
use std::collections::{BTreeMap, HashSet};

/// What a new column with random numbers starts with.
pub const PATTERN: &str = "#### #### ####";

/// `pattern` with a random digit in the place of every `#`. The numbers come
/// from the operating system, so nobody can work out the next one.
fn number(pattern: &str) -> Option<String> {
    let mut pool = vec![];
    pattern
        .chars()
        .map(|c| {
            if c != '#' {
                return Some(c);
            }
            loop {
                if pool.is_empty() {
                    pool = vec![0u8; 32];
                    getrandom::fill(&mut pool).ok()?;
                }
                // 250 and up would make some digits more likely than others.
                if let Some(b) = pool.pop().filter(|b| *b < 250) {
                    return Some((b'0' + b % 10) as char);
                }
            }
        })
        .collect()
}

fn fill(records: &mut [Record], field: &str, pattern: &str) {
    let key = |v: &str| v.trim().to_lowercase();
    let mut taken: HashSet<String> = records.iter().filter_map(|r| r.get(field)).map(|v| key(v)).collect();
    for r in records.iter_mut().filter(|r| r.get(field).is_none_or(|v| v.trim().is_empty())) {
        // A short pattern can run out of numbers; the card then stays empty.
        let free = (0..1000).find_map(|_| number(pattern).filter(|n| !taken.contains(&key(n))));
        if let Some(n) = free {
            taken.insert(key(&n));
            r.insert(field.into(), n);
        }
    }
}

impl Project {
    /// Give every card without a number one that no other card here has.
    pub fn fill_random(&mut self) {
        let columns: BTreeMap<_, _> = self.random.iter().filter(|(f, _)| self.fields.contains(f)).collect();
        for (field, pattern) in columns {
            if pattern.contains('#') {
                fill(&mut self.records, field, pattern);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(pattern: &str, numbers: &[&str]) -> Project {
        Project {
            fields: vec!["Nr".into()],
            random: [("Nr".to_string(), pattern.to_string())].into(),
            records: numbers.iter().map(|n| [("Nr".to_string(), n.to_string())].into()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn fills_only_empty_cards_and_keeps_numbers() {
        let mut p = project("CARD #### ####", &["mine", "", " "]);
        p.records.push(Record::new());
        p.fill_random();
        assert_eq!(p.records[0]["Nr"], "mine");
        for r in &p.records[1..] {
            let n = &r["Nr"];
            assert!(n.len() == 14 && n.starts_with("CARD ") && n[5..].replace(' ', "").parse::<u32>().is_ok(), "{n}");
        }
        let before = p.records.clone();
        p.fill_random();
        assert_eq!(p.records, before);
    }

    #[test]
    fn numbers_are_unique() {
        let mut p = project("a#", &[""; 12]);
        p.records[0].insert("Nr".into(), "A7".into());
        p.fill_random();
        let mut all: Vec<_> = p.records.iter().map(|r| r["Nr"].to_lowercase()).filter(|n| !n.is_empty()).collect();
        // Ten numbers for twelve cards, and one of them was taken.
        assert_eq!(all.len(), 10);
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 10);
    }

    #[test]
    fn needs_a_place_for_digits() {
        let mut p = project("vast", &["", ""]);
        p.fill_random();
        assert!(p.records.iter().all(|r| r["Nr"].is_empty()));
    }
}
