//! The kinds of card in a project. The interface calls them templates.

use super::*;

/// A kind of card that is not on screen.
#[derive(Default)]
pub struct Stored {
    project: Project,
    committed: Project,
    undo: Vec<Project>,
    redo: Vec<Project>,
    record: usize,
    picked: BTreeSet<usize>,
}

impl From<Project> for Stored {
    fn from(p: Project) -> Self {
        Stored { committed: p.clone(), project: p, ..Default::default() }
    }
}

pub enum Dialog {
    Add,
    Remove,
}

impl App {
    pub(super) fn set_project(&mut self, p: Project, path: Option<PathBuf>) {
        self.set_bundle(p.into(), path);
    }

    pub(super) fn set_bundle(&mut self, b: Bundle, path: Option<PathBuf>) {
        self.name = b.name;
        self.path = path;
        self.dirty = false;
        self.cards = b.cards.into_iter().map(Stored::from).collect();
        if self.cards.is_empty() {
            self.cards.push(Stored::default());
        }
        self.show_stored(0);
        self.tab = Tab::Design;
    }

    pub(super) fn bundle(&self) -> Bundle {
        let of = |(i, c): (usize, &Stored)| if i == self.active { self.project.clone() } else { c.project.clone() };
        Bundle { name: self.name.clone(), cards: self.cards.iter().enumerate().map(of).collect() }
    }

    fn show_stored(&mut self, i: usize) {
        self.active = i;
        let c = std::mem::take(&mut self.cards[i]);
        self.project = c.project;
        self.committed = c.committed;
        self.undo = c.undo;
        self.redo = c.redo;
        self.record = c.record;
        self.picked = c.picked;
        self.changed_at = None;
        self.sel.clear();
        self.back = false;
        self.print.forget();
        self.chip.forget();
        self.canvas.reset();
    }

    fn store(&mut self) {
        self.commit();
        self.cards[self.active] = Stored {
            project: std::mem::take(&mut self.project),
            committed: std::mem::take(&mut self.committed),
            undo: std::mem::take(&mut self.undo),
            redo: std::mem::take(&mut self.redo),
            record: self.record,
            picked: std::mem::take(&mut self.picked),
        };
    }

    pub(super) fn switch_card(&mut self, i: usize) {
        if i != self.active && i < self.cards.len() {
            self.store();
            self.show_stored(i);
        }
    }

    fn add_card(&mut self, mut p: Project) {
        let names: Vec<String> = (0..self.cards.len()).map(|i| self.card_name(i)).collect();
        let wanted = if p.name.trim().is_empty() { l("Sjabloon", "Template") } else { p.name.trim() };
        p.name = Bundle::free_name(wanted, names.iter().map(String::as_str));
        self.store();
        self.cards.push(p.into());
        self.show_stored(self.cards.len() - 1);
        self.dirty = true;
        self.tab = Tab::Design;
    }

    pub(super) fn card_name(&self, i: usize) -> String {
        let n = if i == self.active { &self.project.name } else { &self.cards[i].project.name };
        if n.trim().is_empty() { tr!("Sjabloon {}", "Template {}", i + 1) } else { n.clone() }
    }

    pub(super) fn cards_bar(&mut self, ui: &mut egui::Ui) {
        // Running jobs put their results with the cards on screen.
        let free = !self.print.busy() && !self.chip.busy();
        let mut go = None;
        ui.horizontal_wrapped(|ui| {
            if !free {
                ui.disable();
            }
            ui.label(RichText::new(l("Sjablonen", "Templates")).color(MUTED));
            for i in 0..self.cards.len() {
                let on = i == self.active;
                let n = if on { self.project.records.len() } else { self.cards[i].project.records.len() };
                let name = self.card_name(i);
                let text = if n == 0 { name } else { format!("{name}  ({n})") };
                if ui.selectable_label(on, text).clicked() {
                    go = Some(i);
                }
            }
            if ui.button(l("+ Sjabloon", "+ Template")).clicked() {
                self.dialog = Some(Dialog::Add);
            }
            let menu =
                egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            egui::containers::menu::MenuButton::new(l("Dit sjabloon…", "This template…"))
                .config(menu)
                .ui(ui, |ui| self.card_menu(ui));
        });
        if let Some(i) = go {
            self.switch_card(i);
        }
    }

    fn card_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(230.0);
        hint(ui, l("Naam", "Name"));
        ui.text_edit_singleline(&mut self.project.name);
        if ui
            .button(l("Dupliceren", "Duplicate"))
            .on_hover_text(l("Zonder de personen", "Without the people"))
            .clicked()
        {
            self.add_card(self.project.without_data());
            ui.close();
        }
        let others: Vec<usize> =
            (0..self.cards.len()).filter(|i| *i != self.active && !self.cards[*i].project.records.is_empty()).collect();
        if !others.is_empty() {
            ui.separator();
            hint(ui, l("Personen overnemen van", "Copy people from"));
            for i in others {
                if ui.button(self.card_name(i)).clicked() {
                    self.copy_people(i);
                    ui.close();
                }
            }
        }
        if self.cards.len() > 1 {
            ui.separator();
            if ui.button(l("Verwijderen…", "Delete…")).clicked() {
                self.dialog = Some(Dialog::Remove);
                ui.close();
            }
        }
    }

    fn copy_people(&mut self, from: usize) {
        let (n, fields) = data::copy_people(&self.cards[from].project, &mut self.project);
        self.project.fill_random();
        let text = if fields.is_empty() {
            l(
                "Deze sjablonen hebben geen velden met dezelfde naam. Geef bij Gegevens een kolom dezelfde naam in beide sjablonen.",
                "These templates have no fields with the same name. Under Data, give a column the same name in both templates.",
            )
            .to_string()
        } else {
            let empty: Vec<_> = self.project.fields.iter().filter(|f| !fields.contains(f)).cloned().collect();
            let mut t = tr!("{n} personen toegevoegd, met: {}.", "{n} people added, with: {}.", fields.join(", "));
            if !empty.is_empty() && n > 0 {
                t.push_str(&tr!("\n\nNog in te vullen: {}.", "\n\nStill to fill in: {}.", empty.join(", ")));
            }
            self.tab = Tab::Data;
            t
        };
        self.message = Some((l("Personen overnemen", "Copy people").into(), text));
    }

    /// Add everything from another project, people included.
    fn add_from_file(&mut self) {
        let f = rfd::FileDialog::new()
            .add_filter(
                l("OxIDentity en BadgeMaker", "OxIDentity and BadgeMaker"),
                &["roest", "kevcard", "bm", "bc", "cci", "xml", "zip"],
            )
            .set_directory(project_folder().unwrap_or_default())
            .pick_file();
        let Some(f) = f else { return };
        let ours = f.extension().is_some_and(|e| e == "roest" || e == "kevcard");
        let cards = if ours {
            file::load(&f).map(|b| b.cards)
        } else {
            badgemaker::import(&f).map(|i| {
                self.message = Some((
                    l("BadgeMaker-bestand geïmporteerd", "BadgeMaker file imported").into(),
                    i.report.join("\n"),
                ));
                vec![i.project]
            })
        };
        match cards {
            Ok(c) => c.into_iter().for_each(|p| self.add_card(p)),
            Err(e) => self.error(e),
        }
    }

    pub(super) fn card_dialogs(&mut self, ctx: &egui::Context) {
        let mut close = false;
        match self.dialog {
            None => return,
            Some(Dialog::Add) => {
                self.load_thumbs(ctx);
                let (mut pick, mut file) = (None, false);
                let r = egui::Modal::new(egui::Id::unique("add-card")).frame(dialog_frame()).show(ctx, |ui| {
                    let room = ctx.content_rect().size() - egui::vec2(100.0, 170.0);
                    ui.set_width(room.x.min(1010.0));
                    ui.horizontal(|ui| {
                        ui.label(bold(l("Sjabloon toevoegen", "Add a template"), 21.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            close = ui.button(l("Annuleren", "Cancel")).clicked();
                            file = ui
                                .button(l("Uit een ander project…", "From another project…"))
                                .on_hover_text(l("Met de personen die erin staan", "Including the people in it"))
                                .clicked();
                        });
                    });
                    hint(
                        ui,
                        l(
                            "Elk sjabloon krijgt zijn eigen velden, personen en printgeschiedenis. Met Leeg begint u vanaf nul.",
                            "Each template gets its own fields, people and print history. Blank starts from scratch.",
                        ),
                    );
                    egui::ScrollArea::vertical().max_height(room.y).show(ui, |ui| {
                        pick = start::templates(ui, &self.start.thumbs, l("Sjablonen", "Templates"));
                    });
                });
                close |= r.should_close();
                if let Some(i) = pick {
                    self.add_card(templates::TEMPLATES[i].build());
                    close = true;
                } else if file {
                    self.add_from_file();
                    close = true;
                }
            }
            Some(Dialog::Remove) => {
                let mut yes = false;
                let r = egui::Modal::new(egui::Id::unique("remove-card")).frame(dialog_frame()).show(ctx, |ui| {
                    ui.set_width(400.0);
                    let name = self.card_name(self.active);
                    ui.label(bold(&tr!("{name} verwijderen?", "Delete {name}?"), 19.0));
                    ui.add_space(6.0);
                    ui.label(tr!(
                        "Het ontwerp en {} kaarten verdwijnen uit dit project. Dit is niet terug te draaien.",
                        "The design and {} cards disappear from this project. This cannot be undone.",
                        self.project.records.len()
                    ));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        yes = ui.button(l("Verwijderen", "Delete")).clicked();
                        close = ui.button(l("Annuleren", "Cancel")).clicked();
                    });
                });
                close |= r.should_close() || yes;
                if yes && self.cards.len() > 1 {
                    self.cards.remove(self.active);
                    self.show_stored(self.active.min(self.cards.len() - 1));
                    self.dirty = true;
                }
            }
        }
        if close {
            self.dialog = None;
            ctx.request_repaint();
        }
    }
}
