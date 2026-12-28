use crate::assets::Assets;
use oxidentity_lang::l;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const FORMAT_VERSION: u32 = 3;
/// ISO/IEC 7810 ID-1, the ordinary "credit card" size.
pub const CR80_MM: (f32, f32) = (85.6, 53.98);
/// Largest card edge we accept; keeps untrusted files from asking for huge bitmaps.
pub const MAX_CARD_MM: f32 = 300.0;

pub type Record = BTreeMap<String, String>;

/// Field that receives the chip serial number once a card has been read.
pub const UID_FIELD: &str = "_uid";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color(pub [u8; 4]);

impl Color {
    pub const BLACK: Color = Color([0, 0, 0, 255]);
    pub const WHITE: Color = Color([255, 255, 255, 255]);
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Color([r, g, b, 255])
    }
    /// `0xRRGGBB`
    pub const fn hex(v: u32) -> Self {
        Self::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Fill {
    Solid(Color),
    /// Angle in degrees, 0 = left to right, 90 = top to bottom.
    Gradient {
        from: Color,
        to: Color,
        angle: f32,
    },
}

/// What is in one file: one or more kinds of card, each with its own design,
/// fields and people.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Bundle {
    pub name: String,
    /// Never empty in a file.
    pub cards: Vec<Project>,
}

impl From<Project> for Bundle {
    fn from(p: Project) -> Self {
        Bundle { name: p.name.clone(), cards: vec![p] }
    }
}

impl Bundle {
    /// See [`Project::without_data`].
    pub fn without_data(&self) -> Bundle {
        Bundle { name: self.name.clone(), cards: self.cards.iter().map(Project::without_data).collect() }
    }

    /// `wanted`, or with a number behind it when that name is taken.
    pub fn free_name<'a>(wanted: &str, taken: impl Iterator<Item = &'a str> + Clone) -> String {
        let mut name = wanted.to_string();
        let mut n = 2;
        while taken.clone().any(|t| t == name) {
            name = format!("{wanted} {n}");
            n += 1;
        }
        name
    }
}

/// One kind of card.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    pub version: u32,
    pub name: String,
    pub size_mm: (f32, f32),
    pub front: Side,
    pub back: Option<Side>,
    /// Column names, in display order.
    pub fields: Vec<String>,
    /// Columns that get a random number, with its pattern: `#` is a digit.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub random: BTreeMap<String, String>,
    pub records: Vec<Record>,
    pub chip: ChipProgram,
    /// Magnetic stripe track templates (ISO tracks 1, 2 and 3).
    pub mag: [String; 3],
    #[serde(skip)]
    pub assets: Assets,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            version: FORMAT_VERSION,
            name: String::new(),
            size_mm: CR80_MM,
            front: Side::default(),
            back: None,
            fields: vec![],
            random: BTreeMap::new(),
            records: vec![],
            chip: ChipProgram::default(),
            mag: Default::default(),
            assets: Assets::default(),
        }
    }
}

impl Project {
    pub fn sides(&self) -> impl Iterator<Item = &Side> {
        std::iter::once(&self.front).chain(self.back.as_ref())
    }

    /// Copy of the design that can be shared: no records, and no photos that
    /// were only used by those records.
    pub fn without_data(&self) -> Project {
        let mut p = self.clone();
        p.records.clear();
        p.drop_unused_assets();
        p
    }

    pub fn drop_unused_assets(&mut self) {
        let used = self.used_assets(&self.records);
        self.assets.retain(|id| used.contains(id));
    }

    /// Pictures needed for the design and for these records.
    pub(crate) fn used_assets(&self, records: &[Record]) -> std::collections::BTreeSet<String> {
        let mut used = std::collections::BTreeSet::new();
        for s in self.sides() {
            for e in &s.elements {
                if let Kind::Image(i) = &e.kind
                    && let ImageSource::Asset(id) = &i.source
                {
                    used.insert(id.clone());
                }
            }
        }
        for r in records {
            used.extend(r.values().filter(|v| Assets::is_id(v)).cloned());
        }
        used
    }

    /// Whether the varnish of any side carries a pattern.
    pub fn has_overlay(&self) -> bool {
        self.sides().any(Side::has_overlay)
    }

    pub fn next_id(&self) -> u64 {
        self.sides().flat_map(|s| &s.elements).map(|e| e.id).max().unwrap_or(0) + 1
    }

    /// All field names used in the design but missing from the data columns.
    pub fn missing_fields(&self) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        let mut add = |f: String| {
            if !f.starts_with('_') && !self.fields.contains(&f) && !out.contains(&f) {
                out.push(f)
            }
        };
        for e in self.sides().flat_map(|s| &s.elements) {
            match &e.kind {
                Kind::Text(t) => crate::fields::names(&t.text).into_iter().for_each(&mut add),
                Kind::Barcode(b) => crate::fields::names(&b.text).into_iter().for_each(&mut add),
                Kind::Image(i) => {
                    if let ImageSource::Field(f) = &i.source {
                        add(f.clone())
                    }
                }
                Kind::Shape(_) => {}
            }
        }
        for t in self.mag.iter().chain(self.chip.templates()) {
            crate::fields::names(t).into_iter().for_each(&mut add);
        }
        out
    }

    /// Clamp everything an untrusted or hand-edited file could set to nonsense.
    pub fn sanitize(&mut self) {
        fn fix(v: &mut f32, lo: f32, hi: f32, default: f32) {
            *v = if v.is_finite() { v.clamp(lo, hi) } else { default };
        }
        fix(&mut self.size_mm.0, 10.0, MAX_CARD_MM, CR80_MM.0);
        fix(&mut self.size_mm.1, 10.0, MAX_CARD_MM, CR80_MM.1);
        for s in std::iter::once(&mut self.front).chain(self.back.as_mut()) {
            for e in &mut s.elements {
                fix(&mut e.x, -MAX_CARD_MM, MAX_CARD_MM, 0.0);
                fix(&mut e.y, -MAX_CARD_MM, MAX_CARD_MM, 0.0);
                fix(&mut e.w, 0.1, MAX_CARD_MM, 10.0);
                fix(&mut e.h, 0.1, MAX_CARD_MM, 10.0);
                fix(&mut e.rotation, -360.0, 360.0, 0.0);
                fix(&mut e.opacity, 0.0, 1.0, 1.0);
                if let Kind::Text(t) = &mut e.kind {
                    fix(&mut t.size_pt, 1.0, 400.0, 10.0);
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Side {
    pub background: Fill,
    /// Bottom to top.
    pub elements: Vec<Element>,
    /// Elements in the overlay normally stay free of varnish and the rest of
    /// the card is covered. This turns it around.
    pub varnish_only_pattern: bool,
}

impl Default for Side {
    fn default() -> Self {
        Self { background: Fill::Solid(Color::WHITE), elements: vec![], varnish_only_pattern: false }
    }
}

impl Side {
    pub fn has_overlay(&self) -> bool {
        self.elements.iter().any(|e| e.overlay && !e.hidden)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Element {
    pub id: u64,
    pub name: String,
    /// Top-left corner and size of the unrotated box, in millimetres.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Clockwise degrees around the centre.
    pub rotation: f32,
    pub opacity: f32,
    pub locked: bool,
    pub hidden: bool,
    /// Print with the black resin (K) panel: pure black, no anti-aliasing.
    pub k_panel: bool,
    /// Part of the clear varnish on top of the card instead of the colour print.
    pub overlay: bool,
    pub condition: Option<Condition>,
    pub kind: Kind,
}

impl Default for Element {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            x: 5.0,
            y: 5.0,
            w: 30.0,
            h: 10.0,
            rotation: 0.0,
            opacity: 1.0,
            locked: false,
            hidden: false,
            k_panel: false,
            overlay: false,
            condition: None,
            kind: Kind::Shape(Shape::default()),
        }
    }
}

impl Element {
    pub fn new(name: &str, (x, y, w, h): (f32, f32, f32, f32), kind: Kind) -> Self {
        Element { name: name.into(), x, y, w, h, kind, ..Default::default() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Condition {
    pub field: String,
    pub op: CondOp,
    pub value: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CondOp {
    Equals,
    NotEquals,
    Empty,
    NotEmpty,
}

impl Condition {
    pub fn holds(&self, r: &Record) -> bool {
        let v = r.get(&self.field).map(|s| s.trim()).unwrap_or("");
        let same = v.to_lowercase() == self.value.trim().to_lowercase();
        match self.op {
            CondOp::Equals => same,
            CondOp::NotEquals => !same,
            CondOp::Empty => v.is_empty(),
            CondOp::NotEmpty => !v.is_empty(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Text(Text),
    Image(Image),
    Barcode(Barcode),
    Shape(Shape),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HAlign {
    Left,
    Center,
    Right,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VAlign {
    Top,
    Middle,
    Bottom,
}

pub const DEFAULT_FONT: &str = "Lato";
pub const MONO_FONT: &str = "JetBrains Mono";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Text {
    /// May contain `{Field}` placeholders.
    pub text: String,
    pub font: String,
    pub size_pt: f32,
    pub bold: bool,
    pub italic: bool,
    pub color: Color,
    pub align: HAlign,
    pub valign: VAlign,
    /// Shrink the font until the text fits its box.
    pub autofit: bool,
    pub wrap: bool,
}

impl Default for Text {
    fn default() -> Self {
        Self {
            text: l("Tekst", "Text").into(),
            font: DEFAULT_FONT.into(),
            size_pt: 12.0,
            bold: false,
            italic: false,
            color: Color::BLACK,
            align: HAlign::Left,
            valign: VAlign::Middle,
            autofit: true,
            wrap: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ImageSource {
    Asset(String),
    Field(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fit {
    /// Fill the box, cropping what sticks out.
    Cover,
    /// Show the whole picture.
    Contain,
    Stretch,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Image {
    pub source: ImageSource,
    pub fit: Fit,
    /// Corner radius in mm.
    pub radius: f32,
    pub ellipse: bool,
    /// Rounded top, straight bottom.
    pub arch: bool,
    pub grayscale: bool,
    pub stroke: Color,
    pub stroke_mm: f32,
}

impl Default for Image {
    fn default() -> Self {
        Self {
            source: ImageSource::Field(l("Foto", "Photo").into()),
            fit: Fit::Cover,
            radius: 0.0,
            ellipse: false,
            arch: false,
            grayscale: false,
            stroke: Color::BLACK,
            stroke_mm: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Symbology {
    Qr,
    DataMatrix,
    Aztec,
    Pdf417,
    Code128,
    Code39,
    Code93,
    Ean13,
    Ean8,
    UpcA,
    Itf,
    Codabar,
}

impl Symbology {
    pub const ALL: [(Symbology, &str); 12] = [
        (Symbology::Qr, "QR Code"),
        (Symbology::DataMatrix, "Data Matrix"),
        (Symbology::Aztec, "Aztec"),
        (Symbology::Pdf417, "PDF417"),
        (Symbology::Code128, "Code 128"),
        (Symbology::Code39, "Code 39"),
        (Symbology::Code93, "Code 93"),
        (Symbology::Ean13, "EAN-13"),
        (Symbology::Ean8, "EAN-8"),
        (Symbology::UpcA, "UPC-A"),
        (Symbology::Itf, "Interleaved 2 of 5"),
        (Symbology::Codabar, "Codabar"),
    ];
    pub fn label(self) -> &'static str {
        Self::ALL.iter().find(|(s, _)| *s == self).unwrap().1
    }
    pub fn is_2d(self) -> bool {
        matches!(self, Self::Qr | Self::DataMatrix | Self::Aztec | Self::Pdf417)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Barcode {
    pub symbology: Symbology,
    pub text: String,
    pub color: Color,
    pub background: Option<Color>,
    /// Human readable line below 1D codes.
    pub show_text: bool,
}

impl Default for Barcode {
    fn default() -> Self {
        Self {
            symbology: Symbology::Qr,
            text: l("{Nummer}", "{Number}").into(),
            color: Color::BLACK,
            background: Some(Color::WHITE),
            show_text: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shape {
    pub ellipse: bool,
    pub fill: Option<Fill>,
    pub stroke: Color,
    pub stroke_mm: f32,
    pub radius: f32,
}

impl Default for Shape {
    fn default() -> Self {
        Self {
            ellipse: false,
            fill: Some(Fill::Solid(Color::hex(0x1F6F78))),
            stroke: Color::BLACK,
            stroke_mm: 0.0,
            radius: 0.0,
        }
    }
}

/// What to write to the chip of every card.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ChipProgram {
    pub ndef: NdefTemplate,
    pub blocks: Vec<BlockWrite>,
}

impl ChipProgram {
    pub fn is_empty(&self) -> bool {
        self.ndef == NdefTemplate::None && self.blocks.is_empty()
    }
    pub fn templates(&self) -> impl Iterator<Item = &String> {
        let n = match &self.ndef {
            NdefTemplate::None => None,
            NdefTemplate::Url(s) | NdefTemplate::Text(s) => Some(s),
        };
        n.into_iter().chain(self.blocks.iter().map(|b| &b.data))
    }
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub enum NdefTemplate {
    #[default]
    None,
    Url(String),
    Text(String),
}

/// Raw 16-byte write to a MIFARE Classic data block.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BlockWrite {
    pub sector: u8,
    /// Block within the sector.
    pub block: u8,
    pub key_b: bool,
    /// 12 hex digits.
    pub key: String,
    pub data: String,
    /// `data` holds hex digits instead of text.
    pub hex: bool,
}

impl Default for BlockWrite {
    fn default() -> Self {
        Self {
            sector: 1,
            block: 0,
            key_b: false,
            key: "FFFFFFFFFFFF".into(),
            data: l("{Nummer}", "{Number}").into(),
            hex: false,
        }
    }
}
