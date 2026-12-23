//! What we know about printer brands. Unknown printers work as well; a profile
//! only adds recognition and defaults.

use oxidentity_lang::tr;
pub struct Profile {
    pub brand: &'static str,
    /// Lowercase parts of the printer or driver name.
    patterns: &'static [&'static str],
    /// Driver text command per track, `{}` is the track data. `None` means it
    /// must be looked up in the driver manual.
    pub mag: Option<[&'static str; 3]>,
}

const fn p(brand: &'static str, patterns: &'static [&'static str]) -> Profile {
    Profile { brand, patterns, mag: None }
}

pub const PROFILES: &[Profile] = &[
    p("Zebra", &["zebra", "zxp", "zc100", "zc150", "zc300", "zc350", "zc10l", "eltron", "p330", "p430"]),
    Profile {
        brand: "Magicard",
        patterns: &["magicard", "enduro", "rio pro", "pronto", "ultima", "helix", "prima 8"],
        mag: Some(["~1,%{}?", "~2,;{}?", "~3,;{}?"]),
    },
    p("Polaroid", &["polaroid", "p3500", "p4500", "p5500"]),
    Profile {
        brand: "HID Fargo",
        patterns: &["fargo", "dtc1", "dtc4", "dtc5", "hdp5", "hdp6", "hdp8", "hdpii", "c50", "ink1000"],
        mag: Some(["~1%{}?", "~2;{}?", "~3;{}?"]),
    },
    p(
        "Evolis",
        &[
            "evolis", "primacy", "zenius", "badgy", "avansia", "elypso", "agilia", "edikio", "pebble", "tattoo",
            "dualys", "quantum",
        ],
    ),
    p(
        "Entrust Datacard",
        &["datacard", "entrust", "sigma ds", "sd160", "sd260", "sd360", "cd800", "cr805", "sp35", "sp55", "sp75"],
    ),
    p("Matica", &["matica", "espresso", "chica", "xid8", "xid 8", "mc110", "mc210", "mc310", "mc660", "edisecure"]),
    p("IDP", &["idp smart", "smart-31", "smart-51", "smart-70", "smart-81", "smart31", "smart51", "smart-21"]),
    p("Seaory", &["seaory"]),
    p("HiTi", &["hiti", "cs-200", "cs-220", "cs-230", "cs-290"]),
    p("Nisca", &["nisca", "pr-c101", "pr-c201", "pr5350", "pr5360"]),
    p("Pointman", &["pointman", "nuvia", "tp-9"]),
    p("Dascom", &["dascom", "dc-3300", "dc-7600"]),
    p("SwiftColor", &["swiftcolor", "scc-4000"]),
    p("Authentys", &["authentys"]),
    p("Javelin", &["javelin", "j230", "j330"]),
];

pub fn detect(printer: &str) -> Option<&'static Profile> {
    let n = printer.to_lowercase().replace('_', " ");
    PROFILES.iter().find(|p| p.patterns.iter().any(|x| n.contains(x)))
}

/// Models that cannot turn the card over. Others may still be sold without
/// that option, such as the Evolis Primacy.
pub fn single_sided(printer: &str) -> bool {
    printer.to_lowercase().contains("zenius")
}

/// Track rules from ISO/IEC 7811: allowed characters and length.
pub fn check_track(track: usize, data: &str) -> Result<(), String> {
    let (max, ok): (usize, fn(char) -> bool) = match track {
        0 => (76, |c| (' '..='_').contains(&c) && !"%?".contains(c)),
        1 => (37, |c| c.is_ascii_digit() || c == '='),
        _ => (104, |c| c.is_ascii_digit() || c == '='),
    };
    if data.chars().count() > max {
        return Err(tr!("Spoor {}: maximaal {max} tekens", "Track {}: {max} characters at most", track + 1));
    }
    if let Some(c) = data.chars().find(|c| !ok(*c)) {
        return Err(tr!(
            "Spoor {}: teken \"{c}\" is niet toegestaan",
            "Track {}: character \"{c}\" is not allowed",
            track + 1
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recognises() {
        for (n, b) in [
            ("Zebra ZC300 USB Card Printer", "Zebra"),
            ("Magicard_Rio_Pro_360", "Magicard"),
            ("Polaroid P4500S", "Polaroid"),
            ("Evolis Primacy 2", "Evolis"),
            ("Evolis Zenius", "Evolis"),
            ("DTC1250e Card Printer", "HID Fargo"),
        ] {
            assert_eq!(detect(n).unwrap().brand, b);
        }
        assert!(single_sided("Evolis_Zenius") && !single_sided("Evolis Primacy"));
        assert!(detect("Brother HL-2130").is_none());
        assert!(check_track(1, "123=9").is_ok() && check_track(1, "A").is_err());
        assert!(check_track(0, "JAN^DE VRIES").is_ok() && check_track(0, "jan").is_err());
    }
}
