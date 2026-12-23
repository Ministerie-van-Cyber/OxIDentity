//! Nietje, the staple that lives in the corner and gives tips. Looks and moves
//! as in pixelslop and webbouw.

use super::*;
use egui::{Rect, Sense, Vec2, pos2, vec2};
use oxidentity_core::art;

const PX: f32 = 4.0;
const SIZE: f32 = art::NIETJE_CELLS as f32 * PX;
const BUBBLE: f32 = 270.0;

#[derive(Default)]
pub struct Nietje {
    tip: usize,
    closed: bool,
    /// Asleep until this time.
    snooze: Option<Instant>,
    /// The tips that were on offer last frame; a new list starts at the top.
    list: Vec<&'static str>,
}

impl App {
    /// Tips for what is on screen; the ones about this very design come first.
    fn tips(&self) -> Vec<&'static str> {
        let mut t = vec![];
        let p = &self.project;
        match self.tab {
            Tab::Start => t.extend([
                l(
                    "Hoi, ik ben Nietje! Kies een sjabloon, dan houd ik de boel bij elkaar.",
                    "Hi, I'm Nietje, Dutch for staple! Pick a template and I'll hold things together.",
                ),
                l(
                    "Kwijt in welk project iemand zit? Zoek op naam of chipnummer.",
                    "Lost track of someone's project? Search by name or chip number.",
                ),
                l(
                    "BadgeMaker-bestanden (.bm) zijn ook welkom. Klik op BadgeMaker importeren.",
                    "BadgeMaker files (.bm) are welcome too. Click Import BadgeMaker.",
                ),
            ]),
            Tab::Design => {
                let kinds = || self.side().elements.iter().map(|e| &e.kind);
                if self.side().elements.is_empty() {
                    t.push(l(
                        "Het lijkt erop dat dit een lege kaart is. Voeg links tekst of een foto toe.",
                        "It looks like you're making an empty card. Add text or a photo on the left.",
                    ));
                }
                if kinds().any(
                    |k| matches!(k, Kind::Barcode(b) if b.symbology == Symbology::Pdf417 && b.text == "{Public key}"),
                ) {
                    t.push(l("De barcode volgt het veld Public key. Vul dat in bij Gegevens. Alleen de publieke sleutel, hè?", "The barcode follows the Public key field. Fill it in under Data. Only the public one, please."));
                }
                t.extend([
                    l(
                        "Meer soorten passen nodig? Klik bovenaan op + Sjabloon. Elk sjabloon heeft zijn eigen velden en personen.",
                        "Need more kinds of cards? Click + Template at the top. Each has its own fields and people.",
                    ),
                    l(
                        "Met Alt ingedrukt sleept een onderdeel zonder uitlijnen.",
                        "Hold Alt to drag an element without snapping.",
                    ),
                    l(
                        "Zwarte tekst en barcodes worden scherper met Zwart uit het K-paneel.",
                        "Black text and barcodes come out sharper with Black from the K panel.",
                    ),
                    l(
                        "Tekst als {Naam} wordt per kaart ingevuld met de gegevens.",
                        "Text such as {Name} is filled in from the data for each card.",
                    ),
                ]);
            }
            Tab::Data => {
                if p.records.is_empty() {
                    t.push(l(
                        "Nog niemand hier. Importeer een Excel- of CSV-bestand, of klik op + Kaart.",
                        "Nobody here yet. Import an Excel or CSV file, or click + Card.",
                    ));
                }
                t.push(l(
                    "Foto's in dezelfde map als het Excel-bestand koppel ik vanzelf op bestandsnaam.",
                    "Photos in the same folder as the Excel file are matched by file name.",
                ));
            }
            Tab::Chip => t.extend([
                l(
                    "Bewaar nieuwe sleutels goed. Een kwijtgeraakte sleutel krijg zelfs ik niet meer los.",
                    "Store new keys safely. Even I can't pry a lost one loose.",
                ),
                l(
                    "Eerst de chips schrijven, dan printen: zo kan het chipnummer mee op de kaart.",
                    "Write the chips first, then print: that way the chip number can go on the card.",
                ),
            ]),
            Tab::Print => t.extend([
                l(
                    "Print eerst één proefkaart. Kaarten zijn duurder dan nietjes.",
                    "Print one test card first. Cards cost more than staples.",
                ),
                l(
                    "Achterkant ondersteboven? Zet Achterkant 180° draaien aan.",
                    "Back upside down? Turn on Turn back 180°.",
                ),
            ]),
        }
        t
    }

    pub(super) fn nietje(&mut self, ctx: &egui::Context) {
        if self.prefs.hide_nietje {
            return;
        }
        let tips = self.tips();
        if tips != self.nietje.list {
            self.nietje.tip = 0;
            self.nietje.closed = false;
            self.nietje.list = tips.clone();
        }
        let tip = tips[self.nietje.tip % tips.len()];
        // Left of the property panel, so he never covers a setting.
        let screen = ctx.content_rect();
        let right = screen.right() - if self.tab == Tab::Design { 330.0 } else { 24.0 };
        let start = self.tab == Tab::Start;
        let top = if start { 66.0 } else { screen.bottom() - SIZE - 62.0 };
        let t = ctx.input(|i| i.time) as f32;
        if ctx.input(|i| i.focused) {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        let look = ((t * 0.7).sin() * 1.2).round() as i32;
        let spot = pos2(right - SIZE, (top + (t * 2.0).sin() * 3.0).round());
        let area = |id: &'static str| egui::Area::new(egui::Id::unique(id));
        let r = area("nietje").fixed_pos(spot).show(ctx, |ui| {
            let (rect, r) = ui.allocate_exact_size(Vec2::splat(SIZE), Sense::click());
            for (x, y, c) in art::nietje_cells(look) {
                let cell = Rect::from_min_size(rect.min + vec2(x, y) * PX, Vec2::splat(PX));
                ui.painter().rect_filled(cell, 0.0, Color32::from_rgb(c.0[0], c.0[1], c.0[2]));
            }
            r.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, l("Nietje, volgende tip", "Nietje, next tip"))
            });
            r.on_hover_cursor(egui::CursorIcon::PointingHand)
        });
        let asleep = self.nietje.snooze.is_some_and(|until| Instant::now() < until);
        if r.inner.clicked() {
            if !self.nietje.closed && !asleep {
                self.nietje.tip += 1;
            }
            self.nietje.closed = false;
            self.nietje.snooze = None;
        } else if self.nietje.closed || asleep {
            return;
        }
        // Beside him, so the bubble stays off the card.
        let (pivot, y) =
            if start { (egui::Align2::RIGHT_TOP, top - 14.0) } else { (egui::Align2::RIGHT_BOTTOM, top + SIZE + 4.0) };
        let bubble = area("nietje-bubble").pivot(pivot).fixed_pos(pos2(right - SIZE - 10.0, y));
        bubble.show(ctx, |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgb(255, 255, 205))
                .stroke(egui::Stroke::new(1.5, Color32::BLACK))
                .corner_radius(8)
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.set_max_width(BUBBLE);
                    ui.label(RichText::new(tip).color(Color32::BLACK));
                    ui.horizontal(|ui| {
                        let button =
                            |s| egui::Button::new(RichText::new(s).color(Color32::BLACK)).fill(Color32::from_gray(235));
                        if ui.add(button("OK")).clicked() {
                            self.nietje.closed = true;
                        }
                        let hint = l("10 minuten stil", "Quiet for 10 minutes");
                        if ui.add(button("zzz")).on_hover_text(hint).clicked() {
                            self.nietje.snooze = Some(Instant::now() + std::time::Duration::from_secs(600));
                        }
                    });
                });
        });
    }
}
