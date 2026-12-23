//! Print tab.

use super::*;
use oxidentity_app::batch::{Batch, Sides, Target, bmp, one_pass, parse_rows};
use oxidentity_lang::{l, tr};
use oxidentity_print::{DriverOption, Overlay, profile};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, channel},
};

/// Value of the Evolis driver options for black.
const ALL_BLACK: &str = "ALLBLACKPOINT";

#[derive(Clone, Copy, PartialEq)]
enum Output {
    Card,
    Sheet,
    PdfCards,
    PdfSheet,
    Png,
}

#[derive(Clone, Copy, PartialEq)]
enum Which {
    All,
    Picked,
    Current,
    Range,
    /// Not printed yet.
    New,
    /// The cards of the previous job, for the backs.
    Last,
}

enum Event {
    Printers(Result<Vec<String>, String>),
    Options(String, Vec<DriverOption>, Overlay),
    Progress(usize, usize),
    Done(Result<usize, String>),
}

pub struct PrintTab {
    ctx: egui::Context,
    tx: std::sync::mpsc::Sender<Event>,
    rx: Receiver<Event>,
    printers: Vec<String>,
    printer_error: Option<String>,
    options: Vec<DriverOption>,
    options_for: String,
    overlay: Overlay,
    output: Output,
    which: Which,
    range: String,
    copies: usize,
    rotate_back: bool,
    sides: Sides,
    running: Option<(usize, usize)>,
    stop: Arc<AtomicBool>,
    /// The cards of the running or previous job, one entry per printed card.
    job: Vec<(usize, Record)>,
    /// Whether that job gets noted with the cards.
    counts: bool,
    /// Problems found for exactly this job; printing again accepts them.
    warnings: Option<Vec<String>>,
    /// Jump to the chip encoder once the print job is done.
    encode_after: bool,
}

impl PrintTab {
    pub fn new(ctx: egui::Context) -> Self {
        let (tx, rx) = channel();
        let t = PrintTab {
            ctx,
            tx,
            rx,
            printers: vec![],
            printer_error: None,
            options: vec![],
            options_for: String::new(),
            overlay: Overlay::ByHand,
            output: Output::Card,
            which: Which::All,
            range: String::new(),
            copies: 1,
            rotate_back: false,
            sides: Sides::Both,
            running: None,
            stop: Default::default(),
            job: vec![],
            counts: false,
            warnings: None,
            encode_after: false,
        };
        t.refresh();
        t
    }

    pub fn busy(&self) -> bool {
        self.running.is_some()
    }

    /// Other cards are on screen now.
    pub fn forget(&mut self) {
        self.job.clear();
        self.warnings = None;
        if matches!(self.which, Which::Last | Which::Range) {
            self.which = Which::All;
        }
    }

    fn spawn(&self, f: impl FnOnce(&dyn Fn(Event)) + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            f(&|e| {
                let _ = tx.send(e);
                ctx.request_repaint();
            })
        });
    }

    fn refresh(&self) {
        self.spawn(|send| send(Event::Printers(oxidentity_print::printers().map_err(|e| e.to_string()))));
    }
}

impl App {
    pub(super) fn poll_print(&mut self) {
        while let Ok(e) = self.print.rx.try_recv() {
            match e {
                Event::Printers(Ok(p)) => {
                    if !p.contains(&self.prefs.printer) {
                        // Prefer something that looks like a card printer.
                        let best = p.iter().find(|n| profile::detect(n).is_some()).or(p.first());
                        self.prefs.printer = best.cloned().unwrap_or_default();
                    }
                    self.print.printers = p;
                    self.print.printer_error = None;
                }
                Event::Printers(Err(e)) => self.print.printer_error = Some(e),
                Event::Options(p, o, v) if p == self.print.options_for => {
                    self.print.options = o;
                    self.print.overlay = v;
                }
                Event::Options(..) => {}
                Event::Progress(a, b) => self.print.running = Some((a, b)),
                Event::Done(r) => {
                    // Also when it went wrong halfway.
                    let done = self.print.running.take().map_or(0, |(done, _)| done);
                    self.note_printed(done);
                    match r {
                        Ok(n) => {
                            let t = match self.print.output {
                                Output::Card | Output::Sheet => l("naar de printer gestuurd", "sent to the printer"),
                                _ => l("opgeslagen", "saved"),
                            };
                            let to_chip = self.print.encode_after
                                && !self.project.chip.is_empty()
                                && self.print.output == Output::Card;
                            if to_chip {
                                let rows: Vec<usize> = self.print.job.iter().map(|(i, _)| *i).collect();
                                self.goto_encode(rows);
                                self.message = Some((
                                    l("Nu coderen", "Encode now").into(),
                                    tr!(
                                        "{n} kaart(en) {t}. Leg ze nu één voor één op de lezer om de chip te coderen.",
                                        "{n} card(s) {t}. Place them on the reader one by one now to encode the chip."
                                    ),
                                ));
                            } else {
                                self.message =
                                    Some((l("Klaar", "Done").into(), tr!("{n} kaart(en) {t}.", "{n} card(s) {t}.")));
                            }
                        }
                        Err(e) => self.error(e),
                    }
                }
            }
        }
    }

    /// Note with the first `done` cards of the job that they have been printed.
    fn note_printed(&mut self, done: usize) {
        self.print.job.truncate(done);
        if !self.print.counts || self.print.job.is_empty() {
            return;
        }
        let (job, at) = (self.print.job.clone(), track::now());
        self.keep(|p| {
            for (i, r) in &job {
                if let Some(i) = track::find(p, *i, r) {
                    track::set_printed(&mut p.records[i], &at, 1);
                }
            }
        });
    }

    fn print_rows(&self) -> Result<Vec<usize>, String> {
        let n = self.project.records.len();
        match self.print.which {
            Which::All => Ok((0..n).collect()),
            Which::Picked => Ok(self.picked.iter().copied().collect()),
            Which::Current => Ok(if n == 0 { vec![] } else { vec![self.record] }),
            Which::New => {
                let r: Vec<_> = (0..n).filter(|i| !track::printed(&self.project.records[*i])).collect();
                if r.is_empty() && n > 0 {
                    return Err(l("Alle kaarten zijn al geprint.", "All cards have been printed already.").into());
                }
                Ok(r)
            }
            Which::Last => {
                let mut r: Vec<_> =
                    self.print.job.iter().filter_map(|(i, r)| track::find(&self.project, *i, r)).collect();
                r.dedup();
                if r.is_empty() {
                    return Err(l("Die kaarten zijn er niet meer.", "Those cards are no longer there.").into());
                }
                Ok(r)
            }
            Which::Range => parse_rows(&self.print.range, n).and_then(|r| {
                if r.is_empty() {
                    Err(l("Vul in welke kaarten u wilt printen", "Enter which cards you want to print").into())
                } else {
                    Ok(r)
                }
            }),
        }
    }

    pub(super) fn print_tab(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("print").frame(panel()).exact_size(380.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(350.0);
                self.print_settings(ui)
            });
        });
        egui::Panel::bottom("print-nav").frame(bar()).show(ui, |ui| {
            ui.horizontal(|ui| {
                self.side_switch(ui);
                ui.separator();
                self.record_nav(ui);
            });
        });
        egui::CentralPanel::default().show(ui, |ui| {
            let area = ui.available_rect_before_wrap();
            self.show_card(ui, area, 0.85);
        });
    }

    /// The sides for this job; only a card printer can do them separately.
    fn sides(&self) -> Sides {
        if self.print.output != Output::Card || self.project.back.is_none() {
            Sides::Both
        } else if self.print.sides == Sides::Both && profile::single_sided(&self.prefs.printer) {
            Sides::Front
        } else {
            self.print.sides
        }
    }

    fn print_settings(&mut self, ui: &mut egui::Ui) {
        let before = (self.sides(), self.print.output, self.print.which, self.print.range.clone());
        heading(ui, l("Uitvoer", "Output"));
        for (o, n) in [
            (Output::Card, l("Kaartprinter", "Card printer")),
            (Output::Sheet, l("Gewone printer, meerdere kaarten per A4", "Ordinary printer, several cards per A4")),
            (Output::PdfCards, l("PDF, één kaart per pagina", "PDF, one card per page")),
            (Output::PdfSheet, l("PDF, meerdere kaarten per A4", "PDF, several cards per A4")),
            (Output::Png, l("Losse PNG-afbeeldingen", "Separate PNG pictures")),
        ] {
            ui.radio_value(&mut self.print.output, o, n);
        }
        let to_printer = matches!(self.print.output, Output::Card | Output::Sheet);
        if to_printer {
            self.printer_ui(ui);
        }

        heading(ui, l("Kaarten", "Cards"));
        let n = self.project.records.len();
        if n == 0 {
            hint(
                ui,
                l(
                    "Er zijn geen gegevens. Het ontwerp wordt één keer geprint met lege velden.",
                    "There is no data. The design is printed once with empty fields.",
                ),
            );
        } else {
            ui.radio_value(&mut self.print.which, Which::All, tr!("Alle {n}", "All {n}"));
            // The fronts have just been noted as printed, so for the backs we
            // offer the same cards again.
            let backs = self.sides() == Sides::Back;
            if backs && !self.print.job.is_empty() {
                let mut same: Vec<_> = self.print.job.iter().map(|j| j.0).collect();
                same.dedup();
                if self.print.which == Which::New {
                    self.print.which = Which::Last;
                }
                ui.radio_value(
                    &mut self.print.which,
                    Which::Last,
                    tr!("Dezelfde kaarten als net ({})", "The same cards as just now ({})", same.len()),
                );
            } else if self.print.which == Which::Last {
                self.print.which = Which::New;
            }
            if backs {
                if self.print.which == Which::New {
                    self.print.which = Which::All;
                }
            } else {
                let new = self.project.records.iter().filter(|r| !track::printed(r)).count();
                ui.radio_value(
                    &mut self.print.which,
                    Which::New,
                    tr!("Nog niet geprint ({new})", "Not printed yet ({new})"),
                );
            }
            ui.radio_value(
                &mut self.print.which,
                Which::Current,
                tr!("Alleen kaart {}", "Only card {}", self.record + 1),
            );
            ui.add_enabled_ui(!self.picked.is_empty(), |ui| {
                ui.radio_value(
                    &mut self.print.which,
                    Which::Picked,
                    tr!("Aangevinkt bij Gegevens ({})", "Ticked under Data ({})", self.picked.len()),
                );
            });
            if self.picked.is_empty() && self.print.which == Which::Picked {
                self.print.which = Which::All;
            }
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.print.which, Which::Range, l("Nummers", "Numbers"));
                if ui
                    .add(egui::TextEdit::singleline(&mut self.print.range).hint_text("1-5, 8").desired_width(110.0))
                    .changed()
                {
                    self.print.which = Which::Range;
                }
            });
        }
        ui.horizontal(|ui| {
            ui.label(l("Exemplaren per kaart", "Copies per card"));
            ui.add(egui::DragValue::new(&mut self.print.copies).range(1..=100));
        });
        if self.project.back.is_some() && self.print.output == Output::Card {
            let single = profile::single_sided(&self.prefs.printer);
            let mut s = self.sides();
            for (v, n) in [
                (Sides::Both, l("Voor- en achterkant", "Front and back")),
                (Sides::Front, l("Alleen voorkant", "Front only")),
                (Sides::Back, l("Alleen achterkant", "Back only")),
            ] {
                if !(single && v == Sides::Both) && ui.radio_value(&mut s, v, n).clicked() {
                    self.print.sides = v;
                    self.back = v == Sides::Back;
                }
            }
            if single {
                hint(
                    ui,
                    l(
                        "Deze printer print één kant per keer. Print eerst alle voorkanten, leg de kaarten omgedraaid terug en print dan de achterkanten. Probeer met twee kaarten of de volgorde klopt.",
                        "This printer prints one side at a time. Print all fronts first, put the cards back turned over, then print the backs. Try two cards to check the order.",
                    ),
                );
            }
        }
        if self.project.back.is_some() && self.sides() == Sides::Both {
            ui.checkbox(&mut self.print.rotate_back, l("Achterkant 180° draaien", "Turn back 180°")).on_hover_text(l(
                "Zet dit aan als de achterkant ondersteboven uit de printer komt.",
                "Turn this on if the back comes out upside down.",
            ));
        }
        if before != (self.sides(), self.print.output, self.print.which, self.print.range.clone()) {
            self.print.warnings = None;
        }

        ui.add_space(14.0);
        if let Some((a, b)) = self.print.running {
            ui.add(egui::ProgressBar::new(a as f32 / b.max(1) as f32).text(tr!("{a} van {b}", "{a} of {b}")));
            if ui.button(l("Stoppen", "Stop")).clicked() {
                self.print.stop.store(true, Ordering::Relaxed);
            }
            return;
        }
        if let Some(w) = &self.print.warnings {
            ui.label(RichText::new(tr!("{} aandachtspunten", "{} points to check", w.len())).color(WARN).strong());
            egui::ScrollArea::vertical().id_salt("warn").max_height(130.0).show(ui, |ui| {
                for x in w {
                    ui.label(RichText::new(x).color(WARN).small());
                }
            });
        }
        let verb = match (to_printer, self.print.warnings.is_some()) {
            (true, false) => l("Printen", "Print"),
            (true, true) => l("Toch printen", "Print anyway"),
            (false, false) => l("Opslaan…", "Save…"),
            (false, true) => l("Toch opslaan…", "Save anyway…"),
        };
        let ready = !to_printer || !self.prefs.printer.is_empty();
        if ui.add_enabled_ui(ready, |ui| primary(ui, verb)).inner.clicked() {
            self.start_print();
        }

        // After printing, the card can be encoded. Any card printer; the chip is
        // read and its type and writability are checked on the chip screen.
        if !self.project.chip.is_empty() && self.print.output == Output::Card {
            ui.add_space(10.0);
            ui.separator();
            ui.checkbox(
                &mut self.print.encode_after,
                l("Na het printen meteen de chip coderen", "Encode the chip right after printing"),
            );
            if ui.button(l("Chip coderen…", "Encode chip…")).clicked() {
                let rows = self.print_rows().unwrap_or_default();
                self.goto_encode(rows);
            }
            hint(
                ui,
                l(
                    "Werkt met MIFARE en NTAG. Op het chipscherm ziet u het kaarttype en of de kaart schrijfbaar is.",
                    "Works with MIFARE and NTAG. The chip screen shows the card type and whether it is writable.",
                ),
            );
        }
    }

    /// Switch to the chip screen to encode the given cards (those just printed).
    fn goto_encode(&mut self, rows: Vec<usize>) {
        if !self.project.records.is_empty() {
            self.picked = rows.into_iter().filter(|r| *r < self.project.records.len()).collect();
        }
        self.tab = Tab::Chip;
    }

    fn printer_ui(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Printer");
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("printer").width(230.0).selected_text(self.prefs.printer.clone()).show_ui(
                ui,
                |ui| {
                    for p in &self.print.printers {
                        ui.selectable_value(&mut self.prefs.printer, p.clone(), p);
                    }
                },
            );
            if ui.button(l("Vernieuwen", "Refresh")).clicked() {
                self.print.refresh();
            }
        });
        if let Some(e) = &self.print.printer_error {
            ui.label(RichText::new(e).color(WARN));
        }
        let name = self.prefs.printer.clone();
        if name.is_empty() {
            hint(
                ui,
                l(
                    "Geen printer gevonden. Installeer eerst de driver van de fabrikant; daarna staat de printer in deze lijst.",
                    "No printer found. Install the manufacturer's driver first; the printer then appears in this list.",
                ),
            );
            return;
        }
        let prof = profile::detect(&name);
        if self.print.output == Output::Card {
            match prof {
                Some(p) => hint(ui, &tr!("Herkend als {}", "Recognised as {}", p.brand)),
                None => hint(
                    ui,
                    l(
                        "Merk niet herkend. Printen gaat gewoon via de driver.",
                        "Brand not recognised. Printing simply goes through the driver.",
                    ),
                ),
            }
        }
        if oxidentity_print::HAS_NATIVE_DIALOG {
            if ui
                .button(l("Driverinstellingen…", "Driver settings…"))
                .on_hover_text(l("Lint, dubbelzijdig, overlay, encoder", "Ribbon, double-sided, overlay, encoder"))
                .clicked()
            {
                let s = self.prefs.settings.entry(name.clone()).or_default();
                match oxidentity_print::native_dialog(&name, s) {
                    Ok(()) => self.prefs.save(),
                    Err(e) => self.error(e),
                }
            }
        } else {
            if self.print.options_for != name {
                self.print.options_for = name.clone();
                self.print.options.clear();
                let n = name.clone();
                self.print.spawn(move |send| {
                    let o = oxidentity_print::options(&n);
                    let v = oxidentity_print::overlay(&n);
                    send(Event::Options(n, o, v));
                });
            }
            let set = &mut self.prefs.settings.entry(name.clone()).or_default().options;
            let mut changed = false;
            ui.collapsing(l("Driveropties", "Driver options"), |ui| {
                for o in &self.print.options {
                    let mut v = set.get(&o.key).cloned().unwrap_or_else(|| o.default.clone());
                    ui.push_id(&o.key, |ui| {
                        egui::ComboBox::from_label(&o.label).selected_text(v.clone()).show_ui(ui, |ui| {
                            for c in &o.choices {
                                if ui.selectable_value(&mut v, c.clone(), c).clicked() {
                                    changed = true;
                                    if v == o.default {
                                        set.remove(&o.key)
                                    } else {
                                        set.insert(o.key.clone(), v.clone())
                                    };
                                }
                            }
                        });
                    });
                }
            });
            // Evolis: only this setting sends pure black to the black ribbon.
            let black: Vec<&str> = ["FBlackManagement", "BBlackManagement"]
                .into_iter()
                .filter(|k| {
                    self.print.options.iter().any(|o| {
                        o.key == *k
                            && o.choices.iter().any(|c| c == ALL_BLACK)
                            && set.get(*k).unwrap_or(&o.default) != ALL_BLACK
                    })
                })
                .collect();
            let wanted = self.project.sides().flat_map(|s| &s.elements).any(|e| e.k_panel);
            if wanted && !black.is_empty() {
                hint(
                    ui,
                    l(
                        "Dit ontwerp gebruikt het zwarte paneel, maar de driver stuurt zwart nu niet volledig naar het zwarte lint.",
                        "This design uses the black panel, but the driver does not send all black to the black ribbon yet.",
                    ),
                );
                if ui.button(l("Zwart lint gebruiken", "Use black ribbon")).clicked() {
                    for k in black {
                        set.insert(k.into(), ALL_BLACK.into());
                    }
                    changed = true;
                }
            }
            if changed {
                self.prefs.save();
            }
        }
        if self.print.output == Output::Card && self.project.has_overlay() {
            self.varnish_ui(ui, &name);
        }
        if self.print.output == Output::Card && self.project.mag.iter().any(|t| !t.is_empty()) {
            heading(ui, l("Magneetstrip", "Magnetic stripe"));
            hint(
                ui,
                l(
                    "Tekstcommando dat deze driver herkent, met {} voor de inhoud. Test dit eerst met één kaart: een verkeerd commando wordt als tekst geprint.",
                    "Text command this driver recognises, with {} for the content. Test with one card first: a wrong command is printed as text.",
                ),
            );
            let m = self
                .prefs
                .mag
                .entry(name)
                .or_insert_with(|| prof.and_then(|p| p.mag).unwrap_or([""; 3]).map(String::from));
            let mut changed = false;
            for (i, t) in m.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(tr!("Spoor {}", "Track {}", i + 1));
                    changed |= ui
                        .add(egui::TextEdit::singleline(t).hint_text(l("zie driverhandleiding", "see driver manual")))
                        .lost_focus();
                });
            }
            if changed {
                self.prefs.save();
            }
        }
    }

    fn varnish_ui(&mut self, ui: &mut egui::Ui, printer: &str) {
        heading(ui, l("Lakpatroon", "Varnish pattern"));
        match self.print.overlay {
            Overlay::Direct => hint(ui, l("Gaat vanzelf mee naar de printer.", "Goes to the printer by itself.")),
            Overlay::NeedsFolder => {
                hint(
                    ui,
                    l(
                        "De driver leest het patroon uit een map die één keer moet worden klaargezet. Daarvoor is het beheerderswachtwoord nodig.",
                        "The driver reads the pattern from a folder that has to be made once. This needs the administrator password.",
                    ),
                );
                if ui.button(l("Map klaarzetten", "Make folder")).clicked() {
                    match oxidentity_print::prepare_overlay(printer) {
                        Ok(()) => self.print.overlay = oxidentity_print::overlay(printer),
                        Err(e) => self.error(e),
                    }
                    self.print.warnings = None;
                }
            }
            Overlay::ByHand => {
                hint(
                    ui,
                    l(
                        "Kies dit bestand in de driver als eigen overlay of watermerk. Zwart is lak; bij sommige printers moet dat andersom.",
                        "Choose this file in the driver as custom overlay or watermark. Black is varnish; some printers want it the other way round.",
                    ),
                );
                if ui.button(l("Lakpatroon opslaan als BMP…", "Save varnish pattern as BMP…")).clicked() {
                    self.save_varnish();
                }
            }
        }
    }

    fn save_varnish(&mut self) {
        let row = (!self.project.records.is_empty()).then_some(self.record);
        let b = Batch { project: &self.project, rows: vec![], copies: 1, rotate_back: self.print.rotate_back };
        let masks = b.overlays(&mut self.renderer, row);
        for (m, side) in masks.iter().zip(["", l("-achterkant", "-back")]) {
            let Some(m) = m else { continue };
            let name = self.card_file_name(&format!("{}{side}", l("-lak", "-varnish")));
            if let Some(p) = save_dialog("BMP", "bmp", &name)
                && let Err(e) = std::fs::write(p, bmp(m))
            {
                return self.error(e);
            }
        }
    }

    fn start_print(&mut self) {
        let rows = match self.print_rows() {
            Ok(r) => r,
            Err(e) => return self.error(e),
        };
        let printer = self.prefs.printer.clone();
        let settings = self.prefs.settings.get(&printer).cloned().unwrap_or_default();
        let name = self.card_file_name("");
        let target = match self.print.output {
            Output::Card => {
                let mag = self.prefs.mag.get(&printer).cloned().unwrap_or_default();
                Some(Target::CardPrinter { printer, settings, mag })
            }
            Output::Sheet => Some(Target::SheetPrinter { printer, settings }),
            _ => None,
        };
        let project = one_pass(&self.project, self.sides());
        let batch = Batch { project: &project, rows, copies: self.print.copies, rotate_back: self.print.rotate_back };
        if self.print.warnings.is_none() {
            let mut w = batch.problems(&self.renderer, target.as_ref());
            let again = rows_printed(&project, &batch.rows);
            if again > 0 && self.print.output == Output::Card && self.sides() != Sides::Back {
                w.insert(
                    0,
                    tr!("Al eerder geprint: {again} van deze kaarten.", "Printed before: {again} of these cards."),
                );
            }
            if !w.is_empty() {
                self.print.warnings = Some(w);
                return;
            }
        }
        let job: Vec<_> = batch.cards().into_iter().flatten().map(|i| (i, project.records[i].clone())).collect();
        let counts = target.is_some() && self.sides() != Sides::Back;
        let rows = batch.rows;
        let target = target.or_else(|| match self.print.output {
            Output::PdfSheet => save_dialog("PDF", "pdf", &format!("{name}-A4")).map(Target::PdfSheet),
            Output::Png => rfd::FileDialog::new().pick_folder().map(Target::Png),
            _ => save_dialog("PDF", "pdf", &name).map(Target::PdfCards),
        });
        let Some(target) = target else { return };
        self.prefs.save();
        self.print.warnings = None;
        // Saving a PDF in between does not change which cards need their backs.
        if matches!(self.print.output, Output::Card | Output::Sheet) {
            self.print.job = job;
        }
        self.print.counts = counts;
        self.print.running = Some((0, rows.len().max(1)));
        self.print.stop = Default::default();
        let stop = self.print.stop.clone();
        let (copies, rotate_back) = (self.print.copies, self.print.rotate_back);
        self.print.spawn(move |send| {
            let work = || {
                let mut r = Renderer::new();
                let b = Batch { project: &project, rows, copies, rotate_back };
                b.run(&mut r, &target, &mut |a, b| {
                    send(Event::Progress(a, b));
                    !stop.load(Ordering::Relaxed)
                })
            };
            // A crash must not leave the window waiting forever.
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|_| {
                Err(l(
                    "Er ging iets onverwachts mis tijdens het afdrukken.",
                    "Something unexpected went wrong while printing.",
                )
                .into())
            });
            send(Event::Done(r));
        });
    }
}

fn rows_printed(p: &Project, rows: &[usize]) -> usize {
    rows.iter().filter(|i| p.records.get(**i).is_some_and(track::printed)).count()
}
