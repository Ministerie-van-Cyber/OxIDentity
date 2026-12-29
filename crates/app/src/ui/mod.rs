pub use boot::Boot;
use oxidentity_lang::{l, tr};
mod boot;
mod canvas;
mod cards;
mod chip_tab;
mod data_tab;
mod design;
mod nietje;
mod print_tab;
mod start;

use eframe::egui::{self, Color32, Key, KeyboardShortcut, Modifiers, RichText};
use oxidentity_app::library;
use oxidentity_core::{render::Renderer, *};
use oxidentity_print::DriverSettings;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

pub const ACCENT: Color32 = Color32::from_rgb(0x12, 0x62, 0x58);
pub const WARN: Color32 = Color32::from_rgb(0xB2, 0x4A, 0x1B);
const MUTED: Color32 = Color32::from_rgb(0x5A, 0x67, 0x6C);

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    recent: Vec<PathBuf>,
    printer: String,
    settings: BTreeMap<String, DriverSettings>,
    /// Magnetic stripe commands per printer.
    mag: BTreeMap<String, [String; 3]>,
    reader: String,
    /// `None` follows the system.
    english: Option<bool>,
    hide_nietje: bool,
}

impl Prefs {
    fn path() -> Option<PathBuf> {
        Self::path_for("OxIDentity")
    }
    fn path_for(program: &str) -> Option<PathBuf> {
        Some(dirs::config_dir()?.join(program).join("instellingen.json"))
    }
    fn load() -> Prefs {
        let read = |p| serde_json::from_slice(&std::fs::read(Self::path_for(p)?).ok()?).ok();
        // The program was called KevCard at first.
        read("OxIDentity").or_else(|| read("KevCard")).unwrap_or_default()
    }
    fn save(&self) {
        if let (Some(p), Ok(j)) = (Self::path(), serde_json::to_vec_pretty(self)) {
            // Losing preferences is not worth interrupting anyone for.
            let _ = std::fs::create_dir_all(p.parent().unwrap()).and_then(|_| std::fs::write(p, j));
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Start,
    Design,
    Data,
    Chip,
    Print,
}

enum After {
    Quit,
    Show(Tab),
    Open(PathBuf),
    /// New project with the current design.
    Reuse,
}

pub struct App {
    /// Name of the whole project.
    name: String,
    /// The kinds of card in it. The one on screen lives in the fields below.
    cards: Vec<cards::Stored>,
    active: usize,
    dialog: Option<cards::Dialog>,

    project: Project,
    path: Option<PathBuf>,
    dirty: bool,
    committed: Project,
    changed_at: Option<Instant>,
    undo: Vec<Project>,
    redo: Vec<Project>,

    tab: Tab,
    back: bool,
    sel: BTreeSet<u64>,
    clipboard: Vec<Element>,
    clipboard_assets: assets::Assets,
    record: usize,
    picked: BTreeSet<usize>,

    renderer: Renderer,
    families: Vec<String>,
    font_filter: String,
    focus_text: bool,
    canvas: canvas::Canvas,
    data: data_tab::DataTab,
    chip: chip_tab::ChipTab,
    print: print_tab::PrintTab,
    start: start::Start,
    nietje: nietje::Nietje,

    prefs: Prefs,
    message: Option<(String, String)>,
    confirm: Option<After>,
    quitting: bool,
}

impl App {
    /// Build the app from an already-built renderer, so the slow font loading
    /// can happen on a splash thread (see [`boot`]). The caller has applied the
    /// theme.
    pub fn with_renderer(ctx: &egui::Context, open: Option<PathBuf>, renderer: Renderer) -> Self {
        let prefs = Prefs::load();
        oxidentity_lang::set_english(prefs.english.unwrap_or_else(oxidentity_app::system_english));
        let project = Project::default();
        let mut app = App {
            name: String::new(),
            cards: vec![Default::default()],
            active: 0,
            dialog: None,
            committed: project.clone(),
            project,
            path: None,
            dirty: false,
            changed_at: None,
            undo: vec![],
            redo: vec![],
            tab: Tab::Start,
            back: false,
            sel: BTreeSet::new(),
            clipboard: vec![],
            clipboard_assets: Default::default(),
            record: 0,
            picked: BTreeSet::new(),
            families: renderer.font_families(),
            renderer,
            font_filter: String::new(),
            focus_text: false,
            canvas: Default::default(),
            data: Default::default(),
            chip: chip_tab::ChipTab::new(ctx.clone()),
            print: print_tab::PrintTab::new(ctx.clone()),
            start: Default::default(),
            nietje: Default::default(),
            prefs,
            message: None,
            confirm: None,
            quitting: false,
        };
        if let Some(p) = open {
            app.open(&p);
        }
        app
    }

    fn error(&mut self, e: impl std::fmt::Display) {
        self.message = Some((l("Dat lukte niet", "That did not work").into(), e.to_string()));
    }

    fn side(&self) -> &Side {
        if self.back { self.project.back.as_ref().unwrap_or(&self.project.front) } else { &self.project.front }
    }
    fn side_mut(&mut self) -> &mut Side {
        match (&mut self.project.back, self.back) {
            (Some(b), true) => b,
            _ => &mut self.project.front,
        }
    }
    fn current(&self) -> Option<&Record> {
        self.project.records.get(self.record)
    }

    /// A new project with these designs, without the people.
    fn reuse(&mut self, b: &Bundle) {
        self.set_bundle(Bundle { name: String::new(), ..b.without_data() }, None);
    }

    /// Change what we keep about cards. This is not something to undo, and it
    /// is saved at once if everything else was.
    fn keep(&mut self, f: impl Fn(&mut Project)) {
        let clean = !self.dirty && self.project == self.committed;
        let history = self.undo.iter_mut().chain(&mut self.redo);
        history.chain([&mut self.committed, &mut self.project]).for_each(f);
        self.dirty = true;
        if clean && self.path.is_some() {
            self.save(false);
        }
    }

    /// Run `a` now, or after asking when unsaved work would be lost.
    fn guarded(&mut self, a: After) {
        if self.dirty || self.project != self.committed { self.confirm = Some(a) } else { self.after(a) }
    }

    fn after(&mut self, a: After) {
        match a {
            After::Quit => self.quitting = true,
            After::Show(t) => {
                self.tab = t;
                self.start.rescan();
            }
            After::Open(p) => self.open(&p),
            After::Reuse => self.reuse(&self.bundle()),
        }
    }

    fn open(&mut self, path: &Path) {
        let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        if data::EXTENSIONS.contains(&ext.as_str()) {
            self.set_project(templates::TEMPLATES[2].build(), None);
            return self.load_table(path);
        }
        if !matches!(ext.as_str(), "roest" | "kevcard") {
            return self.import_badgemaker(path);
        }
        match file::load(path) {
            Ok(b) => {
                self.set_bundle(b, Some(path.into()));
                self.remember(path);
            }
            Err(e) => self.error(e),
        }
    }

    fn import_badgemaker(&mut self, path: &Path) {
        match badgemaker::import(path) {
            Ok(i) => {
                self.set_project(i.project, None);
                self.dirty = true;
                self.message = Some((
                    l("BadgeMaker-bestand geïmporteerd", "BadgeMaker file imported").into(),
                    i.report.join("\n"),
                ));
            }
            Err(e) => self.error(e),
        }
    }

    fn remember(&mut self, path: &Path) {
        self.prefs.recent.retain(|p| p != path);
        self.prefs.recent.insert(0, path.into());
        self.prefs.recent.truncate(8);
        self.prefs.save();
    }

    fn open_dialog(&mut self) {
        let f = rfd::FileDialog::new()
            .add_filter(
                l("OxIDentity en BadgeMaker", "OxIDentity and BadgeMaker"),
                &["roest", "kevcard", "bm", "bc", "cci", "xml", "zip"],
            )
            .pick_file();
        if let Some(p) = f {
            self.guarded(After::Open(p));
        }
    }

    fn import_dialog(&mut self) {
        let f = rfd::FileDialog::new()
            .add_filter("BadgeMaker", badgemaker::EXTENSIONS)
            .add_filter(l("Alle bestanden", "All files"), &["*"])
            .pick_file();
        if let Some(p) = f {
            self.guarded(After::Open(p));
        }
    }

    fn save(&mut self, choose: bool) -> bool {
        let path = match (&self.path, choose) {
            (Some(p), false) => Some(p.clone()),
            _ => {
                let dir = self.path.as_ref().and_then(|p| Some(p.parent()?.to_path_buf())).or_else(project_folder);
                save_dialog_in(dir, l("OxIDentity-project", "OxIDentity project"), "roest", &self.file_name(""))
            }
        };
        let Some(path) = path else { return false };
        match file::save(&self.bundle(), &path) {
            Ok(()) => {
                self.commit();
                self.remember(&path);
                self.path = Some(path);
                self.dirty = false;
                true
            }
            Err(e) => {
                self.error(e);
                false
            }
        }
    }

    fn file_name(&self, suffix: &str) -> String {
        let n: String = self.name.chars().filter(|c| c.is_alphanumeric() || " -_".contains(*c)).collect();
        format!("{}{suffix}", if n.trim().is_empty() { l("project", "project") } else { n.trim() })
    }

    /// For files about the kind of card on screen.
    fn card_file_name(&self, suffix: &str) -> String {
        if self.cards.len() == 1 {
            return self.file_name(suffix);
        }
        let card: String =
            self.card_name(self.active).chars().filter(|c| c.is_alphanumeric() || " -_".contains(*c)).collect();
        self.file_name(&format!("-{}{suffix}", card.trim()))
    }

    fn share(&mut self) {
        if let Some(p) = save_dialog(
            l("OxIDentity-ontwerp", "OxIDentity design"),
            "roest",
            &self.file_name(l("-sjabloon", "-template")),
        ) {
            match file::save(&self.bundle().without_data(), &p) {
                Ok(()) => {
                    self.message = Some((
                        l("Klaar om te delen", "Ready to share").into(),
                        l("Het ontwerp is opgeslagen zonder personen en zonder hun foto's.\nSleutels en vaste teksten in het chipprogramma gaan wel mee.", "The design has been saved without people and without their photos.\nKeys and fixed texts in the chip program are included.").into(),
                    ))
                }
                Err(e) => self.error(e),
            }
        }
    }

    // ------------------------------------------------------------- undo

    fn commit(&mut self) {
        self.changed_at = None;
        if self.project != self.committed {
            let old = std::mem::replace(&mut self.committed, self.project.clone());
            self.undo.push(old);
            // Every step holds a copy of the records.
            let max = if self.project.records.len() > 2000 { 10 } else { 100 };
            if self.undo.len() > max {
                self.undo.remove(0);
            }
            self.redo.clear();
            self.dirty = true;
        }
    }

    /// Group a drag or a burst of typing into one undo step.
    fn track_changes(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.pointer.any_down()) || self.project == self.committed {
            return;
        }
        let since = *self.changed_at.get_or_insert_with(Instant::now);
        let typing = ctx.memory(|m| m.focused().is_some());
        if !typing || since.elapsed().as_millis() > 800 {
            self.commit();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
    }

    fn undo_redo(&mut self, back: bool) {
        self.commit();
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some(p) = from.pop() {
            to.push(std::mem::replace(&mut self.project, p.clone()));
            self.committed = p;
            self.dirty = true;
            self.back &= self.project.back.is_some();
            let ids: BTreeSet<u64> = self.side().elements.iter().map(|e| e.id).collect();
            self.sel.retain(|i| ids.contains(i));
            let n = self.project.records.len();
            self.picked.retain(|i| *i < n);
        }
    }

    // -------------------------------------------------------- shortcuts

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
        let shift = Modifiers::COMMAND | Modifiers::SHIFT;
        if hit(shift, Key::S) {
            self.save(true);
        }
        if hit(Modifiers::COMMAND, Key::S) {
            self.save(false);
        }
        if hit(Modifiers::COMMAND, Key::O) {
            self.open_dialog();
        }
        if hit(Modifiers::COMMAND, Key::P) && self.tab != Tab::Start {
            self.tab = Tab::Print;
        }
        // Text fields have their own undo and clipboard.
        if ctx.memory(|m| m.focused().is_some()) || self.tab == Tab::Start {
            return;
        }
        if hit(shift, Key::Z) || hit(Modifiers::COMMAND, Key::Y) {
            self.undo_redo(false);
        }
        if hit(Modifiers::COMMAND, Key::Z) {
            self.undo_redo(true);
        }
        if self.tab != Tab::Design {
            return;
        }
        if hit(Modifiers::COMMAND, Key::D) {
            self.copy();
            self.paste();
        }
        if hit(Modifiers::COMMAND, Key::A) {
            self.sel = self.side().elements.iter().filter(|e| !e.locked).map(|e| e.id).collect();
        }
        // The window system turns Ctrl+C and friends into events.
        let events = ctx.input(|i| i.events.clone());
        for e in events {
            match e {
                egui::Event::Copy => {
                    self.copy();
                    ctx.copy_text(l("OxIDentity-onderdeel", "OxIDentity element").into());
                }
                egui::Event::Cut => {
                    self.copy();
                    ctx.copy_text(l("OxIDentity-onderdeel", "OxIDentity element").into());
                    self.delete();
                }
                egui::Event::Paste(_) => self.paste(),
                _ => {}
            }
        }
        if hit(Modifiers::NONE, Key::Delete) || hit(Modifiers::NONE, Key::Backspace) {
            self.delete();
        }
        if hit(Modifiers::NONE, Key::Escape) {
            self.sel.clear();
        }
        for (k, dx, dy) in [
            (Key::ArrowLeft, -1.0, 0.0),
            (Key::ArrowRight, 1.0, 0.0),
            (Key::ArrowUp, 0.0, -1.0),
            (Key::ArrowDown, 0.0, 1.0),
        ] {
            for (m, step) in [(Modifiers::SHIFT, 2.0), (Modifiers::NONE, 0.25)] {
                if hit(m, k) {
                    self.each_selected(|e| {
                        e.x += dx * step;
                        e.y += dy * step;
                    });
                }
            }
        }
    }

    fn each_selected(&mut self, mut f: impl FnMut(&mut Element)) {
        let sel = self.sel.clone();
        self.side_mut().elements.iter_mut().filter(|e| sel.contains(&e.id) && !e.locked).for_each(&mut f);
    }

    fn copy(&mut self) {
        let c: Vec<_> = self.side().elements.iter().filter(|e| self.sel.contains(&e.id)).cloned().collect();
        if !c.is_empty() {
            self.clipboard = c;
            self.clipboard_assets = self.project.assets.clone();
        }
    }

    fn paste(&mut self) {
        self.sel.clear();
        for mut e in self.clipboard.clone() {
            e.id = self.project.next_id();
            e.x += 3.0;
            e.y += 3.0;
            e.locked = false;
            self.sel.insert(e.id);
            self.side_mut().elements.push(e);
        }
        // They may come from another kind of card.
        self.project.assets.merge(&self.clipboard_assets);
        let new = self.project.missing_fields();
        self.project.fields.extend(new);
    }

    fn delete(&mut self) {
        let sel = std::mem::take(&mut self.sel);
        self.side_mut().elements.retain(|e| !sel.contains(&e.id) || e.locked);
    }

    fn add(&mut self, mut e: Element) {
        e.id = self.project.next_id();
        self.sel = BTreeSet::from([e.id]);
        self.side_mut().elements.push(e);
        let new = self.project.missing_fields();
        self.project.fields.extend(new);
    }

    fn dropped_files(&mut self, ctx: &egui::Context) {
        let files: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        for f in files {
            let ext = f.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            if data::EXTENSIONS.contains(&ext.as_str()) {
                if self.tab == Tab::Start { self.open(&f) } else { self.load_table(&f) }
            } else if matches!(ext.as_str(), "roest" | "kevcard") || badgemaker::EXTENSIONS.contains(&ext.as_str()) {
                self.guarded(After::Open(f));
            } else if self.tab == Tab::Design {
                self.add_image_file(&f);
            }
        }
    }

    // --------------------------------------------------------------- ui

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            // The name is a way home: it takes you back to the start screen.
            let home = ui
                .add(egui::Label::new(bold("OxIDentity", 19.0).color(ACCENT)).sense(egui::Sense::click()))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(l("Naar projecten en sjablonen", "To projects and templates"));
            if home.clicked() && self.tab != Tab::Start {
                self.guarded(After::Show(Tab::Start));
            }
            ui.add_space(12.0);
            if self.tab == Tab::Start {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| self.personal(ui));
                return;
            }
            ui.menu_button(l("Bestand", "File"), |ui| {
                if ui.button(l("Projecten en sjablonen", "Projects and templates")).clicked() {
                    self.guarded(After::Show(Tab::Start));
                }
                if ui.button(l("Openen…   Ctrl+O", "Open…   Ctrl+O")).clicked() {
                    self.open_dialog();
                }
                if ui.button(l("BadgeMaker importeren…", "Import BadgeMaker…")).clicked() {
                    self.import_dialog();
                }
                if ui.button(l("Nieuw project met dit ontwerp", "New project with this design")).clicked() {
                    self.guarded(After::Reuse);
                }
                ui.separator();
                if ui.button(l("Opslaan   Ctrl+S", "Save   Ctrl+S")).clicked() {
                    self.save(false);
                }
                if ui.button(l("Opslaan als…", "Save as…")).clicked() {
                    self.save(true);
                }
                if ui.button(l("Delen zonder gegevens…", "Share without data…")).clicked() {
                    self.share();
                }
                ui.separator();
                self.personal(ui);
            });
            if ui
                .add_enabled(!self.undo.is_empty(), egui::Button::new(l("Ongedaan", "Undo")))
                .on_hover_text("Ctrl+Z")
                .clicked()
            {
                self.undo_redo(true);
            }
            if ui
                .add_enabled(!self.redo.is_empty(), egui::Button::new(l("Opnieuw", "Redo")))
                .on_hover_text("Ctrl+Y")
                .clicked()
            {
                self.undo_redo(false);
            }
            ui.add_space(20.0);
            for (t, n) in [
                (Tab::Design, l("Ontwerp", "Design")),
                (Tab::Data, l("Gegevens", "Data")),
                (Tab::Chip, "Chip"),
                (Tab::Print, l("Printen", "Print")),
            ] {
                let on = self.tab == t;
                let text = RichText::new(n).size(15.0).color(if on { Color32::WHITE } else { Color32::from_gray(40) });
                let b = egui::Button::new(text).fill(if on { ACCENT } else { Color32::TRANSPARENT });
                if ui.add(b.min_size(egui::vec2(84.0, 30.0))).clicked() {
                    self.tab = t;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                if ui.button(l("Opslaan", "Save")).clicked() {
                    self.save(false);
                }
                let state =
                    if self.dirty || self.project != self.committed { l("Niet opgeslagen", "Not saved") } else { "" };
                ui.label(RichText::new(state).color(MUTED).small());
                let name = ui.add(
                    egui::TextEdit::singleline(&mut self.name)
                        .hint_text(l("Naam van het project", "Name of the project"))
                        .desired_width(170.0),
                );
                self.dirty |= name.changed();
            });
        });
    }

    /// Language and Nietje.
    fn personal(&mut self, ui: &mut egui::Ui) {
        let mut show = !self.prefs.hide_nietje;
        if ui.checkbox(&mut show, l("Nietje helpt mee", "Nietje helps out")).changed() {
            self.prefs.hide_nietje = !show;
            self.prefs.save();
        }
        for (en, name) in [(false, "Nederlands"), (true, "English")] {
            if ui.selectable_label(oxidentity_lang::english() == en, name).clicked() {
                oxidentity_lang::set_english(en);
                self.prefs.english = Some(en);
                self.prefs.save();
                self.start.translate();
            }
        }
    }

    /// Step through the records; shown wherever a card is visible.
    fn record_nav(&mut self, ui: &mut egui::Ui) {
        let n = self.project.records.len();
        if n == 0 {
            ui.label(RichText::new(l("Voorbeeld zonder gegevens", "Preview without data")).color(MUTED));
            return;
        }
        self.record = self.record.min(n - 1);
        if ui.add_enabled(self.record > 0, egui::Button::new(l("Vorige", "Previous"))).clicked() {
            self.record -= 1;
        }
        let name = oxidentity_app::batch::display_name(&self.project, &self.project.records[self.record]);
        ui.label(tr!("{} van {n}: {name}", "{} of {n}: {name}", self.record + 1));
        if ui.add_enabled(self.record + 1 < n, egui::Button::new(l("Volgende", "Next"))).clicked() {
            self.record += 1;
        }
    }

    fn side_switch(&mut self, ui: &mut egui::Ui) {
        let was = self.back;
        ui.selectable_value(&mut self.back, false, l("Voorkant", "Front"));
        if self.project.back.is_some() {
            ui.selectable_value(&mut self.back, true, l("Achterkant", "Back"));
        } else if self.tab == Tab::Design && ui.button(l("+ Achterkant", "+ Back")).clicked() {
            self.project.back = Some(Side::default());
            self.back = true;
        }
        if was != self.back {
            self.sel.clear();
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if let Some((title, body)) = &self.message {
            let mut close = false;
            let r = egui::Modal::new(egui::Id::unique("message")).frame(dialog_frame()).show(ctx, |ui| {
                ui.set_width(440.0);
                ui.label(bold(title, 19.0));
                ui.add_space(8.0);
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| ui.label(body));
                ui.add_space(12.0);
                close = ui.button(l("Sluiten", "Close")).clicked();
            });
            if close || r.should_close() {
                self.message = None;
                ctx.request_repaint();
            }
        }
        if self.confirm.is_some() {
            let mut go = None;
            let r = egui::Modal::new(egui::Id::unique("confirm")).frame(dialog_frame()).show(ctx, |ui| {
                ui.set_width(400.0);
                ui.label(bold(l("Wijzigingen opslaan?", "Save changes?"), 19.0));
                ui.add_space(6.0);
                ui.label(l(
                    "Dit ontwerp is gewijzigd en nog niet opgeslagen.",
                    "This design has changed and has not been saved.",
                ));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if primary(ui, l("Opslaan", "Save")).clicked() {
                        go = Some(true);
                    }
                    if ui.button(l("Niet opslaan", "Don't save")).clicked() {
                        go = Some(false);
                    }
                    if ui.button(l("Annuleren", "Cancel")).clicked() {
                        ui.close();
                    }
                });
            });
            match go {
                Some(save) => {
                    let a = self.confirm.take().unwrap();
                    if !save || self.save(false) {
                        self.dirty = false;
                        self.committed = self.project.clone();
                        self.after(a);
                    }
                }
                None if r.should_close() => {
                    self.confirm = None;
                    ctx.request_repaint();
                }
                None => {}
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            let unsaved = self.tab != Tab::Start && (self.dirty || self.project != self.committed);
            if unsaved {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.confirm = Some(After::Quit);
            }
        }
        if self.quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let blocked = self.dialog.is_some() || self.message.is_some() || self.confirm.is_some();
        if !blocked {
            self.shortcuts(&ctx);
            self.dropped_files(&ctx);
        }
        self.poll_chip();
        self.poll_print();

        egui::Panel::top("top").frame(bar()).show(ui, |ui| self.top_bar(ui));
        if self.tab != Tab::Start {
            egui::Panel::top("cards").frame(bar()).show(ui, |ui| self.cards_bar(ui));
        }
        match self.tab {
            Tab::Start => self.start_tab(ui),
            Tab::Design => self.design_tab(ui),
            Tab::Data => self.data_tab(ui),
            Tab::Chip => self.chip_tab(ui),
            Tab::Print => self.print_tab(ui),
        }
        self.nietje(&ctx);
        self.card_dialogs(&ctx);
        self.dialogs(&ctx);
        self.track_changes(&ctx);
    }
}

fn bar() -> egui::Frame {
    egui::Frame::new().fill(Color32::WHITE).inner_margin(egui::Margin::symmetric(10, 8))
}

fn panel() -> egui::Frame {
    egui::Frame::new().fill(Color32::from_rgb(0xFA, 0xFB, 0xFA)).inner_margin(12)
}

fn primary(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(bold(text, 14.0).color(Color32::WHITE)).fill(ACCENT).min_size(egui::vec2(0.0, 30.0)))
}

fn bold(text: &str, size: f32) -> RichText {
    RichText::new(text).font(egui::FontId::new(size, egui::FontFamily::Name("bold".into())))
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(bold(text, 15.0));
    ui.add_space(2.0);
}

fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).color(MUTED).size(12.5));
}

/// The folder for projects, made if it is not there yet.
fn project_folder() -> Option<PathBuf> {
    let d = library::folder()?;
    std::fs::create_dir_all(&d).ok().map(|_| d)
}

fn save_dialog(kind: &str, ext: &str, name: &str) -> Option<PathBuf> {
    save_dialog_in(None, kind, ext, name)
}

fn save_dialog_in(dir: Option<PathBuf>, kind: &str, ext: &str, name: &str) -> Option<PathBuf> {
    let mut d = rfd::FileDialog::new().add_filter(kind, &[ext]).set_file_name(format!("{name}.{ext}"));
    if let Some(dir) = dir {
        d = d.set_directory(dir);
    }
    let p = d.save_file()?;
    // Some file dialogs leave out the extension.
    Some(if p.extension().is_none() { p.with_extension(ext) } else { p })
}

pub(super) fn theme(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let lato = include_bytes!("../../../../assets/fonts/Lato-Regular.ttf");
    fonts.font_data.insert("Lato".into(), std::sync::Arc::new(egui::FontData::from_static(lato)));
    fonts.families.get_mut(&egui::FontFamily::Proportional).unwrap().insert(0, "Lato".into());
    let bold = include_bytes!("../../../../assets/fonts/Lato-Bold.ttf");
    fonts.font_data.insert("Lato-Bold".into(), std::sync::Arc::new(egui::FontData::from_static(bold)));
    fonts.families.insert(egui::FontFamily::Name("bold".into()), vec!["Lato-Bold".into(), "Lato".into()]);
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Light);
    ctx.style_mut_of(egui::Theme::Light, |s| {
        s.spacing.item_spacing = egui::vec2(8.0, 7.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
        s.spacing.interact_size.y = 26.0;
        for (t, z) in [
            (egui::TextStyle::Body, 14.0),
            (egui::TextStyle::Button, 14.0),
            (egui::TextStyle::Heading, 20.0),
            (egui::TextStyle::Small, 12.0),
        ] {
            s.text_styles.insert(t, egui::FontId::proportional(z));
        }
        let v = &mut s.visuals;
        v.panel_fill = Color32::from_rgb(0xDD, 0xE3, 0xE1);
        v.selection.bg_fill = Color32::from_rgb(0xBF, 0xDF, 0xD9);
        v.selection.stroke.color = Color32::from_rgb(0x0B, 0x3F, 0x39);
        v.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(0x1E, 0x2A, 0x2E);
        v.widgets.inactive.fg_stroke.color = Color32::from_rgb(0x1E, 0x2A, 0x2E);
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0xE7, 0xEC, 0xEA);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0xD8, 0xE4, 0xE1);
        v.widgets.inactive.bg_fill = Color32::from_rgb(0xD5, 0xDD, 0xDA);
        v.text_edit_bg_color = Some(Color32::WHITE);
        // Fields need a visible edge on the light panels.
        v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, Color32::from_rgb(0xC6, 0xD0, 0xCD));
    });
}

fn dialog_frame() -> egui::Frame {
    egui::Frame::new().fill(Color32::WHITE).corner_radius(8).inner_margin(20)
}
