//! Ready-made designs to start from.

use crate::*;
use oxidentity_lang::{english, l};

pub struct Template {
    nl: &'static str,
    en: &'static str,
    build: fn() -> Project,
}

/// Where the Ministry of Cyber cards start in `TEMPLATES`.
pub const CYBER: usize = 9;

impl Template {
    pub fn name(&self) -> &'static str {
        l(self.nl, self.en)
    }
    /// The design in the current language, field names included.
    pub fn build(&self) -> Project {
        let mut p = (self.build)();
        if english() {
            translate(&mut p, &mut |_| {});
        }
        p.name = if p.fields.is_empty() { String::new() } else { self.name().into() };
        p
    }
}

pub const TEMPLATES: &[Template] = &[
    Template { nl: "Leeg liggend", en: "Blank landscape", build: || blank(false) },
    Template { nl: "Leeg staand", en: "Blank portrait", build: || blank(true) },
    Template { nl: "Personeelspas", en: "Staff card", build: personnel },
    Template { nl: "Toegangspas staand", en: "Access card, portrait", build: access },
    Template { nl: "Bezoekerspas", en: "Visitor card", build: visitor },
    Template { nl: "Schoolpas", en: "Student card", build: student },
    Template { nl: "Clubpas", en: "Membership card", build: member },
    Template { nl: "Eventbadge", en: "Event badge", build: event },
    Template { nl: "Parkeerkaart", en: "Parking permit", build: parking },
];

const INK: Color = Color::hex(0x18242B);
const SOFT: Color = Color::hex(0x5C6B73);

fn blank(portrait: bool) -> Project {
    let (w, h) = CR80_MM;
    Project { size_mm: if portrait { (h, w) } else { (w, h) }, ..Default::default() }
}

fn finish(name: &str, mut p: Project, fields: &[&str]) -> Project {
    p.name = name.into();
    p.fields = fields.iter().map(|s| s.to_string()).collect();
    let mut id = 1;
    for s in std::iter::once(&mut p.front).chain(p.back.as_mut()) {
        for e in &mut s.elements {
            e.id = id;
            id += 1;
        }
    }
    p
}

type Box4 = (f32, f32, f32, f32);

fn text(name: &str, b: Box4, s: &str, size: f32, bold: bool, color: Color, align: HAlign) -> Element {
    Element::new(name, b, Kind::Text(Text { text: s.into(), size_pt: size, bold, color, align, ..Default::default() }))
}

fn rect(name: &str, b: Box4, fill: Fill, radius: f32) -> Element {
    let mut e = Element::new(name, b, Kind::Shape(Shape { fill: Some(fill), radius, ..Default::default() }));
    e.locked = true;
    e
}

fn circle(name: &str, b: Box4, fill: Fill) -> Element {
    let mut e = Element::new(name, b, Kind::Shape(Shape { fill: Some(fill), ellipse: true, ..Default::default() }));
    e.locked = true;
    e
}

fn photo(b: Box4, radius: f32, ellipse: bool, ring: Option<Color>) -> Element {
    let img = Image {
        radius,
        ellipse,
        stroke: ring.unwrap_or(Color::BLACK),
        stroke_mm: if ring.is_some() { 0.8 } else { 0.0 },
        ..Default::default()
    };
    Element::new("Foto", b, Kind::Image(img))
}

fn code(name: &str, b: Box4, symbology: Symbology, s: &str) -> Element {
    let mut e = Element::new(name, b, Kind::Barcode(Barcode { symbology, text: s.into(), ..Default::default() }));
    e.k_panel = true;
    e
}

use Fill::Solid;
use HAlign::*;

fn access() -> Project {
    let navy = Color::hex(0x1C2B4A);
    let mut p = blank(true);
    p.front.elements = vec![
        rect("Kop", (0.0, 0.0, 54.0, 36.0), Fill::Gradient { from: navy, to: Color::hex(0x35598F), angle: 60.0 }, 0.0),
        text("Organisatie", (5.0, 5.0, 44.0, 6.0), "UW ORGANISATIE", 9.0, true, Color::WHITE, Center),
        photo((11.0, 15.0, 32.0, 32.0), 0.0, true, Some(Color::WHITE)),
        text("Naam", (3.0, 50.0, 48.0, 8.0), "{Naam}", 15.0, true, navy, Center),
        text("Afdeling", (3.0, 57.5, 48.0, 5.0), "{Afdeling}", 9.0, false, SOFT, Center),
        rect("Zonevlak", (13.0, 66.0, 28.0, 8.0), Solid(Color::hex(0xF2C14E)), 4.0),
        text("Zone", (14.0, 66.0, 26.0, 8.0), "Zone {Zone}", 11.0, true, navy, Center),
        text("Nummer", (3.0, 77.5, 48.0, 4.5), "{Nummer}", 8.0, false, SOFT, Center),
    ];
    finish("Toegangspas", p, &["Naam", "Afdeling", "Zone", "Nummer", "Foto"])
}

fn visitor() -> Project {
    let red = Color::hex(0xC8402F);
    let mut p = blank(false);
    p.front.elements = vec![
        rect("Kop", (0.0, 0.0, 85.6, 17.0), Solid(red), 0.0),
        text("Titel", (5.0, 2.0, 75.6, 13.0), "BEZOEKER", 28.0, true, Color::WHITE, Left),
        text("Naam", (5.0, 21.0, 55.0, 10.0), "{Naam}", 19.0, true, INK, Left),
        text("Bedrijf", (5.0, 31.0, 55.0, 6.0), "{Bedrijf}", 11.0, false, SOFT, Left),
        text("Gastheer", (5.0, 42.0, 55.0, 5.0), "Bezoekt {Contactpersoon}", 9.0, false, INK, Left),
        text("Datum", (5.0, 46.5, 55.0, 5.0), "{_date}", 9.0, true, INK, Left),
        code("QR-code", (62.0, 28.0, 20.0, 20.0), Symbology::Qr, "{Nummer}"),
    ];
    finish("Bezoekerspas", p, &["Naam", "Bedrijf", "Contactpersoon", "Nummer"])
}

fn student() -> Project {
    let plum = Color::hex(0x5B2A6E);
    let mut p = blank(false);
    p.front.background = Solid(Color::hex(0xFBF7F0));
    p.front.elements = vec![
        circle("Cirkel groot", (52.0, -28.0, 60.0, 60.0), Solid(plum)),
        circle("Cirkel klein", (72.0, 20.0, 22.0, 22.0), Solid(Color::hex(0xF08A4B))),
        text("School", (5.0, 5.0, 46.0, 6.0), "Naam van de school", 11.0, true, plum, Left),
        photo((5.0, 15.0, 24.0, 31.0), 2.5, false, None),
        text("Naam", (32.0, 24.0, 38.0, 7.0), "{Naam}", 14.0, true, INK, Left),
        text("Klas", (32.0, 31.0, 38.0, 5.0), "Klas {Klas}", 10.0, false, SOFT, Left),
        code("Leerlingcode", (32.0, 38.0, 38.0, 8.0), Symbology::Code128, "{Leerlingnummer}"),
        text("Schooljaar", (53.0, 5.0, 28.0, 6.0), "{Schooljaar}", 11.0, true, Color::WHITE, Right),
    ];
    finish("Schoolpas", p, &["Naam", "Klas", "Leerlingnummer", "Schooljaar", "Foto"])
}

fn member() -> Project {
    let lime = Color::hex(0xD5F25C);
    let mut p = blank(false);
    p.front.background = Fill::Gradient { from: Color::hex(0x14181A), to: Color::hex(0x2F3B35), angle: 35.0 };
    p.front.elements = vec![
        rect("Accent", (5.0, 6.0, 1.2, 11.0), Solid(lime), 0.6),
        text("Club", (9.0, 5.0, 50.0, 7.0), "Naam van de club", 14.0, true, Color::WHITE, Left),
        text("Soort", (9.0, 12.0, 50.0, 5.0), "{Lidmaatschap}", 9.0, false, lime, Left),
        text("Naam", (5.0, 36.0, 50.0, 7.0), "{Naam}", 14.0, true, Color::WHITE, Left),
        text("Lidnummer", (5.0, 43.0, 50.0, 5.0), "Lid {Lidnummer}", 9.0, false, Color::hex(0xB8C4BE), Left),
        code("QR-code", (61.0, 29.0, 20.0, 20.0), Symbology::Qr, "{Lidnummer}"),
    ];
    finish("Clubpas", p, &["Naam", "Lidmaatschap", "Lidnummer"])
}

fn event() -> Project {
    let mut p = blank(true);
    let blue = Color::hex(0x2447D8);
    p.front.background = Solid(Color::hex(0xF4F1E8));
    p.front.elements = vec![
        circle("Zon", (30.0, -12.0, 36.0, 36.0), Solid(Color::hex(0xFF6B4A))),
        text("Evenement", (4.0, 6.0, 30.0, 6.0), "Evenement", 13.0, true, blue, Left),
        text("Datum", (4.0, 12.0, 30.0, 4.5), "1 januari", 8.0, false, INK, Left),
        text("Voornaam", (4.0, 30.0, 46.0, 12.0), "{Voornaam}", 26.0, true, INK, Left),
        text("Achternaam", (4.0, 41.5, 46.0, 7.0), "{Achternaam}", 13.0, false, INK, Left),
        text("Bedrijf", (4.0, 49.0, 46.0, 5.0), "{Bedrijf}", 9.0, false, SOFT, Left),
        rect("Rolvlak", (0.0, 75.6, 54.0, 10.0), Solid(blue), 0.0),
        text("Rol", (4.0, 75.6, 46.0, 10.0), "{Rol|upper}", 14.0, true, Color::WHITE, Left),
        code("QR-code", (34.0, 56.5, 16.0, 16.0), Symbology::Qr, "{Nummer}"),
    ];
    finish("Eventbadge", p, &["Voornaam", "Achternaam", "Bedrijf", "Rol", "Nummer"])
}

fn parking() -> Project {
    let blue = Color::hex(0x0B5FA5);
    let mut p = blank(false);
    p.front.elements = vec![
        rect("P-vlak", (5.0, 6.0, 26.0, 26.0), Solid(blue), 4.0),
        text("P", (5.0, 6.0, 26.0, 26.0), "P", 58.0, true, Color::WHITE, Center),
        text("Titel", (36.0, 6.0, 45.0, 6.0), "Parkeerkaart", 12.0, true, blue, Left),
        text("Kenteken", (36.0, 14.0, 45.0, 12.0), "{Kenteken|upper}", 24.0, true, INK, Left),
        text("Houder", (36.0, 26.5, 45.0, 5.5), "{Naam}", 10.0, false, SOFT, Left),
        text("Geldig", (5.0, 40.0, 45.0, 7.0), "Geldig t/m {Geldig tot}", 11.0, true, INK, Left),
        code("Barcode", (50.0, 38.0, 31.0, 11.0), Symbology::Code128, "{Nummer}"),
    ];
    finish("Parkeerkaart", p, &["Naam", "Kenteken", "Geldig tot", "Nummer"])
}

// A plain staff card for the public edition. The private edition has its own
// `Personeelspas` (the Ministry "Medewerker" card) in `private.rs` instead.
fn personnel() -> Project {
    let blue = Color::hex(0x24506E);
    let mut p = blank(false);
    p.front.elements = vec![
        rect("Kop", (0.0, 0.0, 85.6, 15.0), Fill::Gradient { from: blue, to: Color::hex(0x3E7CA6), angle: 60.0 }, 0.0),
        text("Titel", (5.0, 4.0, 60.0, 8.0), "PERSONEELSPAS", 13.0, true, Color::WHITE, Left),
        photo((6.0, 21.0, 24.0, 30.0), 1.5, false, None),
        text("Naam", (34.0, 21.0, 47.0, 8.0), "{Naam}", 15.0, true, INK, Left),
        text("Functie", (34.0, 29.5, 47.0, 5.5), "{Functie}", 10.0, false, SOFT, Left),
        text("Afdeling", (34.0, 35.0, 47.0, 5.5), "{Afdeling}", 10.0, false, SOFT, Left),
        text("Dienstnr.", (34.0, 44.0, 47.0, 5.0), "{Dienstnr.}", 10.0, true, INK, Left),
        code("Barcode", (6.0, 46.0, 24.0, 6.0), Symbology::Code128, "{Dienstnr.}"),
    ];
    finish("Personeelspas", p, &["Naam", "Functie", "Afdeling", "Dienstnr.", "Foto"])
}

// ------------------------------------------------------ Ministry of Cyber

// ------------------------------------------------------------- English

const ENGLISH: &[(&str, &str)] = &[
    ("Voornaam", "First name"),
    ("Achternaam", "Last name"),
    ("Naam", "Name"),
    ("Nummer", "Number"),
    ("Foto", "Photo"),
    ("Afdeling", "Department"),
    ("Functie", "Position"),
    ("Dienstnr.", "Staff no."),
    ("PERSONEELSPAS", "STAFF CARD"),
    ("Zone", "Zone"),
    ("Bedrijf", "Company"),
    ("Contactpersoon", "Contact"),
    ("Klas", "Class"),
    ("Leerlingnummer", "Student number"),
    ("Schooljaar", "School year"),
    ("Lidmaatschap", "Membership"),
    ("Lidnummer", "Member number"),
    ("Rol", "Role"),
    ("Kenteken", "Number plate"),
    ("Geldig tot", "Valid until"),
    ("Evenement", "Event"),
    ("Zone {Zone}", "Zone {Zone}"),
    ("UW ORGANISATIE", "YOUR ORGANISATION"),
    ("BEZOEKER", "VISITOR"),
    ("Bezoekt {Contactpersoon}", "Visiting {Contact}"),
    ("Naam van de school", "Name of the school"),
    ("Klas {Klas}", "Class {Class}"),
    ("Naam van de club", "Name of the club"),
    ("Lid {Lidnummer}", "Member {Member number}"),
    ("1 januari", "1 January"),
    ("P", "P"),
    ("Parkeerkaart", "Parking permit"),
    ("Geldig t/m {Geldig tot}", "Valid until {Valid until}"),
    ("Accent", "Accent"),
    ("Organisatie", "Organisation"),
    ("Barcode", "Barcode"),
    ("QR-code", "QR code"),
    ("Kop", "Header"),
    ("Zonevlak", "Zone block"),
    ("Titel", "Title"),
    ("Gastheer", "Host"),
    ("Datum", "Date"),
    ("Cirkel groot", "Large circle"),
    ("Cirkel klein", "Small circle"),
    ("School", "School"),
    ("Leerlingcode", "Student code"),
    ("Club", "Club"),
    ("Soort", "Type"),
    ("Zon", "Sun"),
    ("Rolvlak", "Role block"),
    ("P-vlak", "P block"),
    ("Houder", "Holder"),
    ("Geldig", "Valid"),
];

fn english_find(key: &str) -> Option<&'static str> {
    ENGLISH.iter().find(|e| e.0 == key).map(|e| e.1).or_else(|| private_english(key))
}

fn private_english(_key: &str) -> Option<&'static str> {
    None
}

fn translate(p: &mut Project, missing: &mut dyn FnMut(&str)) {
    let mut whole = |s: &mut String| {
        if let Some(en) = s.strip_prefix("Label ").and_then(english_find) {
            *s = format!("Label {en}");
            return;
        }
        if let Some(n) = s.strip_prefix("Golf ") {
            *s = format!("Wave {n}");
            return;
        }
        // Built-in fields such as `{_date}`.
        if s.starts_with("{_") {
            return;
        }
        // A lone placeholder, possibly with filters.
        if let Some((name, rest)) = s.strip_prefix('{').and_then(|b| Some(b.split_at(b.find(['|', '}'])?)))
            && rest.find('}') == Some(rest.len() - 1)
            && let Some(en) = english_find(name)
        {
            *s = format!("{{{en}{rest}");
            return;
        }
        match english_find(s) {
            Some(en) => *s = en.into(),
            // Captions in capitals are the same in both languages.
            None if s.chars().all(|c| !c.is_lowercase()) => {}
            None => missing(s),
        }
    };
    p.fields.iter_mut().for_each(&mut whole);
    p.random = std::mem::take(&mut p.random)
        .into_iter()
        .map(|(mut f, pattern)| {
            whole(&mut f);
            (f, pattern)
        })
        .collect();
    for e in std::iter::once(&mut p.front).chain(p.back.as_mut()).flat_map(|s| &mut s.elements) {
        whole(&mut e.name);
        match &mut e.kind {
            Kind::Text(t) => whole(&mut t.text),
            Kind::Barcode(b) => whole(&mut b.text),
            Kind::Image(Image { source: ImageSource::Field(f), .. }) => whole(f),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_template_has_english() {
        for t in super::TEMPLATES {
            let mut p = (t.build)();
            let mut missing = vec![];
            super::translate(&mut p, &mut |s| missing.push(s.to_string()));
            assert!(missing.is_empty(), "{}: {missing:?}", t.nl);
            assert_eq!(p.missing_fields(), Vec::<String>::new(), "{}", t.nl);
        }
    }
}
