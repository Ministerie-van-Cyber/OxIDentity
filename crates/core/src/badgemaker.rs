//! Best-effort import of BadgeMaker files (.bm, .bc, .xml, .zip, .cci).
//!
//! The vendor does not publish these formats, so nothing here relies on a
//! fixed schema. A file is unpacked (zip, gzip, OLE compound file), turned into
//! generic trees (XML or INI), and everything that has a position and a
//! recognisable type becomes a card element. Whatever could not be converted is
//! reported instead of silently dropped.

use crate::{
    Barcode, CR80_MM, Color, Element, Error, Fill, Fit, HAlign, Image, ImageSource, Kind, Project, Record, Result,
    Shape, Side, Symbology, Text, assets, data::decode_text, file::read_zip,
};
use base64::Engine;
use oxidentity_lang::{l, tr};
use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::Path;

pub const EXTENSIONS: &[&str] = &["bm", "bc", "enc", "cci", "xml", "zip"];
const MAX_NODES: usize = 200_000;
const MAX_ELEMENTS: usize = 2_000;

pub struct Import {
    pub project: Project,
    /// Plain-language notes about what was and was not converted.
    pub report: Vec<String>,
}

#[derive(Default)]
struct Parts {
    trees: Vec<(String, Node)>,
    images: Vec<(String, Vec<u8>)>,
    /// Container description per file, for `inspect`.
    log: Vec<String>,
    access: bool,
    encrypted: bool,
    sqlite: bool,
}

#[derive(Debug, Default)]
struct Node {
    name: String,
    props: Vec<(String, String)>,
    children: Vec<Node>,
}

pub fn import(path: &Path) -> Result<Import> {
    let mut parts = Parts::default();
    for (name, bytes) in with_siblings(path)? {
        unpack(&name, bytes, 0, &mut parts);
    }
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    build(parts, name)
}

/// Structure of a file without its contents, safe to share for support.
pub fn inspect(path: &Path) -> Result<String> {
    let mut parts = Parts::default();
    for (name, bytes) in with_siblings(path)? {
        unpack(&name, bytes, 0, &mut parts);
    }
    let mut out = parts.log.join("\n");
    for (name, t) in &parts.trees {
        out.push_str(&format!("\n\n== {name}\n"));
        let mut seen = BTreeMap::new();
        outline(t, &mut String::new(), &mut seen);
        for (path, (n, props)) in seen {
            out.push_str(&format!("{path} x{n} [{}]\n", props.into_iter().collect::<Vec<_>>().join(", ")));
        }
    }
    Ok(out)
}

fn outline(n: &Node, path: &mut String, seen: &mut BTreeMap<String, (usize, std::collections::BTreeSet<String>)>) {
    let len = path.len();
    path.push('/');
    path.push_str(&n.name);
    let e = seen.entry(path.clone()).or_default();
    e.0 += 1;
    e.1.extend(n.props.iter().map(|(k, _)| k.clone()));
    for c in &n.children {
        outline(c, path, seen);
    }
    path.truncate(len);
}

/// A .BM project keeps its layout and encoding in files of the same name.
fn with_siblings(path: &Path) -> Result<Vec<(String, Vec<u8>)>> {
    let label = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut out = vec![(label(path), std::fs::read(path)?)];
    let is_bm = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("bm"));
    if let (true, Some(dir), Some(stem)) = (is_bm, path.parent(), path.file_stem()) {
        let dir = if dir.as_os_str().is_empty() { Path::new(".") } else { dir };
        for e in std::fs::read_dir(dir)?.flatten() {
            let p = e.path();
            let ext = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            if p.file_stem().is_some_and(|s| s.eq_ignore_ascii_case(stem)) && matches!(ext.as_str(), "bc" | "enc") {
                out.push((label(&p), std::fs::read(&p)?));
            }
        }
    }
    Ok(out)
}

fn image_kind(b: &[u8]) -> bool {
    b.starts_with(b"\x89PNG\r\n")
        || b.starts_with(&[0xFF, 0xD8, 0xFF])
        || b.starts_with(b"GIF8")
        || (b.starts_with(b"BM") && b.len() > 54 && b[6..10] == [0; 4] && b[14..18] == [40, 0, 0, 0])
        || b.starts_with(b"II*\0")
}

fn unpack(name: &str, bytes: Vec<u8>, depth: usize, out: &mut Parts) {
    let mut log = |s: &str| out.log.push(format!("{}{name}: {s} ({} bytes)", "  ".repeat(depth), bytes.len()));
    if bytes.is_empty() {
        return log(l("leeg", "empty"));
    }
    if image_kind(&bytes) {
        log(l("afbeelding", "picture"));
        out.images.push((name.to_string(), bytes));
        return;
    }
    if depth < 4 && bytes.starts_with(b"PK\x03\x04") {
        log("zip");
        let mut files = vec![];
        if let Err(e) = read_zip(&bytes, |n, d| files.push((n, d))) {
            // Encrypted zips end up here as well.
            out.encrypted = true;
            out.log.push(format!("  {e}"));
        }
        for (n, d) in files {
            unpack(&n, d, depth + 1, out);
        }
        return;
    }
    if depth < 4 && bytes.starts_with(&[0x1F, 0x8B]) {
        log("gzip");
        let mut d = vec![];
        if flate2::read::GzDecoder::new(&bytes[..]).take(200 << 20).read_to_end(&mut d).is_ok() {
            unpack(name, d, depth + 1, out);
        }
        return;
    }
    if depth < 4 && bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        log("OLE-container");
        if let Ok(mut c) = cfb::CompoundFile::open(Cursor::new(&bytes)) {
            let streams: Vec<_> = c.walk().filter(|e| e.is_stream()).map(|e| e.path().to_path_buf()).collect();
            for s in streams {
                let mut d = vec![];
                if c.open_stream(&s).is_ok_and(|st| st.take(200 << 20).read_to_end(&mut d).is_ok()) {
                    unpack(&s.to_string_lossy(), d, depth + 1, out);
                }
            }
        }
        return;
    }
    let head = &bytes[..bytes.len().min(32)];
    if head.windows(12).any(|w| w == b"Standard Jet" || w == b"Standard ACE") {
        out.access = true;
        return log("Microsoft Access-database");
    }
    if bytes.starts_with(b"SQLite format 3") {
        out.sqlite = true;
        return log("SQLite-database");
    }
    let utf16 = bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]);
    if utf16 || !bytes.contains(&0) {
        let text = decode_text(&bytes);
        let t = text.trim_start_matches('\u{feff}').trim_start();
        if t.starts_with('<') {
            match roxmltree::Document::parse(t) {
                Ok(d) => {
                    log("XML");
                    let mut budget = MAX_NODES;
                    out.trees.push((name.to_string(), from_xml(d.root_element(), &mut budget, 0)));
                }
                Err(e) => log(&tr!("onleesbare XML, {e}", "unreadable XML, {e}")),
            }
            return;
        }
        if let Some(n) = from_ini(t) {
            log(l("INI-tekst", "INI text"));
            out.trees.push((name.to_string(), n));
            return;
        }
    }
    let e = entropy(&bytes);
    let pictures = carve(&bytes);
    log(&tr!(
        "onbekend binair, entropie {e:.2}, {} afbeelding(en) gevonden",
        "unknown binary, entropy {e:.2}, {} picture(s) found",
        pictures.len()
    ));
    if pictures.is_empty() && e > 7.9 {
        out.encrypted = true;
    }
    for (i, p) in pictures.into_iter().enumerate() {
        out.images.push((format!("{name}#{i}"), p));
    }
}

fn entropy(b: &[u8]) -> f32 {
    let mut n = [0usize; 256];
    b.iter().for_each(|x| n[*x as usize] += 1);
    let t = b.len() as f32;
    n.iter().filter(|c| **c > 0).map(|c| *c as f32 / t).map(|p| -p * p.log2()).sum()
}

/// PNG and JPEG pictures stored inside an unknown binary file.
fn carve(b: &[u8]) -> Vec<Vec<u8>> {
    let find = |from: usize, pat: &[u8]| b[from..].windows(pat.len()).position(|w| w == pat).map(|i| from + i);
    let mut out = vec![];
    let mut i = 0;
    while i + 8 < b.len() && out.len() < 50 {
        let end = if b[i..].starts_with(b"\x89PNG\r\n\x1a\n") {
            find(i, b"IEND").map(|e| (e + 8).min(b.len()))
        } else if b[i..].starts_with(&[0xFF, 0xD8, 0xFF]) {
            find(i, &[0xFF, 0xD9]).map(|e| e + 2)
        } else {
            None
        };
        match end {
            Some(e) if assets::decode(&b[i..e]).is_ok() => {
                out.push(b[i..e].to_vec());
                i = e;
            }
            _ => i += 1,
        }
    }
    out
}

fn from_xml(n: roxmltree::Node, budget: &mut usize, depth: usize) -> Node {
    let mut out = Node { name: n.tag_name().name().to_string(), ..Default::default() };
    out.props.extend(n.attributes().map(|a| (a.name().to_string(), a.value().to_string())));
    for c in n.children().filter(|c| c.is_element()) {
        if *budget == 0 || depth > 60 {
            break;
        }
        *budget -= 1;
        let leaf = !c.children().any(|x| x.is_element()) && c.attributes().len() == 0;
        if leaf {
            let text: String = c.children().filter_map(|t| t.text()).collect();
            out.props.push((c.tag_name().name().to_string(), text.trim().to_string()));
        } else {
            out.children.push(from_xml(c, budget, depth + 1));
        }
    }
    let own: String = n.children().filter(|c| c.is_text()).filter_map(|c| c.text()).collect();
    if !own.trim().is_empty() {
        out.props.push(("Value".into(), own.trim().to_string()));
    }
    out
}

fn from_ini(t: &str) -> Option<Node> {
    let mut root = Node { name: "ini".into(), ..Default::default() };
    for l in t.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with(';')) {
        if let Some(s) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            root.children.push(Node { name: s.to_string(), ..Default::default() });
        } else {
            let (k, v) = l.split_once('=')?;
            root.children.last_mut()?.props.push((k.trim().into(), v.trim().into()));
        }
    }
    (!root.children.is_empty()).then_some(root)
}

// ---------------------------------------------------------------- mapping

fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Properties of a node including nested ones such as `<Font><Size>`.
struct Props(BTreeMap<String, String>);

impl Props {
    fn of(n: &Node) -> Props {
        let mut m = BTreeMap::new();
        for (k, v) in &n.props {
            m.entry(norm(k)).or_insert_with(|| v.clone());
        }
        for c in &n.children {
            for (k, v) in &c.props {
                let joined = norm(&c.name) + &norm(k);
                m.entry(joined).or_insert_with(|| v.clone());
                // Only geometry holders lend their short names, otherwise a
                // font's `Size` would look like the element's size.
                if matches!(norm(&c.name).as_str(), "position" | "location" | "bounds" | "rect" | "geometry" | "size") {
                    m.entry(norm(k)).or_insert_with(|| v.clone());
                }
            }
        }
        Props(m)
    }
    fn get(&self, keys: &[&str]) -> Option<&str> {
        keys.iter().find_map(|k| self.0.get(*k)).map(String::as_str).filter(|s| !s.is_empty())
    }
    fn num(&self, keys: &[&str]) -> Option<f32> {
        self.get(keys).and_then(number)
    }
    fn flag(&self, keys: &[&str]) -> bool {
        self.get(keys)
            .is_some_and(|v| matches!(norm(v).as_str(), "true" | "1" | "yes" | "bold" | "italic" | "semibold"))
    }
    fn list(&self, keys: &[&str], n: usize) -> Option<Vec<f32>> {
        let v: Vec<f32> = self.get(keys)?.split([',', ';', ' ']).filter_map(number).collect();
        (v.len() == n).then_some(v)
    }
    fn rect(&self) -> Option<[f32; 4]> {
        if let Some(v) = self.list(&["bounds", "rect", "rectangle"], 4) {
            return Some([v[0], v[1], v[2], v[3]]);
        }
        let pos = self.list(&["position", "location"], 2);
        let size = self.list(&["size"], 2);
        let x = self.num(&["x", "left", "posx", "positionx", "xpos", "canvasleft"]).or(pos.as_ref().map(|p| p[0]))?;
        let y = self.num(&["y", "top", "posy", "positiony", "ypos", "canvastop"]).or(pos.map(|p| p[1]))?;
        let w = self
            .num(&["width", "w", "sizex", "actualwidth"])
            .or(size.as_ref().map(|s| s[0]))
            .or_else(|| Some(self.num(&["right", "x2"])? - x))?;
        let h = self
            .num(&["height", "h", "sizey", "actualheight"])
            .or(size.map(|s| s[1]))
            .or_else(|| Some(self.num(&["bottom", "y2"])? - y))?;
        (w >= 0.0 && h >= 0.0 && w + h > 0.0).then_some([x, y, w, h])
    }
}

fn number(s: &str) -> Option<f32> {
    let s = s.trim();
    let end = s.find(|c: char| !(c.is_ascii_digit() || "+-.,eE".contains(c))).unwrap_or(s.len());
    s[..end].replace(',', ".").parse::<f32>().ok().filter(|v| v.is_finite())
}

fn parse_color(s: &str) -> Option<Color> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix('#') {
        let v = u32::from_str_radix(h, 16).ok()?;
        return match h.len() {
            6 => Some(Color::hex(v)),
            8 => Some(Color([(v >> 16) as u8, (v >> 8) as u8, v as u8, (v >> 24) as u8])),
            _ => None,
        };
    }
    let parts: Vec<u8> = s.split([',', ';']).filter_map(|p| p.trim().parse().ok()).collect();
    match parts[..] {
        [r, g, b] => return Some(Color::rgb(r, g, b)),
        [a, r, g, b] => return Some(Color([r, g, b, a])),
        _ => {}
    }
    // .NET stores colours as a signed ARGB integer.
    if let Ok(v) = s.parse::<i64>() {
        return Some(Color::hex(v as u32 & 0xFF_FFFF));
    }
    Some(match norm(s).as_str() {
        "black" => Color::BLACK,
        "white" => Color::WHITE,
        "red" => Color::hex(0xFF0000),
        "green" => Color::hex(0x008000),
        "blue" => Color::hex(0x0000FF),
        "yellow" => Color::hex(0xFFFF00),
        "gray" | "grey" => Color::hex(0x808080),
        "transparent" => Color([255, 255, 255, 0]),
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum What {
    Text,
    Image,
    Barcode,
    Ellipse,
    Rect,
}

fn classify(n: &Node, p: &Props) -> Option<What> {
    let ty = p.get(&["type", "elementtype", "kind", "class", "objecttype"]).unwrap_or("");
    let has = |hay: &str, l: &[&str]| l.iter().any(|x| hay.contains(x));
    [norm(ty), norm(&n.name)].iter().find_map(|h| {
        Some(if has(h, &["barcode", "qr", "datamatrix", "pdf417", "code128", "code39", "ean13"]) {
            What::Barcode
        } else if has(h, &["text", "label"]) {
            What::Text
        } else if has(h, &["image", "picture", "photo", "logo", "foto", "signature", "bitmap"]) {
            What::Image
        } else if has(h, &["ellipse", "circle", "oval"]) {
            What::Ellipse
        } else if has(h, &["rect", "shape", "line", "box", "square"]) {
            What::Rect
        } else {
            return None;
        })
    })
}

struct Found<'a> {
    node: &'a Node,
    props: Props,
    rect: [f32; 4],
    what: What,
    back: bool,
}

#[derive(Default)]
struct Scan<'a> {
    found: Vec<Found<'a>>,
    card: Option<(f32, f32)>,
    unknown: BTreeMap<String, usize>,
}

fn scan<'a>(n: &'a Node, back: bool, out: &mut Scan<'a>) {
    let props = Props::of(n);
    let name = norm(&n.name);
    let side = props.get(&["side", "cardside"]).map(norm).unwrap_or_default();
    let back = !name.contains("front")
        && !side.contains("front")
        && (back
            || ["backside", "back", "rear", "achterkant", "reverse"].iter().any(|b| name == *b || side == *b)
            || name.starts_with("backside")
            || name.starts_with("cardback"));
    let holder = ["card", "layout", "page", "document", "design", "template", "badge", "side", "front", "back"]
        .iter()
        .any(|k| name.contains(k));
    if holder && out.card.is_none() {
        let w = props.num(&["cardwidth", "width", "pagewidth"]).or(props.list(&["size", "cardsize"], 2).map(|s| s[0]));
        let h =
            props.num(&["cardheight", "height", "pageheight"]).or(props.list(&["size", "cardsize"], 2).map(|s| s[1]));
        out.card = w.zip(h).filter(|(w, h)| *w > 0.0 && *h > 0.0);
    }
    let before = out.found.len();
    for c in &n.children {
        scan(c, back, out);
    }
    // A node around other elements is a group or the card itself.
    if out.found.len() == before
        && out.found.len() < MAX_ELEMENTS
        && let Some(rect) = props.rect()
    {
        match classify(n, &props) {
            Some(what) => out.found.push(Found { node: n, props, rect, what, back }),
            None if !holder
                && !matches!(name.as_str(), "position" | "location" | "bounds" | "rect" | "geometry" | "size") =>
            {
                *out.unknown.entry(n.name.clone()).or_default() += 1
            }
            None => {}
        }
    }
}

fn base64_image(s: &str) -> Option<Vec<u8>> {
    if s.len() < 64 {
        return None;
    }
    let s = s.split_once("base64,").map_or(s, |x| x.1);
    let clean: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let b = base64::engine::general_purpose::STANDARD.decode(clean).ok()?;
    image_kind(&b).then_some(b)
}

fn field_ref(p: &Props) -> Option<String> {
    let f =
        p.get(&["field", "fieldname", "datafield", "databasefield", "column", "columnname", "binding", "variable"])?;
    let f: String = f.chars().filter(|c| !"{}[]<>|".contains(*c)).collect();
    let f = f.trim().trim_start_matches('_').to_string();
    (!f.is_empty()).then_some(f)
}

/// Text with `[Field]` or `<<Field>>` references in OxIDentity notation.
fn convert_text(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        let hit = [("<<", ">>"), ("[", "]")].iter().find_map(|(a, b)| {
            let body = rest.strip_prefix(a)?;
            let end = body.find(b)?;
            let name = body[..end].trim();
            let ok = !name.is_empty() && name.len() < 64 && !name.contains(['[', '<', '{', '}', '|', '\n']);
            ok.then(|| (name.to_string(), &body[end + b.len()..]))
        });
        if let Some((name, r)) = hit {
            out.push_str(&format!("{{{name}}}"));
            rest = r;
        } else {
            match c {
                '{' => out.push_str("{{"),
                '}' => out.push_str("}}"),
                c => out.push(c),
            }
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

fn build(mut parts: Parts, name: String) -> Result<Import> {
    let mut report = vec![];
    let mut project = Project { name, ..Default::default() };
    let trees = std::mem::take(&mut parts.trees);

    let mut s = Scan::default();
    for (_, t) in &trees {
        scan(t, false, &mut s);
    }

    let extent =
        s.found.iter().fold((1.0f32, 1.0f32), |m, f| (m.0.max(f.rect[0] + f.rect[2]), m.1.max(f.rect[1] + f.rect[3])));
    let (cw, ch) = s.card.unwrap_or(extent);
    let ratio = cw.max(ch) / cw.min(ch);
    let cr80 = CR80_MM.0 / CR80_MM.1;
    // Units are unknown (mm, 1/100 mm, pixels...), but almost every badge is
    // CR80, so the card size itself gives the scale.
    let mm = if s.card.is_some() && (ratio / cr80 - 1.0).abs() > 0.08 && (40.0..=300.0).contains(&cw.max(ch)) {
        1.0
    } else {
        CR80_MM.0 / cw.max(ch)
    };
    let cr80_like = (ratio / cr80 - 1.0).abs() <= 0.08 || s.card.is_none();
    project.size_mm = match (cr80_like, cw >= ch) {
        (true, true) => CR80_MM,
        (true, false) => (CR80_MM.1, CR80_MM.0),
        _ => (cw * mm, ch * mm),
    };
    if !s.found.is_empty() && s.card.is_none() {
        report.push(
            l(
                "Kaartformaat niet gevonden; posities zijn geschat. Controleer de indeling.",
                "Card size not found; positions are estimated. Check the layout.",
            )
            .into(),
        );
    }

    let mut used = vec![false; parts.images.len()];
    let mut back = Side::default();
    for (i, f) in s.found.iter().enumerate() {
        let [x, y, w, h] = f.rect.map(|v| v * mm);
        let p = &f.props;
        let kind = match f.what {
            What::Text => {
                let raw = p.get(&["text", "caption", "content", "value", "textvalue", "string"]);
                let text = match (field_ref(p), raw) {
                    (Some(fd), _) => format!("{{{fd}}}"),
                    (None, Some(t)) => convert_text(t),
                    (None, None) => String::new(),
                };
                let align = p.get(&["alignment", "textalignment", "align", "horizontalalignment", "textalign"]);
                let style = p.get(&["fontstyle", "style"]).map(norm).unwrap_or_default();
                Kind::Text(Text {
                    text,
                    font: p
                        .get(&["fontfamily", "fontname", "font", "fontface", "fontfontfamily", "typeface"])
                        .map(|f| f.split([',', ';']).next().unwrap().trim().to_string())
                        .unwrap_or_else(|| crate::DEFAULT_FONT.into()),
                    size_pt: p.num(&["fontsize", "fontheight", "pointsize"]).filter(|v| *v > 0.0).unwrap_or(10.0),
                    bold: p.flag(&["bold", "fontbold", "isbold", "fontweight"]) || style.contains("bold"),
                    italic: p.flag(&["italic", "fontitalic", "isitalic", "fontstyle"]) || style.contains("italic"),
                    color: p
                        .get(&["forecolor", "textcolor", "fontcolor", "color", "foreground", "colour"])
                        .and_then(parse_color)
                        .unwrap_or(Color::BLACK),
                    align: match align.map(norm).as_deref() {
                        Some("center" | "centre" | "middle") => HAlign::Center,
                        Some("right" | "far") => HAlign::Right,
                        _ => HAlign::Left,
                    },
                    ..Default::default()
                })
            }
            What::Barcode => {
                let hint = norm(p.get(&["barcodetype", "symbology", "codetype", "format", "type"]).unwrap_or(""))
                    + &norm(&f.node.name);
                let symbology = [
                    ("qr", Symbology::Qr),
                    ("datamatrix", Symbology::DataMatrix),
                    ("aztec", Symbology::Aztec),
                    ("pdf417", Symbology::Pdf417),
                    ("128", Symbology::Code128),
                    ("39", Symbology::Code39),
                    ("93", Symbology::Code93),
                    ("ean13", Symbology::Ean13),
                    ("ean8", Symbology::Ean8),
                    ("upc", Symbology::UpcA),
                    ("2of5", Symbology::Itf),
                    ("itf", Symbology::Itf),
                    ("codabar", Symbology::Codabar),
                ]
                .iter()
                .find(|(k, _)| hint.contains(k))
                .map(|x| x.1);
                if symbology.is_none() {
                    report.push(tr!(
                        "Barcode {}: soort onbekend, Code 128 gekozen.",
                        "Barcode {}: unknown type, using Code 128.",
                        i + 1
                    ));
                }
                let text = field_ref(p)
                    .map(|f| format!("{{{f}}}"))
                    .unwrap_or_else(|| convert_text(p.get(&["text", "value", "data", "content"]).unwrap_or("")));
                Kind::Barcode(Barcode {
                    symbology: symbology.unwrap_or(Symbology::Code128),
                    text,
                    ..Default::default()
                })
            }
            What::Image => {
                let embedded = p.0.values().find_map(|v| base64_image(v));
                let named = p.0.values().find_map(|v| {
                    let b = v.rsplit(['/', '\\']).next()?.to_lowercase();
                    let hit = |n: &str| n.rsplit(['/', '\\']).next().unwrap().to_lowercase() == b;
                    if b.is_empty() { None } else { parts.images.iter().position(|(n, _)| hit(n)) }
                });
                let bytes = embedded.or_else(|| {
                    named.map(|i| {
                        used[i] = true;
                        parts.images[i].1.clone()
                    })
                });
                let source = match (bytes.and_then(|b| project.assets.add_image(&b).ok()), field_ref(p)) {
                    (Some(id), _) => ImageSource::Asset(id),
                    (None, Some(f)) => ImageSource::Field(f),
                    (None, None) => {
                        report.push(tr!(
                            "Afbeelding {}: bron niet gevonden, gekoppeld aan veld \"Foto\".",
                            "Picture {}: source not found, linked to field \"Photo\".",
                            i + 1
                        ));
                        ImageSource::Field(l("Foto", "Photo").into())
                    }
                };
                Kind::Image(Image { source, fit: Fit::Contain, ..Default::default() })
            }
            What::Ellipse | What::Rect => {
                let get = |k: &[&str]| p.get(k).and_then(parse_color);
                let stroke = get(&["bordercolor", "linecolor", "stroke", "strokecolor"]);
                Kind::Shape(Shape {
                    ellipse: f.what == What::Ellipse,
                    fill: get(&["fillcolor", "fill", "backgroundcolor", "background", "backcolor", "color"])
                        .map(Fill::Solid),
                    stroke: stroke.unwrap_or(Color::BLACK),
                    stroke_mm: match p.num(&[
                        "borderwidth",
                        "linewidth",
                        "strokethickness",
                        "thickness",
                        "borderthickness",
                    ]) {
                        Some(v) => v * mm,
                        None if stroke.is_some() => 0.3,
                        None => 0.0,
                    },
                    radius: p.num(&["cornerradius", "radius"]).unwrap_or(0.0) * mm,
                })
            }
        };
        let label = p.get(&["name", "id", "title"]).unwrap_or(&f.node.name).chars().take(60).collect::<String>();
        let mut e = Element::new(&label, (x, y, w.max(0.2), h.max(0.2)), kind);
        e.id = i as u64 + 1;
        e.rotation = p.num(&["rotation", "angle", "rotationangle", "rotate"]).unwrap_or(0.0);
        if f.back { back.elements.push(e) } else { project.front.elements.push(e) }
    }
    if !back.elements.is_empty() {
        project.back = Some(back);
    }
    for (n, c) in &s.unknown {
        report.push(tr!(
            "{c}x onderdeel \"{n}\" niet herkend en overgeslagen.",
            "{c}x element \"{n}\" not recognised and skipped."
        ));
    }

    let rows = trees.iter().filter_map(|(_, t)| best_table(t)).max_by_key(|r| r.len()).unwrap_or_default();
    // Records next to a design are only trusted when they are clearly a list.
    if s.found.is_empty() || rows.len() > 1 {
        for r in rows {
            let mut rec = Record::new();
            for (k, v) in &r.props {
                let k: String = k.chars().filter(|c| !"{}|".contains(*c)).collect();
                let k = k.trim_start_matches('_').to_string();
                if k.is_empty() {
                    continue;
                }
                if !project.fields.contains(&k) {
                    project.fields.push(k.clone());
                }
                let v = match base64_image(v) {
                    Some(b) => project.assets.add_image(&b).unwrap_or_default(),
                    None if assets::Assets::is_id(v) => String::new(),
                    None => v.clone(),
                };
                rec.insert(k, v);
            }
            project.records.push(rec);
        }
        if !project.records.is_empty() {
            report.push(tr!("{} personen/records ingelezen.", "{} people/records imported.", project.records.len()));
        }
    }

    let spare: Vec<_> = parts.images.iter().zip(&used).filter(|(_, u)| !**u).map(|(i, _)| i).collect();
    if s.found.is_empty() && project.records.is_empty() {
        let best = spare.iter().filter_map(|(_, b)| assets::decode(b).ok().map(|(i, _)| (i.width() * i.height(), b)));
        let Some((_, b)) = best.max_by_key(|x| x.0) else {
            return Err(Error::msg(if parts.access {
                l(
                    "Dit is een Access-database. Exporteer de tabel in Access of BadgeMaker naar Excel of CSV en importeer die bij Gegevens.",
                    "This is an Access database. Export the table to Excel or CSV in Access or BadgeMaker and import it under Data.",
                )
            } else if parts.encrypted {
                l(
                    "Dit bestand is versleuteld. Sla het ontwerp in BadgeMaker op als onversleuteld XML-bestand of exporteer het als zip, en importeer dat.",
                    "This file is encrypted. Save the design in BadgeMaker as an unencrypted XML file or export it as a zip, and import that.",
                )
            } else if parts.sqlite {
                l(
                    "Dit is een SQLite-database zonder herkenbaar ontwerp. Exporteer het ontwerp in BadgeMaker als zip of XML.",
                    "This is an SQLite database without a recognisable design. Export the design in BadgeMaker as zip or XML.",
                )
            } else {
                l(
                    "In dit bestand is geen ontwerp herkend. Exporteer het in BadgeMaker als zip of als onversleuteld XML-bestand.",
                    "No design was recognised in this file. Export it in BadgeMaker as a zip or an unencrypted XML file.",
                )
            }));
        };
        let id = project.assets.add_image(b)?;
        let (w, h) = project.size_mm;
        let mut e = Element::new(
            l("Achtergrond", "Background"),
            (0.0, 0.0, w, h),
            Kind::Image(Image { source: ImageSource::Asset(id), fit: Fit::Contain, ..Default::default() }),
        );
        e.id = 1;
        e.locked = true;
        project.front.elements.push(e);
        report.push(
            l(
                "Alleen een afbeelding gevonden. Die staat nu als achtergrond; zet de velden er zelf op.",
                "Only a picture was found. It is now the background; add the fields yourself.",
            )
            .into(),
        );
    } else if !spare.is_empty() {
        report.push(tr!("{} losse afbeelding(en) niet gebruikt.", "{} separate picture(s) not used.", spare.len()));
    }
    if parts.access {
        report.push(
            l(
                "Er zit een Access-database bij; importeer die gegevens via Excel of CSV.",
                "An Access database is included; import that data through Excel or CSV.",
            )
            .into(),
        );
    }
    if parts.encrypted {
        report.push(
            l(
                "Een deel van het bestand is versleuteld en is overgeslagen.",
                "Part of the file is encrypted and was skipped.",
            )
            .into(),
        );
    }
    let n: usize = project.sides().map(|s| s.elements.len()).sum();
    report.insert(0, tr!("{n} onderdelen overgenomen.", "{n} elements imported."));
    let missing = project.missing_fields();
    project.fields.extend(missing);
    project.sanitize();
    Ok(Import { project, report })
}

/// Longest run of same-named children that look like rows of a table.
fn best_table(n: &Node) -> Option<Vec<&Node>> {
    let mut groups: BTreeMap<&str, Vec<&Node>> = BTreeMap::new();
    for c in &n.children {
        if c.children.is_empty() && c.props.len() >= 2 && Props::of(c).rect().is_none() {
            groups.entry(&c.name).or_default().push(c);
        }
    }
    let own = groups.into_values().max_by_key(Vec::len);
    n.children.iter().filter_map(best_table).chain(own).max_by_key(Vec::len)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny_png() -> Vec<u8> {
        let mut c = Cursor::new(vec![]);
        image::RgbImage::from_pixel(8, 8, image::Rgb([200, 10, 10])).write_to(&mut c, image::ImageFormat::Png).unwrap();
        c.into_inner()
    }

    fn run(name: &str, b: Vec<u8>) -> Result<Import> {
        let mut p = Parts::default();
        unpack(name, b, 0, &mut p);
        build(p, "x".into())
    }

    // Synthetic layouts: they exercise the heuristics, not a real vendor file.
    const XML: &str = r##"<CardDesign Width="1011" Height="638"><Front>
        <TextElement Name="T" X="101.1" Y="63.8" Width="505.5" Height="63.8" FontName="Arial" FontSize="12" Bold="true" ForeColor="#FF112233"><Field>Voornaam</Field></TextElement>
        <Element xsi:type="StaticText" xmlns:xsi="urn:x"><Position><X>10</X><Y>20</Y></Position><Size><Width>300</Width><Height>50</Height></Size><Text>Afd. [Afdeling]</Text></Element>
        <Picture X="0" Y="0" Width="100" Height="100" FileName="C:\img\Logo.png"/>
        <Hologram X="0" Y="0" Width="100" Height="100"/>
        </Front><Back><Barcode Type="Code39" X="0" Y="0" Width="400" Height="100" Text="123"/></Back></CardDesign>"##;

    #[test]
    fn zip_design() {
        let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
        use std::io::Write;
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("design.xml", o).unwrap();
        z.write_all(XML.as_bytes()).unwrap();
        z.start_file("images/logo.png", o).unwrap();
        z.write_all(&tiny_png()).unwrap();
        let i = run("a.zip", z.finish().unwrap().into_inner()).unwrap();
        let p = i.project;
        assert_eq!(p.size_mm, CR80_MM);
        assert_eq!(p.front.elements.len(), 3);
        let e = &p.front.elements[0];
        assert!((e.x - 8.56).abs() < 0.01 && (e.w - 42.8).abs() < 0.01);
        let Kind::Text(t) = &e.kind else { panic!() };
        assert_eq!((t.text.as_str(), t.bold, t.color), ("{Voornaam}", true, Color::hex(0x112233)));
        let Kind::Text(t) = &p.front.elements[1].kind else { panic!() };
        assert_eq!(t.text, "Afd. {Afdeling}");
        assert!(matches!(&p.front.elements[2].kind, Kind::Image(i) if matches!(i.source, ImageSource::Asset(_))));
        let Kind::Barcode(b) = &p.back.unwrap().elements[0].kind else { panic!() };
        assert_eq!(b.symbology, Symbology::Code39);
        assert_eq!(p.fields, ["Voornaam", "Afdeling"]);
        assert!(i.report.iter().any(|r| r.contains("Hologram")));
    }

    #[test]
    fn data_xml_with_photo() {
        let b64 = base64::engine::general_purpose::STANDARD.encode(tiny_png());
        let x = format!(
            "<Data><Person><Naam>A</Naam><Foto>{b64}</Foto></Person><Person><Naam>B</Naam><Foto/></Person></Data>"
        );
        let p = run("d.xml", x.into_bytes()).unwrap().project;
        assert_eq!(p.records.len(), 2);
        assert!(p.assets.get(&p.records[0]["Foto"]).is_some());
    }

    #[test]
    fn binary_files() {
        let mut b = b"BMPROJ\0\x01\x02".to_vec();
        b.extend(tiny_png());
        b.extend([0u8; 40]);
        assert_eq!(run("a.bm", b).unwrap().project.front.elements.len(), 1);
        let e = run("a.bm", b"\0\x01\0\0Standard Jet DB\0".to_vec()).err().unwrap();
        assert!(e.to_string().contains("Access"));
        assert!(run("a.bm", vec![]).is_err());
        assert!(run("a.xml", b"<a><b".to_vec()).is_err());
    }

    #[test]
    fn ini_project() {
        let t = "[Card]\nWidth=86\nHeight=54\n[Text1]\nLeft=10\nTop=10\nWidth=40\nHeight=6\nCaption=Hallo {x}\n";
        let p = run("a.bc", t.into()).unwrap().project;
        let Kind::Text(t) = &p.front.elements[0].kind else { panic!() };
        assert_eq!(t.text, "Hallo {{x}}");
    }
}
