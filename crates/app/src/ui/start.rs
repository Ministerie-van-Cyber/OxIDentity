//! Start screen: projects and templates.

use super::*;
use egui::{Rect, Sense, TextureHandle, Vec2, vec2};
use library::{Entry, Found};
use oxidentity_core::render::Card;
use oxidentity_lang::{l, tr};
use std::sync::mpsc::{Receiver, channel};

/// More search results than anyone reads.
const MAX_HITS: usize = 100;

#[derive(Default)]
pub struct Start {
    pub(super) thumbs: Vec<(TextureHandle, Vec2)>,
    projects: Vec<Listed>,
    /// Paths in display order.
    order: Vec<PathBuf>,
    rx: Option<Receiver<Found>>,
    scanned: bool,
    query: String,
    all: bool,
    /// The project folder's own subfolders, newest listing wins.
    folders: Vec<String>,
    /// The name being typed for a new folder, while the box is open.
    new_folder: Option<String>,
}

struct Listed {
    entry: Entry,
    picture: Option<TextureHandle>,
}

enum Pick {
    Template(usize),
    Open(PathBuf),
    Reuse(PathBuf),
    /// Place of the kind of card, then of the person.
    Person(PathBuf, usize, usize),
}

impl Start {
    /// Look at the folder again the next time this screen shows.
    pub fn rescan(&mut self) {
        self.scanned = false;
    }

    /// Template names and texts depend on the language.
    pub fn translate(&mut self) {
        self.thumbs.clear();
    }

    fn poll(&mut self, ctx: &egui::Context, recent: &[PathBuf]) {
        if !self.scanned {
            self.scanned = true;
            let known = self.projects.iter().map(|p| (p.entry.path.clone(), p.entry.modified)).collect();
            let (tx, rx) = channel();
            self.rx = Some(rx);
            let (ctx, recent) = (ctx.clone(), recent.to_vec());
            std::thread::spawn(move || {
                library::scan(library::folder().as_deref(), &recent, &known, &|f| {
                    let _ = tx.send(f);
                    ctx.request_repaint();
                });
            });
        }
        while let Some(f) = self.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            match f {
                Found::List(l) => {
                    self.projects.retain(|p| l.contains(&p.entry.path));
                    self.order = l;
                }
                Found::Folders(f) => self.folders = f,
                Found::Entry(mut e) => {
                    let load = |p| ctx.load_texture(&e.name, canvas::to_image(&p), Default::default());
                    let picture = e.picture.take().map(load);
                    self.projects.retain(|p| p.entry.path != e.path);
                    self.projects.push(Listed { entry: *e, picture });
                }
            }
            let at = |p: &Listed| self.order.iter().position(|o| *o == p.entry.path);
            self.projects.sort_by_key(at);
        }
    }
}

impl App {
    pub(super) fn load_thumbs(&mut self, ctx: &egui::Context) {
        if self.start.thumbs.is_empty() {
            for t in templates::TEMPLATES {
                let p = t.build();
                let card = Card { record: None, number: 1, preview: true };
                let pix = self.renderer.side(&p, &p.front, card, 5.0);
                let h = ctx.load_texture(t.name(), canvas::to_image(&pix), Default::default());
                self.start.thumbs.push((h, vec2(p.size_mm.0, p.size_mm.1)));
            }
        }
    }

    pub(super) fn start_tab(&mut self, ui: &mut egui::Ui) {
        self.start.poll(ui.ctx(), &self.prefs.recent);
        self.load_thumbs(ui.ctx());
        let mut pick = None;
        egui::CentralPanel::default().frame(panel().inner_margin(28)).show(ui, |ui| {
            // Fixed, so there is always room for Nietje on the right.
            ui.label(bold(l("Projecten", "Projects"), 24.0));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.start.query)
                        .hint_text(l("Zoek op project, naam of chipnummer", "Search by project, name or chip number"))
                        .desired_width(270.0),
                );
                if ui.button(l("Bestand openen…", "Open file…")).clicked() {
                    self.open_dialog();
                }
                if ui.button(l("BadgeMaker importeren…", "Import BadgeMaker…")).clicked() {
                    self.import_dialog();
                }
                if ui.button(l("Projectmap", "Project folder")).clicked() {
                    self.show_folder();
                }
                if ui.button(l("Nieuwe map…", "New folder…")).clicked() {
                    self.start.new_folder = Some(String::new());
                }
            });
            // The box to name a new folder, when it is open.
            let (mut make, mut cancel) = (false, false);
            if let Some(name) = self.start.new_folder.as_mut() {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(l("Naam van de map:", "Folder name:"));
                    let box_ = ui.add(egui::TextEdit::singleline(name).desired_width(200.0));
                    box_.request_focus();
                    let enter = box_.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.button(l("Maken", "Create")).clicked() || enter {
                        make = true;
                    }
                    if ui.button(l("Annuleren", "Cancel")).clicked() {
                        cancel = true;
                    }
                });
            }
            if make {
                if let Some(name) = self.start.new_folder.take() {
                    self.make_folder(&name);
                }
            } else if cancel {
                self.start.new_folder = None;
            }
            ui.add_space(14.0);
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let q = self.start.query.trim().to_lowercase();
                if q.is_empty() {
                    projects(ui, &mut self.start, &mut pick);
                    let title = l("Nieuw project met een sjabloon", "New project from a template");
                    if let Some(i) = templates(ui, &self.start.thumbs, title) {
                        pick = Some(Pick::Template(i));
                    }
                } else {
                    results(ui, &self.start, &q, &mut pick);
                }
            });
        });
        match pick {
            Some(Pick::Template(i)) => self.set_project(templates::TEMPLATES[i].build(), None),
            Some(Pick::Open(p)) => self.open(&p),
            Some(Pick::Reuse(p)) => match file::load(&p) {
                Ok(b) => self.reuse(&b),
                Err(e) => self.error(e),
            },
            Some(Pick::Person(p, card, i)) => {
                self.open(&p);
                if self.path.as_ref() == Some(&p) {
                    self.switch_card(card);
                    self.record = i.min(self.project.records.len().saturating_sub(1));
                }
            }
            None => {}
        }
    }

    fn show_folder(&mut self) {
        let program = if cfg!(windows) {
            "explorer"
        } else if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        let Some(d) = project_folder() else {
            return self.error(l("De projectmap kan niet worden gemaakt.", "The project folder cannot be made."));
        };
        match std::process::Command::new(program).arg(&d).spawn() {
            // Reap it, or it stays behind as a zombie.
            Ok(mut c) => drop(std::thread::spawn(move || c.wait())),
            Err(_) => self.message = Some((l("Projectmap", "Project folder").into(), d.display().to_string())),
        }
    }

    /// Make a new folder in the project folder to sort projects into.
    fn make_folder(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\']) {
            return self.error(l("Geef de map een naam zonder / of \\.", "Give the folder a name without / or \\."));
        }
        let Some(root) = library::folder() else {
            return self.error(l("De projectmap kan niet worden gemaakt.", "The project folder cannot be made."));
        };
        match std::fs::create_dir_all(root.join(name)) {
            Ok(()) => self.start.rescan(),
            Err(e) => self.error(e),
        }
    }
}

fn projects(ui: &mut egui::Ui, start: &mut Start, pick: &mut Option<Pick>) {
    if start.projects.is_empty() && start.folders.is_empty() {
        hint(
            ui,
            l(
                "Hier komen uw projecten te staan. Een project bevat het ontwerp, de personen en welke kaarten geprint zijn.",
                "Your projects will appear here. A project holds the design, the people and which cards have been printed.",
            ),
        );
        return;
    }
    // Projects straight in the folder, two rows so the folders and templates stay in sight.
    let columns = ((ui.available_width() + GAP) / (TILE.x + GAP)).floor().max(1.0) as usize;
    let top_len = start.projects.iter().filter(|p| p.entry.group.is_none()).count();
    let some = if start.all { usize::MAX } else { columns * 2 };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        for p in start.projects.iter().filter(|p| p.entry.group.is_none()).take(some) {
            project(ui, p, pick);
        }
    });
    if top_len > some {
        ui.add_space(8.0);
        if ui.button(tr!("Alle {} projecten tonen", "Show all {} projects", top_len)).clicked() {
            start.all = true;
        }
    }
    // One section per project folder, so people can sort their own work.
    for folder in &start.folders {
        ui.add_space(18.0);
        ui.label(bold(folder, 19.0));
        ui.add_space(8.0);
        let mut any = false;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            for p in start.projects.iter().filter(|p| p.entry.group.as_deref() == Some(folder.as_str())) {
                project(ui, p, pick);
                any = true;
            }
        });
        if !any {
            hint(
                ui,
                l(
                    "Nog geen projecten in deze map. Sla hier een project op of sleep er een naartoe.",
                    "No projects in this folder yet. Save a project here or drag one in.",
                ),
            );
        }
    }
}

fn project(ui: &mut egui::Ui, p: &Listed, pick: &mut Option<Pick>) {
    let e = &p.entry;
    let n = e.people.len();
    let kinds = if e.cards > 1 { tr!("{} sjablonen, ", "{} templates, ", e.cards) } else { String::new() };
    let sub = if p.picture.is_none() {
        l("Niet te lezen", "Cannot be read").to_string()
    } else if n == 0 {
        if e.cards > 1 {
            tr!("{} sjablonen, geen kaarten", "{} templates, no cards", e.cards)
        } else {
            l("Alleen een ontwerp", "Design only").to_string()
        }
    } else {
        tr!("{kinds}{n} kaarten, {} geprint", "{kinds}{n} cards, {} printed", e.printed)
    };
    let r = tile(ui, p.picture.as_ref(), vec2(e.size_mm.0, e.size_mm.1), &e.name, &sub);
    let r = r.on_hover_text(e.path.display().to_string());
    if r.clicked() {
        *pick = Some(Pick::Open(e.path.clone()));
    }
    r.context_menu(|ui| {
        if ui.button(l("Openen", "Open")).clicked() {
            *pick = Some(Pick::Open(e.path.clone()));
        }
        if ui.button(l("Nieuw project met dit ontwerp", "New project with this design")).clicked() {
            *pick = Some(Pick::Reuse(e.path.clone()));
        }
    });
}

/// All templates; returns the one that was clicked.
pub(super) fn templates(ui: &mut egui::Ui, thumbs: &[(TextureHandle, Vec2)], title: &str) -> Option<usize> {
    let mut pick = None;
    let sections: Vec<(std::ops::Range<usize>, &str)> = vec![(0..thumbs.len(), title)];
    for (range, title) in sections {
        ui.add_space(18.0);
        ui.label(bold(title, 19.0));
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            for (i, (tex, size)) in thumbs.iter().enumerate().take(range.end).skip(range.start) {
                if tile(ui, Some(tex), *size, templates::TEMPLATES[i].name(), "").clicked() {
                    pick = Some(i);
                }
            }
        });
    }
    pick
}

fn results(ui: &mut egui::Ui, start: &Start, query: &str, pick: &mut Option<Pick>) {
    let named: Vec<_> = start.projects.iter().filter(|p| p.entry.name.to_lowercase().contains(query)).collect();
    if !named.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            named.iter().for_each(|p| project(ui, p, pick));
        });
        ui.add_space(10.0);
    }
    let hits: Vec<_> = start
        .projects
        .iter()
        .flat_map(|p| p.entry.search(query).map(move |person| (&p.entry, person)))
        .take(MAX_HITS)
        .collect();
    if hits.is_empty() {
        if named.is_empty() {
            hint(ui, l("Niets gevonden in uw projecten.", "Nothing found in your projects."));
        }
        return;
    }
    heading(ui, l("Kaarten", "Cards"));
    egui::Grid::new("hits").num_columns(3).spacing(vec2(24.0, 6.0)).show(ui, |ui| {
        for (e, p) in &hits {
            if ui.link(&p.name).clicked() {
                *pick = Some(Pick::Person(e.path.clone(), p.card, p.index));
            }
            ui.label(if e.cards > 1 { format!("{}: {}", e.name, p.card_name) } else { e.name.clone() });
            let state = if p.printed.is_empty() {
                l("Nog niet geprint", "Not printed yet").to_string()
            } else {
                tr!("Geprint {}", "Printed {}", p.printed)
            };
            ui.label(RichText::new(state).color(MUTED));
            ui.end_row();
        }
    });
    if hits.len() == MAX_HITS {
        hint(ui, &tr!("De eerste {MAX_HITS} worden getoond.", "Showing the first {MAX_HITS}."));
    }
}

const TILE: Vec2 = vec2(228.0, 190.0);
const GAP: f32 = 18.0;

fn tile(ui: &mut egui::Ui, picture: Option<&TextureHandle>, size: Vec2, title: &str, sub: &str) -> egui::Response {
    let extra = if sub.is_empty() { 0.0 } else { 18.0 };
    let (r, resp) = ui.allocate_exact_size(TILE + vec2(0.0, extra), Sense::click());
    let edge = if resp.hovered() { ACCENT } else { Color32::from_rgb(0xD0, 0xD8, 0xD5) };
    let p = ui.painter();
    p.rect(r, 8.0, Color32::from_rgb(0xEA, 0xEF, 0xED), egui::Stroke::new(1.5, edge), egui::StrokeKind::Inside);
    if let Some(tex) = picture {
        let area = Rect::from_min_max(r.min + vec2(14.0, 14.0), r.max - vec2(14.0, 40.0 + extra));
        let k = (area.width() / size.x).min(area.height() / size.y);
        let c = Rect::from_center_size(area.center(), size * k);
        p.rect_filled(c.translate(vec2(0.0, 1.5)).expand(1.0), 5.0, Color32::from_black_alpha(40));
        egui::Image::new((tex.id(), c.size())).corner_radius(5.0).paint_at(ui, c);
    }
    let line = |y: f32, text: &str, size: f32, color| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.into(), egui::FontId::proportional(size), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 20.0);
        let g = ui.painter().layout_job(job);
        ui.painter().galley(r.center_bottom() - vec2(g.size().x / 2.0, y + g.size().y / 2.0), g, color);
    };
    line(20.0 + extra, title, 14.5, Color32::from_gray(35));
    if !sub.is_empty() {
        line(18.0, sub, 12.5, MUTED);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
