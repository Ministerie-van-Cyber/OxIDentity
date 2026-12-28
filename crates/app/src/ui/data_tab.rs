//! Data tab: the people or cards to print.

use super::*;
use egui_extras::{Column, TableBuilder};
use oxidentity_lang::{l, tr};

#[derive(Clone, Copy, Default, PartialEq)]
enum Show {
    #[default]
    All,
    New,
    Printed,
}

#[derive(Default)]
pub struct DataTab {
    filter: String,
    show: Show,
    new_field: String,
}

impl App {
    pub(super) fn load_table(&mut self, f: &Path) {
        let t = match data::load_table(f) {
            Ok(t) => t,
            Err(e) => return self.error(e),
        };
        let used = {
            let mut p = self.project.clone();
            p.fields.clear();
            p.missing_fields()
        };
        let (photos, missing) = data::import(&mut self.project, &t, f.parent(), false);
        self.record = 0;
        self.picked.clear();
        let mut m = tr!(
            "{} kaarten ingelezen, {photos} foto's gevonden.",
            "{} cards imported, {photos} photos found.",
            t.rows.len()
        );
        if !missing.is_empty() {
            m.push_str(&tr!(
                "\n\n{} foto's niet gevonden. Zet ze in dezelfde map als het bestand:\n{}",
                "\n\n{} photos not found. Put them in the same folder as the file:\n{}",
                missing.len(),
                missing.iter().take(10).cloned().collect::<Vec<_>>().join("\n")
            ));
        }
        let absent: Vec<_> = used.into_iter().filter(|u| !t.columns.contains(u)).collect();
        if !absent.is_empty() {
            m.push_str(&tr!("\n\nHet ontwerp gebruikt velden die niet in dit bestand staan: {}. Kies in het ontwerp een andere kolom, of geef de kolom in het bestand die naam.", "\n\nThe design uses fields that are not in this file: {}. Choose another column in the design, or give the column in the file that name.",
                absent.join(", ")
            ));
            self.project.fields.extend(absent);
        }
        self.project.fill_random();
        self.tab = Tab::Data;
        self.message = Some((l("Gegevens geïmporteerd", "Data imported").into(), m));
    }

    pub(super) fn data_tab(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("data-tools").frame(panel()).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if primary(ui, l("Excel of CSV importeren…", "Import Excel or CSV…")).clicked()
                    && let Some(f) =
                        rfd::FileDialog::new().add_filter(l("Gegevens", "Data"), data::EXTENSIONS).pick_file()
                {
                    self.load_table(&f);
                }
                if ui.button(l("+ Kaart", "+ Card")).clicked() {
                    self.project.records.push(self.project.fields.iter().map(|f| (f.clone(), String::new())).collect());
                    self.project.fill_random();
                    self.record = self.project.records.len() - 1;
                }
                if ui
                    .add_enabled(
                        !self.project.records.is_empty(),
                        egui::Button::new(l("Opslaan als CSV…", "Save as CSV…")),
                    )
                    .clicked()
                    && let Some(p) = save_dialog("CSV", "csv", &self.card_file_name(l("-gegevens", "-data")))
                    && let Err(e) = data::to_csv(&self.project).and_then(|b| Ok(std::fs::write(p, b)?))
                {
                    self.error(e);
                }
                ui.separator();
                ui.add(
                    egui::TextEdit::singleline(&mut self.data.new_field)
                        .hint_text(l("Nieuwe kolom", "New column"))
                        .desired_width(110.0),
                );
                let name: String = self.data.new_field.chars().filter(|c| !"{}|".contains(*c)).collect();
                let name = name.trim().trim_start_matches('_').to_string();
                let ok = !name.is_empty() && !self.project.fields.contains(&name);
                if ui.add_enabled(ok, egui::Button::new(l("Toevoegen", "Add"))).clicked() {
                    self.project.fields.push(name);
                    self.data.new_field.clear();
                }
                ui.separator();
                ui.add(
                    egui::TextEdit::singleline(&mut self.data.filter)
                        .hint_text(l("Zoeken", "Search"))
                        .desired_width(140.0),
                );
                let n = self.project.records.len();
                let printed = self.project.records.iter().filter(|r| track::printed(r)).count();
                for (s, t) in [
                    (Show::All, tr!("Alle {n}", "All {n}")),
                    (Show::New, tr!("Nog niet geprint {}", "Not printed yet {}", n - printed)),
                    (Show::Printed, tr!("Geprint {printed}", "Printed {printed}")),
                ] {
                    ui.selectable_value(&mut self.data.show, s, t);
                }
                if !self.picked.is_empty() {
                    ui.separator();
                    let mut mark = None;
                    ui.menu_button(tr!("{} markeren", "Mark {}", self.picked.len()), |ui| {
                        if ui.button(l("Als geprint", "As printed")).clicked() {
                            mark = Some(true);
                        }
                        if ui.button(l("Als niet geprint", "As not printed")).clicked() {
                            mark = Some(false);
                        }
                    });
                    if let Some(on) = mark {
                        let at = track::now();
                        for i in &self.picked {
                            match self.project.records.get_mut(*i) {
                                Some(r) if !on => track::clear_printed(r),
                                Some(r) if !track::printed(r) => track::set_printed(r, &at, 1),
                                _ => {}
                            }
                        }
                    }
                }
                if !self.picked.is_empty() && ui.button(tr!("{} verwijderen", "Delete {}", self.picked.len())).clicked()
                {
                    let picked = std::mem::take(&mut self.picked);
                    let mut i = 0;
                    self.project.records.retain(|_| {
                        i += 1;
                        !picked.contains(&(i - 1))
                    });
                }
            });
        });
        egui::CentralPanel::default().frame(panel().fill(Color32::WHITE)).show(ui, |ui| {
            if self.project.records.is_empty() {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    ui.label(bold(l("Nog geen kaarten", "No cards yet"), 18.0));
                    hint(ui, l("Importeer een Excel- of CSV-bestand, of voeg kaarten met de hand toe.", "Import an Excel or CSV file, or add cards by hand."));
                    hint(ui, l("De eerste rij bevat de kolomnamen. Een kolom met bestandsnamen als jan.jpg wordt een foto uit dezelfde map.", "The first row holds the column names. A column with file names such as john.jpg becomes a photo from the same folder."));
                });
                return;
            }
            self.table(ui);
        });
    }

    fn table(&mut self, ui: &mut egui::Ui) {
        let f = self.data.filter.to_lowercase();
        let rows: Vec<usize> = (0..self.project.records.len())
            .filter(|i| match self.data.show {
                Show::All => true,
                s => track::printed(&self.project.records[*i]) == (s == Show::Printed),
            })
            .filter(|i| f.is_empty() || self.project.records[*i].values().any(|v| v.to_lowercase().contains(&f)))
            .collect();
        let mut fields = self.project.fields.clone();
        let editable = fields.len();
        if self.project.records.iter().any(|r| r.contains_key(UID_FIELD)) {
            fields.push(UID_FIELD.into());
        }
        fields.push(track::PRINTED_FIELD.into());
        let mut photo = None;
        let mut drop_col = None;
        let mut fill = false;
        egui::ScrollArea::horizontal().show(ui, |ui| {
            TableBuilder::new(ui)
                .striped(true)
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .column(Column::exact(28.0))
                .column(Column::exact(44.0))
                .columns(Column::initial(140.0).at_least(60.0).resizable(true).clip(true), fields.len())
                .header(30.0, |mut h| {
                    h.col(|ui| {
                        let mut all = !rows.is_empty() && rows.iter().all(|r| self.picked.contains(r));
                        if ui.checkbox(&mut all, "").on_hover_text(l("Alles selecteren", "Select all")).changed() {
                            for r in &rows {
                                if all {
                                    self.picked.insert(*r)
                                } else {
                                    self.picked.remove(r)
                                };
                            }
                        }
                    });
                    h.col(|ui| {
                        ui.label(bold("Nr", 14.0));
                    });
                    for (i, f) in fields.iter().enumerate() {
                        h.col(|ui| {
                            if i >= editable {
                                let chip = f == UID_FIELD;
                                ui.label(bold(
                                    if chip { l("Chipnummer", "Chip number") } else { l("Geprint", "Printed") },
                                    14.0,
                                ));
                                return;
                            }
                            let stay = egui::containers::menu::MenuConfig::new()
                                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                            egui::containers::menu::MenuButton::new(bold(f, 14.0)).config(stay).ui(ui, |ui| {
                                let mut on = self.project.random.contains_key(f);
                                if ui
                                    .checkbox(&mut on, l("Willekeurig nummer", "Random number"))
                                    .on_hover_text(l(
                                        "Elke kaart zonder nummer krijgt er een, dat daarna hetzelfde blijft.",
                                        "Every card without a number gets one, which then stays the same.",
                                    ))
                                    .changed()
                                {
                                    if on {
                                        self.project.random.insert(f.clone(), oxidentity_core::random::PATTERN.into());
                                    } else {
                                        self.project.random.remove(f);
                                    }
                                }
                                if let Some(p) = self.project.random.get_mut(f) {
                                    ui.add(egui::TextEdit::singleline(p).desired_width(170.0));
                                    hint(ui, l("Elk # wordt een cijfer.", "Every # becomes a digit."));
                                    if ui.button(l("Lege kaarten vullen", "Fill empty cards")).clicked() {
                                        fill = true;
                                        ui.close();
                                    }
                                }
                                ui.separator();
                                if ui.button(l("Kolom verwijderen", "Delete column")).clicked() {
                                    drop_col = Some(f.clone());
                                    ui.close();
                                }
                            });
                        });
                    }
                })
                .body(|body| {
                    body.rows(30.0, rows.len(), |mut row| {
                        let i = rows[row.index()];
                        row.col(|ui| {
                            let mut on = self.picked.contains(&i);
                            if ui.checkbox(&mut on, "").changed() {
                                if on {
                                    self.picked.insert(i)
                                } else {
                                    self.picked.remove(&i)
                                };
                            }
                        });
                        row.col(|ui| {
                            if ui
                                .selectable_label(self.record == i, (i + 1).to_string())
                                .on_hover_text(l("Toon op de kaart", "Show on the card"))
                                .clicked()
                            {
                                self.record = i;
                            }
                        });
                        for (c, f) in fields.iter().enumerate() {
                            row.col(|ui| {
                                if f == track::PRINTED_FIELD {
                                    ui.label(track::label(&self.project.records[i]));
                                    return;
                                }
                                if c >= editable {
                                    ui.label(self.project.records[i].get(f).map_or("", String::as_str));
                                    return;
                                }
                                let v = self.project.records[i].entry(f.clone()).or_default();
                                let lower = f.to_lowercase();
                                let is_photo = assets::Assets::is_id(v)
                                    || (v.is_empty() && (lower.contains("foto") || lower.contains("photo")));
                                if is_photo {
                                    let t = if v.is_empty() {
                                        l("Foto kiezen…", "Choose photo…")
                                    } else {
                                        l("Foto wijzigen…", "Change photo…")
                                    };
                                    if ui.button(t).clicked() {
                                        photo = Some((i, f.clone()));
                                    }
                                } else {
                                    ui.add(egui::TextEdit::singleline(v).desired_width(f32::INFINITY));
                                }
                            });
                        }
                    });
                });
        });
        if fill {
            self.project.fill_random();
        }
        if let Some(c) = drop_col {
            self.project.random.remove(&c);
            self.project.fields.retain(|f| *f != c);
            for r in &mut self.project.records {
                r.remove(&c);
            }
        }
        if let Some((i, f)) = photo {
            let p = rfd::FileDialog::new()
                .add_filter(l("Foto", "Photo"), &["jpg", "jpeg", "png", "bmp", "webp", "tif", "tiff"])
                .pick_file();
            if let Some(p) = p {
                match std::fs::read(&p).map_err(Error::from).and_then(|b| self.project.assets.add_image(&b)) {
                    Ok(a) => {
                        self.project.records[i].insert(f, a);
                    }
                    Err(e) => self.error(e),
                }
            }
        }
    }

    /// Records for chip and print jobs: the ticked ones, or all.
    pub(super) fn job_rows(&self) -> Vec<usize> {
        if self.picked.is_empty() {
            (0..self.project.records.len()).collect()
        } else {
            self.picked.iter().copied().collect()
        }
    }
}
