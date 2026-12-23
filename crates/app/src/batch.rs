//! Turn records into printed cards, PDF files or pictures.

use oxidentity_core::{
    Project, Record,
    fields::{Ctx, expand},
    pdf::{Page, Writer},
    render::{Card, Pixmap, Renderer, dpi_scale, quarter_turns},
    sheet::A4,
};
use oxidentity_lang::{l, tr};
use oxidentity_print::{DriverSettings, Job, Overlay, profile::check_track};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sides {
    Both,
    Front,
    Back,
}

/// The design as it goes through the printer in one pass. A second pass for
/// the backs must not write the magnetic stripe again.
pub fn one_pass(p: &Project, sides: Sides) -> Project {
    let mut p = p.clone();
    match (sides, p.back.take()) {
        (Sides::Both, back) => p.back = back,
        (Sides::Back, Some(back)) => {
            p.front = back;
            p.mag = Default::default();
        }
        _ => {}
    }
    p
}

pub enum Target {
    CardPrinter {
        printer: String,
        settings: DriverSettings,
        mag: [String; 3],
    },
    /// Ordinary printer, several cards on an A4 sheet.
    SheetPrinter {
        printer: String,
        settings: DriverSettings,
    },
    PdfCards(PathBuf),
    PdfSheet(PathBuf),
    Png(PathBuf),
}

pub struct Batch<'a> {
    pub project: &'a Project,
    /// Record indices; empty prints the design once without data.
    pub rows: Vec<usize>,
    pub copies: usize,
    /// For printers that turn the card over the other way.
    pub rotate_back: bool,
}

const FILE_DPI: f32 = 300.0;

impl Batch<'_> {
    /// The cards in the order in which they are made.
    pub fn cards(&self) -> Vec<Option<usize>> {
        let rows: Vec<Option<usize>> =
            if self.rows.is_empty() { vec![None] } else { self.rows.iter().map(|r| Some(*r)).collect() };
        rows.into_iter().flat_map(|r| std::iter::repeat_n(r, self.copies.max(1))).collect()
    }

    fn card(&self, row: Option<usize>) -> Card<'_> {
        Card { record: row.and_then(|r| self.project.records.get(r)), number: row.unwrap_or(0) + 1, preview: false }
    }

    fn pages(&self, r: &mut Renderer, row: Option<usize>, dpi: f32) -> Vec<Page> {
        let p = self.project;
        p.sides()
            .enumerate()
            .map(|(i, s)| {
                let mut pix = r.side(p, s, self.card(row), dpi_scale(dpi));
                if i == 1 && self.rotate_back {
                    pix = quarter_turns(pix, 2);
                }
                Page { pix, w_mm: p.size_mm.0, h_mm: p.size_mm.1 }
            })
            .collect()
    }

    /// The varnish of one card, per side.
    pub fn overlays(&self, r: &mut Renderer, row: Option<usize>) -> Vec<Option<Pixmap>> {
        let p = self.project;
        p.sides()
            .enumerate()
            .map(|(i, s)| {
                let m = r.overlay(p, s, self.card(row), dpi_scale(FILE_DPI))?;
                Some(if i == 1 && self.rotate_back { quarter_turns(m, 2) } else { m })
            })
            .collect()
    }

    /// Everything that would go wrong, per card, before anything is printed.
    pub fn problems(&self, r: &Renderer, target: Option<&Target>) -> Vec<String> {
        let mut out = vec![];
        let mut rows = self.cards();
        rows.dedup();
        if self.project.has_overlay() {
            out.extend(match target {
                Some(Target::CardPrinter { printer, .. }) => match oxidentity_print::overlay(printer) {
                    Overlay::Direct => None,
                    Overlay::NeedsFolder => Some(l(
                        "Het lakpatroon kan nog niet naar deze printer; de map voor de driver moet eerst worden klaargezet.",
                        "The varnish pattern cannot go to this printer yet; the folder for the driver has to be made first.",
                    )),
                    Overlay::ByHand => Some(l(
                        "Het lakpatroon gaat bij deze printer niet vanzelf mee. Sla het op als BMP en kies dat bestand in de driver.",
                        "This printer does not get the varnish pattern by itself. Save it as BMP and choose that file in the driver.",
                    )),
                },
                _ => Some(l(
                    "Het lakpatroon staat alleen op kaarten uit een kaartprinter, niet in deze uitvoer.",
                    "The varnish pattern only appears on cards from a card printer, not in this output.",
                )),
            }
            .map(String::from));
        }
        for row in rows {
            let mut found = r.problems(self.project, self.card(row), FILE_DPI);
            if let Some(Target::CardPrinter { mag, .. }) = target {
                found.extend(self.mag(row, mag).err());
            }
            let n = row.map_or(l("Kaart", "Card").to_string(), |r| tr!("Kaart {}", "Card {}", r + 1));
            out.extend(found.into_iter().map(|f| format!("{n}: {f}")));
            if out.len() > 200 {
                break;
            }
        }
        out
    }

    fn mag(&self, row: Option<usize>, format: &[String; 3]) -> Result<Vec<String>, String> {
        let card = self.card(row);
        let ctx = Ctx { record: card.record, number: card.number, preview: false };
        let mut out = vec![];
        for (i, t) in self.project.mag.iter().enumerate().filter(|(_, t)| !t.is_empty()) {
            let data = expand(t, &ctx);
            check_track(i, &data)?;
            if !format[i].contains("{}") {
                return Err(tr!(
                    "Spoor {}: het driver-commando voor de magneetstrip is niet ingesteld",
                    "Track {}: the driver command for the magnetic stripe has not been set",
                    i + 1
                ));
            }
            out.push(format[i].replace("{}", &data));
        }
        Ok(out)
    }

    /// `progress(done, total)` returns false to stop. Returns the number of
    /// finished cards.
    pub fn run(
        &self,
        r: &mut Renderer,
        target: &Target,
        progress: &mut dyn FnMut(usize, usize) -> bool,
    ) -> Result<usize, String> {
        let cards = self.cards();
        let total = cards.len();
        let title = if self.project.name.is_empty() { "OxIDentity" } else { &self.project.name };
        let mut done = 0;
        if !progress(0, total) {
            return Ok(0);
        }
        match target {
            Target::CardPrinter { printer, settings, mag } => {
                let dpi = oxidentity_print::dpi(printer, settings);
                for row in &cards {
                    let mag = self.mag(*row, mag)?;
                    let pages = self.pages(r, *row, dpi);
                    let overlay = self.overlays(r, *row);
                    let job = Job { title, pages: &pages, overlay: &overlay, settings, mag: &mag, output: None };
                    oxidentity_print::print(printer, &job).map_err(|e| {
                        tr!(
                            "{e}\nVerstuurd naar de printer: {done} van {total} kaarten.",
                            "{e}\nSent to the printer: {done} of {total} cards."
                        )
                    })?;
                    done += 1;
                    if !progress(done, total) {
                        break;
                    }
                }
            }
            Target::SheetPrinter { printer, settings } => {
                self.sheets(r, &cards, progress, &mut |pages| {
                    let job = Job { title, pages: &pages, overlay: &[], settings, mag: &[], output: None };
                    oxidentity_print::print(printer, &job).map_err(|e| e.to_string())
                })?;
                done = total;
            }
            Target::PdfSheet(path) => {
                let mut w = pdf(path)?;
                self.sheets(r, &cards, progress, &mut |pages| {
                    pages.iter().try_for_each(|p| w.page(p)).map_err(|e| e.to_string())
                })?;
                w.finish().map_err(|e| e.to_string())?;
                done = total;
            }
            Target::PdfCards(path) => {
                let mut w = pdf(path)?;
                for row in &cards {
                    for p in self.pages(r, *row, FILE_DPI) {
                        w.page(&p).map_err(|e| e.to_string())?;
                    }
                    done += 1;
                    if !progress(done, total) {
                        break;
                    }
                }
                w.finish().map_err(|e| e.to_string())?;
            }
            Target::Png(dir) => {
                for (i, row) in cards.iter().enumerate() {
                    for (side, p) in self.pages(r, *row, FILE_DPI).iter().enumerate() {
                        let n = format!("{:04}{}.png", i + 1, if side == 1 { l("-achterkant", "-back") } else { "" });
                        p.pix.save_png(dir.join(n)).map_err(|e| e.to_string())?;
                    }
                    done += 1;
                    if !progress(done, total) {
                        break;
                    }
                }
            }
        }
        Ok(done)
    }

    fn sheets(
        &self,
        r: &mut Renderer,
        cards: &[Option<usize>],
        progress: &mut dyn FnMut(usize, usize) -> bool,
        out: &mut dyn FnMut(Vec<Page>) -> Result<(), String>,
    ) -> Result<(), String> {
        let size = self.project.size_mm;
        let (c, n) = A4.grid(size);
        let mut done = 0;
        for chunk in cards.chunks(c * n) {
            let mut sides: Vec<Vec<_>> = vec![];
            for row in chunk {
                for (i, p) in self.pages(r, *row, FILE_DPI).into_iter().enumerate() {
                    if sides.len() <= i {
                        sides.push(vec![]);
                    }
                    sides[i].push(p.pix);
                }
            }
            let pages =
                sides.iter().enumerate().map(|(i, s)| A4.compose(s, size, dpi_scale(FILE_DPI), i == 1)).collect();
            out(pages)?;
            done += chunk.len();
            if !progress(done, cards.len()) {
                return Err(tr!("Gestopt na {done} kaarten.", "Stopped after {done} cards."));
            }
        }
        Ok(())
    }
}

fn pdf(path: &PathBuf) -> Result<Writer<std::io::BufWriter<std::fs::File>>, String> {
    let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
    Writer::new(std::io::BufWriter::new(f)).map_err(|e| e.to_string())
}

/// Black and white BMP, the format driver windows ask for.
pub fn bmp(p: &Pixmap) -> Vec<u8> {
    let (w, h) = (p.width(), p.height());
    let stride = w.div_ceil(32) * 4;
    let mut o = b"BM".to_vec();
    let head = [62 + stride * h, 0, 62, 40, w, h, 1 | 1 << 16, 0, stride * h, 11_811, 11_811, 2, 2, 0, 0xFF_FFFF];
    o.extend(head.iter().flat_map(|v: &u32| v.to_le_bytes()));
    // Bottom row first.
    for y in (0..h).rev() {
        let mut row = vec![0u8; stride as usize];
        for x in 0..w {
            if p.pixel(x, y).is_some_and(|q| q.red() >= 128) {
                row[x as usize / 8] |= 0x80 >> (x % 8);
            }
        }
        o.extend(row);
    }
    o
}

/// Parse "1-3, 7" into zero-based rows.
pub fn parse_rows(s: &str, len: usize) -> Result<Vec<usize>, String> {
    let mut out = vec![];
    for part in s.split([',', ';']).map(str::trim).filter(|p| !p.is_empty()) {
        let (a, b) = part.split_once('-').unwrap_or((part, part));
        let n = |x: &str| x.trim().parse::<usize>().ok().filter(|n| (1..=len).contains(n));
        match (n(a), n(b)) {
            (Some(a), Some(b)) if a <= b => out.extend(a - 1..b),
            _ => {
                return Err(tr!(
                    "\"{part}\" is geen geldige selectie (1 t/m {len})",
                    "\"{part}\" is not a valid selection (1 to {len})"
                ));
            }
        }
    }
    Ok(out)
}

pub fn display_name(p: &Project, r: &Record) -> String {
    let v: Vec<&str> = p
        .fields
        .iter()
        .filter_map(|f| r.get(f))
        .map(String::as_str)
        .filter(|v| !v.is_empty() && !oxidentity_core::assets::Assets::is_id(v))
        .take(2)
        .collect();
    if v.is_empty() {
        return l("(leeg)", "(empty)").into();
    }
    // Something like a public key would push everything else off the screen.
    let name = v.join(" ");
    if name.chars().count() > 40 { name.chars().take(39).chain(['…']).collect() } else { name }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxidentity_core::{Color, Fill, Side};

    #[test]
    fn single_sided_passes() {
        let mut p = Project::default();
        p.mag[1] = "123".into();
        let back = Side { background: Fill::Solid(Color::BLACK), ..Default::default() };
        p.back = Some(back.clone());
        assert_eq!(one_pass(&p, Sides::Both), p);
        let f = one_pass(&p, Sides::Front);
        assert!(f.back.is_none() && f.front == p.front && f.mag == p.mag);
        let b = one_pass(&p, Sides::Back);
        assert!(b.back.is_none() && b.front == back && b.mag[1].is_empty());
    }

    #[test]
    fn bmp_is_readable() {
        let mut p = Pixmap::new(37, 5).unwrap();
        p.data_mut().fill(255);
        p.data_mut()[..3].fill(0);
        let b = bmp(&p);
        assert_eq!(b.len(), 62 + 8 * 5);
        let id = oxidentity_core::assets::decode(&b).unwrap().0.to_luma8();
        assert_eq!((id.width(), id.height()), (37, 5));
        assert_eq!((id.get_pixel(0, 0).0[0], id.get_pixel(1, 0).0[0], id.get_pixel(0, 4).0[0]), (0, 255, 255));
    }
}
