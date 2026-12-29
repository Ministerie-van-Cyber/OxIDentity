//! Chip tab: read cards, define what is written, and write a series.

use super::*;
use oxidentity_app::chip;
use oxidentity_lang::{l, tr};
use oxidentity_nfc::{
    Access, Card, DEFAULT_KEY, Error as NfcError, Fill, Key as CardKey, KeyType, Transport, WELL_KNOWN, flipper::Dump,
    hex, parse_hex, parse_key, reader::Readers, sim::Sim,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, Sender, channel},
};
use std::time::Duration;

/// Shown as a reader when OXID_SIM is set, to try things without hardware.
const SIM: &str = "Simulator";

enum Event {
    Readers(Result<Vec<String>, String>),
    Read(Result<(String, String), String>),
    /// A card was written: record row and serial number.
    Written(usize, String),
    /// Result of a quick look: writable, crackable.
    Inspected(bool, bool),
    Status(String),
    CardError(usize, String),
    Done(String),
}

pub struct ChipTab {
    ctx: egui::Context,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    readers: Vec<String>,
    error: Option<String>,
    content: String,
    busy: bool,
    status: String,
    failed: bool,
    stop: Arc<AtomicBool>,
    skip: Arc<AtomicBool>,
    done: BTreeSet<usize>,
    extra_key: String,
    sector: u8,
    old_key: String,
    old_b: bool,
    key_a: String,
    key_b: String,
    protect: bool,
    confirm_keys: bool,
    wipe: usize,
    new_uid: String,
    set_uid: bool,
    confirm_reset: bool,
    writable: Option<bool>,
    crackable: bool,
}

impl ChipTab {
    pub fn new(ctx: egui::Context) -> Self {
        let (tx, rx) = channel();
        let t = ChipTab {
            ctx,
            tx,
            rx,
            readers: vec![],
            error: None,
            content: String::new(),
            busy: false,
            status: String::new(),
            failed: false,
            stop: Default::default(),
            skip: Default::default(),
            done: BTreeSet::new(),
            extra_key: String::new(),
            sector: 1,
            old_key: hex(&DEFAULT_KEY),
            old_b: false,
            key_a: String::new(),
            key_b: String::new(),
            protect: true,
            confirm_keys: false,
            wipe: 1,
            new_uid: String::new(),
            set_uid: false,
            confirm_reset: false,
            writable: None,
            crackable: false,
        };
        t.refresh();
        t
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

    pub fn busy(&self) -> bool {
        self.busy
    }

    /// Another kind of card is on screen now.
    pub fn forget(&mut self) {
        self.done.clear();
        self.status.clear();
    }

    fn refresh(&self) {
        self.spawn(|send| {
            let mut r = Readers::new().and_then(|r| r.list()).map_err(|e| e.to_string());
            if std::env::var_os("OXID_SIM").is_some() {
                let mut v = r.unwrap_or_default();
                v.push(SIM.into());
                r = Ok(v);
            }
            send(Event::Readers(r));
        });
    }
}

/// Connect to the card on the reader, waiting for one to appear.
pub(super) fn with_card<T>(
    reader: &str,
    wait: Duration,
    f: impl FnOnce(&mut dyn Transport) -> Result<T, String>,
) -> Result<Option<T>, String> {
    if reader == SIM {
        return f(&mut Sim::classic()).map(Some);
    }
    let r = Readers::new().map_err(|e| e.to_string())?;
    if !r.wait(reader, true, wait).map_err(|e| e.to_string())? {
        return Ok(None);
    }
    let mut c = r.connect(reader).map_err(|e| e.to_string())?;
    f(&mut c).map(Some)
}

impl App {
    pub(super) fn poll_chip(&mut self) {
        while let Ok(e) = self.chip.rx.try_recv() {
            match e {
                Event::Readers(Ok(r)) => {
                    if !r.contains(&self.prefs.reader) {
                        // Many readers show up twice; the contactless half is wanted.
                        let score = |n: &&String| {
                            let l = n.to_lowercase();
                            (l.contains("picc") || l.contains("contactless") || l.contains(" cl")) as u8
                        };
                        self.prefs.reader = r.iter().rev().max_by_key(score).cloned().unwrap_or_default();
                    }
                    self.chip.readers = r;
                    self.chip.error = None;
                }
                Event::Readers(Err(e)) => self.chip.error = Some(e),
                Event::Read(r) => {
                    self.chip.busy = false;
                    self.chip.writable = None;
                    self.chip.crackable = false;
                    match r {
                        Ok((_, t)) => self.chip.content = t,
                        Err(e) => self.chip.content = e,
                    }
                }
                Event::Inspected(writable, crackable) => {
                    self.chip.writable = Some(writable);
                    self.chip.crackable = crackable;
                }
                Event::Written(row, uid) => {
                    self.chip.done.insert(row);
                    self.chip.failed = false;
                    self.chip.status = tr!(
                        "Kaart {} geschreven ({uid}). Haal de kaart van de lezer.",
                        "Card {} written ({uid}). Take the card off the reader.",
                        row + 1
                    );
                    if let Some(r) = self.project.records.get_mut(row) {
                        r.insert(UID_FIELD.into(), uid);
                    }
                }
                Event::Status(s) => {
                    self.chip.failed = false;
                    self.chip.status = s;
                }
                Event::CardError(row, e) => {
                    self.chip.failed = true;
                    self.chip.status = tr!(
                        "Kaart {}: {e}\nLeg de kaart opnieuw neer of pak een andere.",
                        "Card {}: {e}\nPlace the card again or take another one.",
                        row + 1
                    );
                }
                Event::Done(s) => {
                    self.chip.busy = false;
                    self.chip.status = s;
                }
            }
        }
    }

    pub(super) fn chip_tab(&mut self, ui: &mut egui::Ui) {
        egui::Panel::right("chip-read").frame(panel()).exact_size(480.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.read_ui(ui));
        });
        egui::CentralPanel::default().frame(panel().inner_margin(20)).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                self.program_ui(ui);
                ui.add_space(12.0);
                self.write_ui(ui);
            });
        });
    }

    fn read_ui(&mut self, ui: &mut egui::Ui) {
        heading(ui, l("Kaartlezer", "Card reader"));
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("reader").width(250.0).selected_text(self.prefs.reader.clone()).show_ui(
                ui,
                |ui| {
                    for r in &self.chip.readers {
                        ui.selectable_value(&mut self.prefs.reader, r.clone(), r);
                    }
                },
            );
            if ui.button(l("Vernieuwen", "Refresh")).clicked() {
                self.chip.refresh();
            }
        });
        if let Some(e) = &self.chip.error {
            ui.label(RichText::new(e).color(WARN));
        } else if self.chip.readers.is_empty() {
            hint(
                ui,
                l(
                    "Geen lezer gevonden. Elke PC/SC-lezer werkt, zoals de ACR122U, HID Omnikey of Identiv.",
                    "No reader found. Any PC/SC reader works, such as the ACR122U, HID Omnikey or Identiv.",
                ),
            );
        }
        let ready = !self.chip.busy && !self.prefs.reader.is_empty();
        ui.horizontal(|ui| {
            if ui.add_enabled(ready, egui::Button::new(l("Kaart uitlezen", "Read card"))).clicked() {
                self.read_card();
            }
            ui.add(
                egui::TextEdit::singleline(&mut self.chip.extra_key)
                    .hint_text(l("Eigen sleutel (optioneel)", "Your own key (optional)"))
                    .desired_width(190.0),
            );
        });
        egui::Frame::new().fill(Color32::WHITE).inner_margin(8).corner_radius(4).show(ui, |ui| {
            egui::ScrollArea::both()
                .id_salt("card-content")
                .max_height(300.0)
                .min_scrolled_height(300.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let t = if self.chip.content.is_empty() {
                        l(
                            "Leg een kaart op de lezer en kies \"Kaart uitlezen\".",
                            "Place a card on the reader and choose \"Read card\".",
                        )
                    } else {
                        &self.chip.content
                    };
                    ui.add(egui::Label::new(RichText::new(t).monospace().size(11.5)).extend().selectable(true));
                });
        });
        if let Some(w) = self.chip.writable {
            ui.horizontal(|ui| {
                ui.label(l("Schrijfbaar:", "Writable:"));
                let (t, c) =
                    if w { (l("ja", "yes"), Color32::from_rgb(0x0B, 0x6B, 0x3A)) } else { (l("nee", "no"), WARN) };
                ui.label(RichText::new(t).strong().color(c));
            });
        }
        if self.chip.crackable {
            // A subtle nudge for those in the know, without naming the lab.
            ui.label(
                RichText::new(l("· deze kaart gebruikt bekende sleutels", "· this card uses known keys"))
                    .italics()
                    .size(11.0)
                    .color(Color32::from_gray(150)),
            );
        }
        egui::CollapsingHeader::new(l(
            "Sleutels van een MIFARE Classic-sector wijzigen",
            "Change the keys of a MIFARE Classic sector",
        ))
        .show(ui, |ui| self.keys_ui(ui, ready));
        egui::CollapsingHeader::new(l("Een gekraakte kaart weer bruikbaar maken", "Make a cracked card usable again"))
            .show(ui, |ui| self.reset_ui(ui, ready));
        egui::CollapsingHeader::new(l("Flipper Zero (.nfc-bestand)", "Flipper Zero (.nfc file)"))
            .show(ui, |ui| self.flipper_ui(ui));
    }

    /// A Flipper Zero cannot be driven as a PC/SC reader, so cards travel to and
    /// from it as `.nfc` files instead.
    fn flipper_ui(&mut self, ui: &mut egui::Ui) {
        hint(
            ui,
            l(
                "De Flipper is geen pc-lezer. Wissel kaarten uit via .nfc-bestanden: lees een kaart met de Flipper en open het bestand hier, of maak hier een bestand en schrijf het met de Flipper naar een kaart.",
                "The Flipper is not a pc reader. Exchange cards through .nfc files: read a card with the Flipper and open the file here, or make a file here and write it to a card with the Flipper.",
            ),
        );
        ui.horizontal(|ui| {
            if ui.button(l("Bestand openen…", "Open file…")).clicked() {
                self.flipper_open();
            }
            if ui.button(l("NFC-inhoud opslaan…", "Save NFC content…")).clicked() {
                self.flipper_save();
            }
        });
    }

    fn flipper_open(&mut self) {
        let Some(p) = rfd::FileDialog::new().add_filter("Flipper NFC", &["nfc"]).pick_file() else { return };
        match std::fs::read_to_string(&p)
            .map_err(|e| e.to_string())
            .and_then(|t| Dump::parse(&t).map_err(|e| e.to_string()))
        {
            Ok(d) => {
                self.chip.content = d.describe();
                self.chip.writable = None;
                self.chip.crackable = false;
            }
            Err(e) => self.error(e),
        }
    }

    fn flipper_save(&mut self) {
        let msg = match chip::ndef_message(&self.project, self.project.records.first(), 1) {
            Ok(Some(m)) => m,
            Ok(None) => {
                return self.error(l(
                    "Dit ontwerp heeft geen NFC-inhoud. Stel die eerst in bij \"Wat er op de chip komt\".",
                    "This design has no NFC content. Set it first under \"What goes on the chip\".",
                ));
            }
            Err(e) => return self.error(e),
        };
        let d = match Dump::from_ndef(&msg) {
            Ok(d) => d,
            Err(e) => return self.error(e),
        };
        let name = if self.project.name.is_empty() { "kaart" } else { &self.project.name };
        if let Some(path) = save_dialog("Flipper NFC", "nfc", name)
            && let Err(e) = std::fs::write(&path, d.to_text())
        {
            self.error(e);
        }
    }

    fn read_card(&mut self) {
        let mut keys: Vec<CardKey> = vec![];
        if !self.chip.extra_key.trim().is_empty() {
            match parse_key(&self.chip.extra_key) {
                Ok(k) => keys.push(k),
                Err(e) => return self.error(e),
            }
        }
        keys.extend(self.project.chip.blocks.iter().filter_map(|b| parse_key(&b.key).ok()));
        self.chip.busy = true;
        self.chip.content = l("Bezig met lezen…", "Reading…").into();
        let reader = self.prefs.reader.clone();
        self.chip.spawn(move |send| {
            let mut dict = keys.clone();
            dict.extend_from_slice(WELL_KNOWN);
            let r = with_card(&reader, Duration::from_secs(5), |t| {
                let out = chip::describe(t, &keys).map_err(|e| e.to_string());
                let look = Card::new(t).inspect(&dict).ok();
                Ok::<_, String>((out, look))
            });
            match r {
                Ok(Some((out, look))) => {
                    send(Event::Read(out));
                    if let Some(i) = look {
                        send(Event::Inspected(i.writable, i.crackable));
                    }
                }
                Ok(None) => send(Event::Read(Err(NfcError::NoCard.to_string()))),
                Err(e) => send(Event::Read(Err(e))),
            }
        });
    }

    fn keys_ui(&mut self, ui: &mut egui::Ui, ready: bool) {
        let c = &mut self.chip;
        ui.horizontal(|ui| {
            ui.label("Sector");
            ui.add(egui::DragValue::new(&mut c.sector).range(0..=39));
            ui.label(l("Huidige sleutel", "Current key"));
            ui.add(egui::TextEdit::singleline(&mut c.old_key).desired_width(110.0));
            ui.checkbox(&mut c.old_b, l("is sleutel B", "is key B"));
        });
        ui.horizontal(|ui| {
            for (n, v) in [(l("Nieuwe A", "New A"), &mut c.key_a), (l("Nieuwe B", "New B"), &mut c.key_b)] {
                ui.label(n);
                ui.add(
                    egui::TextEdit::singleline(v).hint_text(l("12 hex-tekens", "12 hex digits")).desired_width(110.0),
                );
            }
        });
        ui.checkbox(&mut c.protect, l("Alleen sleutel B mag schrijven", "Only key B may write"));
        ui.checkbox(
            &mut c.confirm_keys,
            l(
                "Ik heb de nieuwe sleutels bewaard. Zonder sleutel is de sector onbruikbaar.",
                "I have stored the new keys. Without them the sector is unusable.",
            ),
        );
        if ui.add_enabled(ready && c.confirm_keys, egui::Button::new(l("Sleutels schrijven", "Write keys"))).clicked() {
            c.confirm_keys = false;
            let parsed = (|| Ok::<_, NfcError>((parse_key(&c.old_key)?, parse_key(&c.key_a)?, parse_key(&c.key_b)?)))();
            let (old, a, b) = match parsed {
                Ok(k) => k,
                Err(e) => return self.error(e),
            };
            let (sector, kt) = (c.sector, if c.old_b { KeyType::B } else { KeyType::A });
            let access = if c.protect { Access::WriteWithB } else { Access::Open };
            c.busy = true;
            let reader = self.prefs.reader.clone();
            self.chip.spawn(move |send| {
                let r = with_card(&reader, Duration::from_secs(5), |t| {
                    Card::new(t).change_keys(sector, kt, &old, &a, &b, access).map_err(|e| e.to_string())
                });
                send(Event::Read(match r {
                    Ok(Some(())) => Ok((
                        String::new(),
                        tr!(
                            "Sleutels van sector {sector} zijn gewijzigd en gecontroleerd.",
                            "The keys of sector {sector} have been changed and checked."
                        ),
                    )),
                    Ok(None) => Err(NfcError::NoCard.to_string()),
                    Err(e) => Err(e),
                }));
            });
        }
    }

    fn reset_ui(&mut self, ui: &mut egui::Ui, ready: bool) {
        hint(
            ui,
            l(
                "Zet de fabriekssleutel FFFFFFFFFFFF terug op een MIFARE Classic-kaart waarvan u de sleutels kent, zodat u er weer op kunt schrijven. Vul die sleutels hierboven in bij \"Eigen sleutel\" of in het chipprogramma.",
                "Put the factory key FFFFFFFFFFFF back on a MIFARE Classic card whose keys you know, so you can write to it again. Enter those keys above under \"Your own key\" or in the chip program.",
            ),
        );
        let c = &mut self.chip;
        ui.horizontal(|ui| {
            ui.label(l("Gegevens", "Data"));
            for (i, n) in
                [l("Laten staan", "Leave as is"), l("Wissen (nullen)", "Wipe (zeros)"), l("Willekeurig", "Random")]
                    .into_iter()
                    .enumerate()
            {
                ui.selectable_value(&mut c.wipe, i, n);
            }
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut c.set_uid, l("Nieuw serienummer", "New serial number"))
                .on_hover_text(l("Werkt alleen op magic cards", "Only works on magic cards"));
            ui.add_enabled(
                c.set_uid,
                egui::TextEdit::singleline(&mut c.new_uid)
                    .hint_text(l("8 of 14 hex-tekens", "8 or 14 hex digits"))
                    .desired_width(130.0),
            );
            if c.set_uid && ui.button(l("Willekeurig", "Random")).clicked() {
                c.new_uid = hex(&oxidentity_nfc::Card::random_uid());
            }
        });
        ui.checkbox(
            &mut c.confirm_reset,
            l(
                "Dit overschrijft de sleutels en kan niet terug. Doe dit alleen met uw eigen kaarten.",
                "This overwrites the keys and cannot be undone. Only do this with your own cards.",
            ),
        );
        if ui.add_enabled(ready && c.confirm_reset, egui::Button::new(l("Kaart herstellen", "Reset card"))).clicked() {
            self.reset_card();
        }
    }

    fn reset_card(&mut self) {
        let c = &mut self.chip;
        c.confirm_reset = false;
        let fill = [Fill::Keep, Fill::Zero, Fill::Random][c.wipe];
        let mut keys: Vec<CardKey> = vec![];
        if !c.extra_key.trim().is_empty() {
            match parse_key(&c.extra_key) {
                Ok(k) => keys.push(k),
                Err(e) => return self.error(e),
            }
        }
        keys.extend(self.project.chip.blocks.iter().filter_map(|b| parse_key(&b.key).ok()));
        let uid = if c.set_uid {
            match parse_hex(&c.new_uid).map_err(|e| e.to_string()).and_then(|u| match u.len() {
                4 | 7 => Ok(Some(u)),
                _ => Err(l(
                    "Een serienummer is 4 of 7 bytes (8 of 14 hex-tekens)",
                    "A serial number is 4 or 7 bytes (8 or 14 hex digits)",
                )
                .into()),
            }) {
                Ok(u) => u,
                Err(e) => return self.error(e),
            }
        } else {
            None
        };
        c.busy = true;
        let reader = self.prefs.reader.clone();
        self.chip.spawn(move |send| {
            let r = with_card(&reader, Duration::from_secs(5), |t| {
                let mut card = Card::new(t);
                let mut parts = vec![];
                if let Some(uid) = &uid {
                    card.write_uid(uid).map_err(|e| e.to_string())?;
                    parts.push(tr!("serienummer gezet", "serial number set"));
                }
                let r = card.restore(&keys, fill).map_err(|e| e.to_string())?;
                parts.push(tr!("{} sectoren hersteld", "{} sectors reset", r.reset.len()));
                let mut m = parts.join(", ");
                if !r.locked.is_empty() {
                    let s: Vec<String> = r.locked.iter().map(|s| s.to_string()).collect();
                    m.push_str(&tr!(
                        "\n\nGeen sleutel gevonden voor sector(en): {}. Kraak die eerst of vul de sleutel in.",
                        "\n\nNo key found for sector(s): {}. Crack those first or enter the key.",
                        s.join(", ")
                    ));
                }
                Ok(m)
            });
            send(Event::Read(match r {
                Ok(Some(m)) => Ok((String::new(), m)),
                Ok(None) => Err(NfcError::NoCard.to_string()),
                Err(e) => Err(e),
            }));
        });
    }

    fn program_ui(&mut self, ui: &mut egui::Ui) {
        heading(ui, l("Wat komt er op de chip?", "What goes on the chip?"));
        let fields = self.project.fields.clone();
        let p = &mut self.project.chip;
        let cur = match &p.ndef {
            NdefTemplate::None => (0, String::new()),
            NdefTemplate::Url(s) => (1, s.clone()),
            NdefTemplate::Text(s) => (2, s.clone()),
        };
        let (mut kind, mut text) = cur.clone();
        ui.label(l("NFC-inhoud, leesbaar met elke telefoon", "NFC content, readable with any phone"));
        ui.horizontal(|ui| {
            for (i, n) in [l("Geen", "None"), l("Webadres", "Web address"), l("Tekst", "Text")].into_iter().enumerate()
            {
                ui.selectable_value(&mut kind, i, n);
            }
        });
        if kind > 0 {
            if text.is_empty() {
                text = if kind == 1 { "https://".into() } else { String::new() };
            }
            ui.add(
                egui::TextEdit::singleline(&mut text)
                    .hint_text(l("https://voorbeeld.nl/pas/{Nummer}", "https://example.com/card/{Number}"))
                    .desired_width(420.0),
            );
            design::field_menu(ui, &fields, &mut text);
        }
        if (kind, &text) != (cur.0, &cur.1) {
            p.ndef = match kind {
                0 => NdefTemplate::None,
                1 => NdefTemplate::Url(text),
                _ => NdefTemplate::Text(text),
            };
        }
        ui.add_space(8.0);
        ui.label(l(
            "MIFARE Classic-blokken, voor toegang, kassa of kopieersysteem",
            "MIFARE Classic blocks, for access, payment or copier systems",
        ));
        let mut remove = None;
        egui::Grid::new("blocks").num_columns(7).striped(true).show(ui, |ui| {
            if !p.blocks.is_empty() {
                for h in ["Sector", l("Blok", "Block"), l("Sleutel", "Key"), "", l("Inhoud", "Content"), "", ""] {
                    ui.strong(h);
                }
                ui.end_row();
            }
            for (i, b) in p.blocks.iter_mut().enumerate() {
                ui.push_id(i, |ui| ui.add(egui::DragValue::new(&mut b.sector).range(0..=39)));
                ui.add(egui::DragValue::new(&mut b.block).range(0..=14));
                ui.add_sized([120.0, 26.0], egui::TextEdit::singleline(&mut b.key));
                ui.checkbox(&mut b.key_b, "B")
                    .on_hover_text(l("Dit is sleutel B in plaats van A", "This is key B instead of A"));
                ui.add_sized(
                    [170.0, 26.0],
                    egui::TextEdit::singleline(&mut b.data).hint_text(l("{Nummer}", "{Number}")),
                );
                ui.checkbox(&mut b.hex, "Hex");
                if ui.button(l("Weg", "Remove")).clicked() {
                    remove = Some(i);
                }
                ui.end_row();
            }
        });
        if let Some(i) = remove {
            p.blocks.remove(i);
        }
        if ui.button(l("+ Blok", "+ Block")).clicked() {
            let sector = p.blocks.iter().map(|b| b.sector + 1).max().unwrap_or(5).min(39);
            p.blocks.push(BlockWrite { sector, ..Default::default() });
        }
    }

    fn write_ui(&mut self, ui: &mut egui::Ui) {
        heading(ui, l("Kaarten schrijven", "Write cards"));
        let rows = self.job_rows();
        let n = rows.len().max(1);
        hint(
            ui,
            l(
                "Leg de kaarten één voor één op de lezer. Het chipnummer wordt bij de gegevens gezet, zodat u het daarna kunt printen.",
                "Place the cards on the reader one by one. The chip number is added to the data, so you can print it afterwards.",
            ),
        );
        if self.chip.busy {
            ui.label(RichText::new(&self.chip.status).size(17.0).color(if self.chip.failed { WARN } else { ACCENT }));
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new());
                if ui.button(l("Overslaan", "Skip")).clicked() {
                    self.chip.skip.store(true, Ordering::Relaxed);
                }
                if ui.button(l("Stoppen", "Stop")).clicked() {
                    self.chip.stop.store(true, Ordering::Relaxed);
                }
            });
            return;
        }
        let ready = !self.prefs.reader.is_empty() && !self.project.chip.is_empty();
        let label = if self.project.records.is_empty() {
            l("Eén kaart schrijven", "Write one card").into()
        } else if self.picked.is_empty() {
            tr!("Alle {n} kaarten schrijven", "Write all {n} cards")
        } else {
            tr!("{n} aangevinkte kaarten schrijven", "Write {n} ticked cards")
        };
        if ui.add_enabled_ui(ready, |ui| primary(ui, &label)).inner.clicked() {
            self.start_writing(rows);
        }
        if self.project.chip.is_empty() {
            hint(ui, l("Stel eerst hierboven in wat er op de chip komt.", "First set above what goes on the chip."));
        }
        if !self.chip.status.is_empty() {
            ui.label(&self.chip.status);
        }
    }

    fn start_writing(&mut self, rows: Vec<usize>) {
        let rows = if rows.is_empty() { vec![0] } else { rows };
        // Find mistakes in the data before the first card is touched.
        for r in &rows {
            let mut rec = self.project.records.get(*r).cloned().unwrap_or_default();
            rec.insert(UID_FIELD.into(), "04A1B2C3D4E5F6".into());
            if let Err(e) = chip::prepare(&self.project, Some(&rec), r + 1) {
                return self.error(tr!("Kaart {}: {e}", "Card {}: {e}", r + 1));
            }
        }
        self.chip.busy = true;
        self.chip.done.clear();
        self.chip.stop = Default::default();
        self.chip.skip = Default::default();
        let (stop, skip) = (self.chip.stop.clone(), self.chip.skip.clone());
        let (project, reader) = (self.project.clone(), self.prefs.reader.clone());
        self.prefs.save();
        self.chip.spawn(move |send| {
            let tick = Duration::from_millis(300);
            let mut n = 0;
            'cards: for row in rows {
                let rec = project.records.get(row);
                let name = rec.map(|r| oxidentity_app::batch::display_name(&project, r)).unwrap_or_default();
                send(Event::Status(tr!(
                    "Leg kaart {} op de lezer: {name}",
                    "Place card {} on the reader: {name}",
                    row + 1
                )));
                loop {
                    if stop.load(Ordering::Relaxed) {
                        break 'cards;
                    }
                    if skip.swap(false, Ordering::Relaxed) {
                        continue 'cards;
                    }
                    let ok = match with_card(&reader, tick, |t| chip::encode(t, &project, rec, row + 1)) {
                        Ok(None) => continue,
                        Ok(Some(uid)) => {
                            n += 1;
                            send(Event::Written(row, uid));
                            true
                        }
                        Err(e) => {
                            send(Event::CardError(row, e));
                            false
                        }
                    };
                    // Never touch the same card twice: wait until it is gone.
                    while reader != SIM && !stop.load(Ordering::Relaxed) {
                        match Readers::new().and_then(|r| r.wait(&reader, false, tick)) {
                            Ok(true) => break,
                            Ok(false) => {}
                            Err(_) => std::thread::sleep(tick),
                        }
                    }
                    if ok {
                        break;
                    }
                    if reader == SIM {
                        std::thread::sleep(tick);
                    }
                }
            }
            send(Event::Done(tr!("Klaar: {n} kaart(en) geschreven.", "Done: {n} card(s) written.")));
        });
    }
}
