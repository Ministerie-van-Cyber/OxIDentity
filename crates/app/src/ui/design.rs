//! Design tab: things to add, layers, and the properties of the selection.

use super::*;
use egui::{DragValue, Ui, vec2};
use oxidentity_lang::{l, tr};

impl App {
    pub(super) fn design_tab(&mut self, ui: &mut Ui) {
        egui::Panel::left("tools").frame(panel()).exact_size(216.0).show(ui, |ui| self.tools(ui));
        egui::Panel::right("props").frame(panel()).exact_size(292.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(262.0);
                if self.sel.is_empty() { self.card_props(ui) } else { self.element_props(ui) }
            });
        });
        egui::Panel::bottom("status").frame(bar()).show(ui, |ui| {
            ui.horizontal(|ui| {
                self.side_switch(ui);
                ui.separator();
                self.record_nav(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| self.zoom_controls(ui));
            });
        });
        egui::CentralPanel::default().show(ui, |ui| self.canvas(ui));
    }

    fn tools(&mut self, ui: &mut Ui) {
        heading(ui, l("Toevoegen", "Add"));
        let (w, h) = self.project.size_mm;
        let place = |ew: f32, eh: f32| ((w - ew) / 2.0, (h - eh) / 2.0, ew, eh);
        let wide = |ui: &mut Ui, t: &str| ui.add(egui::Button::new(t).min_size(vec2(92.0, 34.0))).clicked();
        egui::Grid::new("add").num_columns(2).spacing(vec2(8.0, 8.0)).show(ui, |ui| {
            if wide(ui, l("Tekst", "Text")) {
                self.add(Element::new(l("Tekst", "Text"), place(40.0, 8.0), Kind::Text(Text::default())));
                self.focus_text = true;
            }
            ui.scope(|ui| {
                ui.spacing_mut().interact_size.x = 92.0;
                ui.spacing_mut().button_padding.y = 8.0;
                ui.menu_button(l("Veld             ", "Field            "), |ui| {
                    let fields = self.project.fields.clone();
                    hint(ui, l("Wordt per pas ingevuld", "Filled in for each card"));
                    for f in fields {
                        if ui.button(&f).clicked() {
                            let t = Text { text: format!("{{{f}}}"), ..Default::default() };
                            self.add(Element::new(&f, place(40.0, 8.0), Kind::Text(t)));
                        }
                    }
                    ui.separator();
                    for (n, f) in [
                        (l("Datum van vandaag", "Today's date"), "{_date}"),
                        (l("Volgnummer", "Sequence number"), "{_nr:4}"),
                        (l("Chipnummer (UID)", "Chip number (UID)"), "{_uid}"),
                    ] {
                        if ui.button(n).clicked() {
                            let t = Text { text: f.into(), ..Default::default() };
                            self.add(Element::new(n, place(40.0, 8.0), Kind::Text(t)));
                        }
                    }
                });
            });
            ui.end_row();
            if wide(ui, l("Pasfoto", "Portrait")) {
                self.add(Element::new(l("Foto", "Photo"), place(24.0, 30.0), Kind::Image(Image::default())));
            }
            if wide(ui, l("Afbeelding", "Picture")) {
                let f = rfd::FileDialog::new()
                    .add_filter(
                        l("Afbeeldingen", "Pictures"),
                        &["png", "jpg", "jpeg", "bmp", "gif", "webp", "tif", "tiff"],
                    )
                    .pick_file();
                if let Some(f) = f {
                    self.add_image_file(&f);
                }
            }
            ui.end_row();
            if wide(ui, "Barcode") {
                let b = Barcode { symbology: Symbology::Code128, text: self.code_content(), ..Default::default() };
                let mut e = Element::new("Barcode", place(42.0, 10.0), Kind::Barcode(b));
                e.k_panel = true;
                self.add(e);
            }
            if wide(ui, l("QR-code", "QR code")) {
                let mut e = Element::new(
                    l("QR-code", "QR code"),
                    place(20.0, 20.0),
                    Kind::Barcode(Barcode { text: self.code_content(), ..Default::default() }),
                );
                e.k_panel = true;
                self.add(e);
            }
            ui.end_row();
            if wide(ui, l("Vlak", "Rectangle")) {
                self.add(Element::new(l("Vlak", "Rectangle"), place(30.0, 16.0), Kind::Shape(Shape::default())));
            }
            if wide(ui, l("Cirkel", "Circle")) {
                let s = Shape { ellipse: true, ..Default::default() };
                self.add(Element::new(l("Cirkel", "Circle"), place(18.0, 18.0), Kind::Shape(s)));
            }
            ui.end_row();
            if wide(ui, l("Lijn", "Line")) {
                let s = Shape { fill: Some(Fill::Solid(Color::BLACK)), ..Default::default() };
                self.add(Element::new(l("Lijn", "Line"), place(40.0, 0.5), Kind::Shape(s)));
            }
        });
        ui.add_space(4.0);
        ui.scope(|ui| {
            ui.spacing_mut().button_padding.y = 8.0;
            ui.menu_button(l("Echtheidskenmerk in de lak", "Security feature in varnish"), |ui| self.varnish_menu(ui));
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(bold(l("Lagen", "Layers"), 15.0));
            ui.spacing_mut().button_padding.x = 6.0;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let on = !self.sel.is_empty();
                if ui.add_enabled(on, egui::Button::new(l("Omlaag", "Down")).small()).clicked() {
                    self.reorder(false);
                }
                if ui.add_enabled(on, egui::Button::new(l("Omhoog", "Up")).small()).clicked() {
                    self.reorder(true);
                }
            });
        });
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let mut pick = None;
            let sel = self.sel.clone();
            for e in self.side_mut().elements.iter_mut().rev() {
                ui.horizontal(|ui| {
                    let mut show = !e.hidden;
                    if ui.checkbox(&mut show, "").on_hover_text(l("Zichtbaar", "Visible")).changed() {
                        e.hidden = !show;
                    }
                    let mut name = RichText::new(if e.name.is_empty() { l("Onderdeel", "Element") } else { &e.name });
                    if e.locked {
                        name = name.italics().color(MUTED);
                    }
                    let row = egui::Button::selectable(sel.contains(&e.id), name).truncate();
                    let width = ui.available_width();
                    let r = ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
                        ui.set_width(width);
                        ui.add(row)
                    });
                    let r = r.inner;
                    let r = if e.locked { r.on_hover_text(l("Vergrendeld", "Locked")) } else { r };
                    if r.clicked() {
                        pick = Some((e.id, ui.input(|i| i.modifiers.shift || i.modifiers.command)));
                    }
                });
            }
            if let Some((id, more)) = pick {
                if !more {
                    self.sel.clear();
                }
                self.sel.insert(id);
            }
        });
    }

    /// Patterns for the clear varnish, which show when the card is tilted.
    fn varnish_menu(&mut self, ui: &mut Ui) {
        hint(ui, l("Zichtbaar als u de pas kantelt", "Shows when the card is tilted"));
        let (w, h) = self.project.size_mm;
        let s = 300.0 / 25.4;
        let (pw, ph) = ((w * s) as u32, (h * s) as u32);
        let mut art = None;
        if ui.button(l("Golflijnen", "Rolling lines")).clicked() {
            art = Some((l("Golven in de lak", "Lines in the varnish"), art::waves(pw, ph, 26.0, 5.0, Color::BLACK)));
        }
        if ui.button(l("Vissen", "Fish")).clicked() {
            let fish = art::fish(270, Color::BLACK);
            art = Some((l("Vissen in de lak", "Fish in the varnish"), art::repeat(&fish, pw, ph, 100.0)));
        }
        if ui.button("Nietje").clicked() {
            let name = l("Nietjes in de lak", "Nietjes in the varnish");
            art = Some((name, art::repeat(&art::nietje(), pw, ph, 112.0)));
        }
        if ui.button(l("Eigen logo herhalen…", "Repeat your logo…")).clicked()
            && let Some(f) = rfd::FileDialog::new()
                .add_filter(l("Afbeeldingen", "Pictures"), &["png", "jpg", "jpeg", "bmp", "gif", "webp", "tif", "tiff"])
                .pick_file()
        {
            match std::fs::read(&f).map_err(Error::from).and_then(|b| art::from_file(&b)) {
                Ok(logo) => art = Some((l("Logo in de lak", "Logo in the varnish"), art::repeat(&logo, pw, ph, 130.0))),
                Err(e) => self.error(e),
            }
        }
        if ui.button(l("Tekst of veld", "Text or field")).clicked() {
            let text = self.project.fields.first().map_or("OxIDentity".into(), |f| format!("{{{f}}}"));
            let t = Text { text, size_pt: 26.0, bold: true, align: HAlign::Center, ..Default::default() };
            let b = (w * 0.1, h / 2.0 - 7.0, w * 0.8, 14.0);
            let e = Element::new(l("Tekst in de lak", "Text in the varnish"), b, Kind::Text(t));
            self.add(Element { overlay: true, ..e });
        }
        if let Some((name, pix)) = art {
            match art::embed(&mut self.project.assets, &pix) {
                Ok(id) => {
                    let i = Image { source: ImageSource::Asset(id), fit: Fit::Stretch, ..Default::default() };
                    let e = Element::new(name, (0.0, 0.0, w, h), Kind::Image(i));
                    self.add(Element { overlay: true, ..e });
                }
                Err(e) => self.error(e),
            }
        }
    }

    /// Sensible default content for a new code: a number column if there is one.
    fn code_content(&self) -> String {
        let f = self.project.fields.iter().find(|f| {
            let l = f.to_lowercase();
            l.contains("nummer") || l.contains("code") || l == "id" || l == "nr"
        });
        format!("{{{}}}", f.map_or(l("Nummer", "Number"), |f| f))
    }

    pub(super) fn add_image_file(&mut self, f: &Path) {
        let res = std::fs::read(f).map_err(Error::from).and_then(|b| {
            let (img, _) = assets::decode(&b)?;
            Ok((self.project.assets.add_image(&b)?, img.width() as f32 / img.height() as f32))
        });
        match res {
            Ok((id, ratio)) => {
                let (cw, ch) = self.project.size_mm;
                // A picture shaped like the card is almost always a background.
                let bg = (ratio / (cw / ch) - 1.0).abs() < 0.05;
                let (w, h) = if bg {
                    (cw, ch)
                } else {
                    let k = (cw * 0.4 / ratio).min(ch * 0.4);
                    (k * ratio, k)
                };
                let i = Image {
                    source: ImageSource::Asset(id),
                    fit: if bg { Fit::Cover } else { Fit::Contain },
                    ..Default::default()
                };
                let name = f.file_stem().unwrap_or_default().to_string_lossy();
                self.add(Element::new(&name, ((cw - w) / 2.0, (ch - h) / 2.0, w, h), Kind::Image(i)));
                if bg {
                    let e = self.side_mut().elements.pop().unwrap();
                    self.side_mut().elements.insert(0, e);
                }
            }
            Err(e) => self.error(e),
        }
    }

    fn card_props(&mut self, ui: &mut Ui) {
        heading(ui, l("Kaart", "Card"));
        let presets = [
            (l("CR80 (gewone pas)", "CR80 (standard card)"), CR80_MM),
            (l("CR79 (plakpas)", "CR79 (adhesive card)"), (83.9, 51.0)),
            (l("CR100 (groot)", "CR100 (large)"), (98.5, 67.0)),
        ];
        let (w, h) = self.project.size_mm;
        let portrait = h > w;
        let long = (w.max(h), w.min(h));
        let is = |s: (f32, f32)| (s.0 - long.0).abs() < 0.05 && (s.1 - long.1).abs() < 0.05;
        let label = presets.iter().find(|p| is(p.1)).map_or(l("Eigen formaat", "Custom size"), |p| p.0);
        egui::ComboBox::from_id_salt("size").selected_text(label).width(200.0).show_ui(ui, |ui| {
            for (n, s) in presets {
                if ui.selectable_label(is(s), n).clicked() {
                    self.project.size_mm = if portrait { (s.1, s.0) } else { s };
                }
            }
        });
        ui.horizontal(|ui| {
            if ui.selectable_label(!portrait, l("Liggend", "Landscape")).clicked() && portrait {
                self.project.size_mm = (h, w);
            }
            if ui.selectable_label(portrait, l("Staand", "Portrait")).clicked() && !portrait {
                self.project.size_mm = (h, w);
            }
        });
        ui.horizontal(|ui| {
            for (n, v) in [(l("B", "W"), &mut self.project.size_mm.0), ("H", &mut self.project.size_mm.1)] {
                ui.label(n);
                ui.add(DragValue::new(v).range(20.0..=MAX_CARD_MM).speed(0.1).max_decimals(2).suffix(" mm"));
            }
        });
        heading(ui, l("Achtergrond", "Background"));
        fill_ui(ui, &mut self.side_mut().background);
        if self.back && ui.button(l("Achterkant verwijderen", "Delete back")).clicked() {
            self.project.back = None;
            self.back = false;
        }
        if self.side().has_overlay() {
            heading(ui, l("Laklaag", "Varnish"));
            let v = &mut self.side_mut().varnish_only_pattern;
            ui.radio_value(v, false, l("Overal, behalve het patroon", "Everywhere except the pattern"));
            ui.radio_value(v, true, l("Alleen het patroon", "Only the pattern"));
            hint(
                ui,
                l(
                    "De lak beschermt de print. Zonder lak slijt een pas sneller.",
                    "The varnish protects the print. Without it a card wears faster.",
                ),
            );
        }
        heading(ui, "Tips");
        hint(
            ui,
            l(
                "Dubbelklik op tekst om die te wijzigen. Sleep een logo of foto vanuit een map op de kaart. Met Alt ingedrukt sleept u zonder uitlijnen.",
                "Double-click text to change it. Drop a logo or photo from a folder on the card. Hold Alt to drag without snapping.",
            ),
        );
        heading(ui, l("Magneetstrip", "Magnetic stripe"));
        hint(
            ui,
            l("Leeg laten als de pas geen magneetstrip heeft.", "Leave empty if the card has no magnetic stripe."),
        );
        for (i, t) in self.project.mag.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.label(tr!("Spoor {}", "Track {}", i + 1));
                ui.add(
                    egui::TextEdit::singleline(t)
                        .hint_text([l("{Naam|upper}", "{Name|upper}"), l("{Nummer}", "{Number}"), ""][i]),
                );
            });
        }
    }

    fn element_props(&mut self, ui: &mut Ui) {
        if self.sel.len() > 1 {
            heading(ui, &tr!("{} onderdelen", "{} elements", self.sel.len()));
            self.align_buttons(ui);
            if ui.button(l("Verwijderen", "Delete")).clicked() {
                self.delete();
            }
            return;
        }
        let id = *self.sel.first().unwrap();
        let fields = self.project.fields.clone();
        let back = self.back;
        let side =
            if back { self.project.back.as_mut().unwrap_or(&mut self.project.front) } else { &mut self.project.front };
        let Some(e) = side.elements.iter_mut().find(|e| e.id == id) else {
            self.sel.clear();
            return;
        };
        ui.add(
            egui::TextEdit::singleline(&mut e.name)
                .hint_text(l("Naam van de laag", "Layer name"))
                .desired_width(f32::INFINITY),
        );

        let focus = std::mem::take(&mut self.focus_text);
        let mut new_picture = None;
        match &mut e.kind {
            Kind::Text(t) => {
                heading(ui, l("Tekst", "Text"));
                let r = ui.add(egui::TextEdit::multiline(&mut t.text).desired_rows(2).desired_width(f32::INFINITY));
                if focus {
                    r.request_focus();
                }
                field_menu(ui, &fields, &mut t.text);
                font_picker(ui, &self.families, &mut self.font_filter, &mut t.font);
                ui.horizontal(|ui| {
                    ui.add(DragValue::new(&mut t.size_pt).range(3.0..=200.0).speed(0.2).max_decimals(1).suffix(" pt"));
                    ui.toggle_value(&mut t.bold, RichText::new(l("Vet", "Bold")).strong());
                    ui.toggle_value(&mut t.italic, RichText::new(l("Cursief", "Italic")).italics());
                    color_ui(ui, &mut t.color);
                });
                ui.horizontal(|ui| {
                    for (a, n) in [
                        (HAlign::Left, l("Links", "Left")),
                        (HAlign::Center, l("Midden", "Middle")),
                        (HAlign::Right, l("Rechts", "Right")),
                    ] {
                        ui.selectable_value(&mut t.align, a, n);
                    }
                });
                ui.horizontal(|ui| {
                    for (a, n) in [
                        (VAlign::Top, l("Boven", "Top")),
                        (VAlign::Middle, l("Midden", "Middle")),
                        (VAlign::Bottom, l("Onder", "Bottom")),
                    ] {
                        ui.selectable_value(&mut t.valign, a, n);
                    }
                });
                ui.checkbox(&mut t.autofit, l("Lange tekst kleiner maken", "Shrink long text"));
                ui.checkbox(&mut t.wrap, l("Meerdere regels", "Multiple lines"));
            }
            Kind::Image(i) => {
                heading(ui, l("Afbeelding", "Picture"));
                let mut from_field = matches!(i.source, ImageSource::Field(_));
                ui.horizontal(|ui| {
                    if ui.radio_value(&mut from_field, true, l("Per persoon", "Per person")).clicked()
                        && matches!(i.source, ImageSource::Asset(_))
                    {
                        i.source = ImageSource::Field(l("Foto", "Photo").into());
                    }
                    if ui.radio(!from_field, l("Vast", "Fixed")).clicked() {
                        new_picture = Some(());
                    }
                });
                if let ImageSource::Field(f) = &mut i.source {
                    egui::ComboBox::from_label(l("kolom", "column")).selected_text(f.clone()).show_ui(ui, |ui| {
                        for x in &fields {
                            ui.selectable_value(f, x.clone(), x);
                        }
                    });
                } else if ui.button(l("Andere afbeelding…", "Another picture…")).clicked() {
                    new_picture = Some(());
                }
                ui.horizontal(|ui| {
                    for (f, n) in [
                        (Fit::Cover, l("Vullen", "Fill")),
                        (Fit::Contain, l("Passend", "Fit")),
                        (Fit::Stretch, l("Uitrekken", "Stretch")),
                    ] {
                        ui.selectable_value(&mut i.fit, f, n);
                    }
                });
                ui.checkbox(&mut i.ellipse, l("Rond", "Round"));
                if !i.ellipse {
                    ui.checkbox(&mut i.arch, l("Boog aan de bovenkant", "Arched top"));
                }
                if !i.ellipse && !i.arch {
                    mm(ui, l("Ronde hoeken", "Rounded corners"), &mut i.radius, 0.0..=40.0);
                }
                ui.horizontal(|ui| {
                    mm(ui, l("Rand", "Border"), &mut i.stroke_mm, 0.0..=10.0);
                    color_ui(ui, &mut i.stroke);
                });
                ui.checkbox(&mut i.grayscale, l("Grijstinten", "Greyscale"));
            }
            Kind::Barcode(b) => {
                heading(ui, "Barcode");
                egui::ComboBox::from_id_salt("symbology").width(200.0).selected_text(b.symbology.label()).show_ui(
                    ui,
                    |ui| {
                        for (s, n) in Symbology::ALL {
                            ui.selectable_value(&mut b.symbology, s, n);
                        }
                    },
                );
                let r = ui.add(egui::TextEdit::singleline(&mut b.text).desired_width(f32::INFINITY));
                if focus {
                    r.request_focus();
                }
                field_menu(ui, &fields, &mut b.text);
                if !b.symbology.is_2d() {
                    ui.checkbox(&mut b.show_text, l("Inhoud eronder zetten", "Show content below"));
                }
                ui.horizontal(|ui| {
                    ui.label(l("Kleur", "Colour"));
                    color_ui(ui, &mut b.color);
                    let mut on = b.background.is_some();
                    if ui.checkbox(&mut on, l("Achtergrond", "Background")).changed() {
                        b.background = on.then_some(Color::WHITE);
                    }
                    if let Some(c) = &mut b.background {
                        color_ui(ui, c);
                    }
                });
            }
            Kind::Shape(s) => {
                heading(ui, l("Vorm", "Shape"));
                let mut on = s.fill.is_some();
                if ui.checkbox(&mut on, l("Vulling", "Fill")).changed() {
                    s.fill = on.then_some(Fill::Solid(Color::hex(0x1F6F78)));
                }
                if let Some(f) = &mut s.fill {
                    fill_ui(ui, f);
                }
                ui.horizontal(|ui| {
                    mm(ui, l("Rand", "Border"), &mut s.stroke_mm, 0.0..=10.0);
                    color_ui(ui, &mut s.stroke);
                });
                if !s.ellipse {
                    mm(ui, l("Ronde hoeken", "Rounded corners"), &mut s.radius, 0.0..=40.0);
                }
            }
        }

        heading(ui, l("Positie", "Position"));
        egui::Grid::new("pos").num_columns(4).show(ui, |ui| {
            let m = MAX_CARD_MM;
            let v = |ui: &mut Ui, n: &str, x: &mut f32, r| {
                ui.label(n);
                ui.add(DragValue::new(x).range(r).speed(0.1).max_decimals(2).suffix(" mm"));
            };
            v(ui, "X", &mut e.x, -m..=m);
            v(ui, "Y", &mut e.y, -m..=m);
            ui.end_row();
            v(ui, l("B", "W"), &mut e.w, 0.1..=m);
            v(ui, "H", &mut e.h, 0.1..=m);
            ui.end_row();
        });
        ui.horizontal(|ui| {
            ui.label(l("Draaien", "Rotate"));
            ui.add(DragValue::new(&mut e.rotation).range(-360.0..=360.0).speed(0.5).max_decimals(1).suffix("°"));
            if ui.button(l("Kwartslag", "Quarter turn")).clicked() {
                e.rotation = (e.rotation + 90.0).rem_euclid(360.0);
            }
        });
        if !e.k_panel && !e.overlay {
            ui.add(
                egui::Slider::new(&mut e.opacity, 0.0..=1.0)
                    .text(l("Dekking", "Opacity"))
                    .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
            );
        }
        ui.checkbox(&mut e.locked, l("Vergrendelen", "Lock"));
        ui.checkbox(&mut e.overlay, l("In de laklaag", "In the varnish")).on_hover_text(l(
            "Komt niet in kleur op de pas, maar in de doorzichtige lak. Zichtbaar als u de pas kantelt.",
            "Not printed in colour but in the clear varnish. Shows when the card is tilted.",
        ));
        if !e.overlay {
            ui.checkbox(&mut e.k_panel, l("Zwart uit het K-paneel", "Black from the K panel")).on_hover_text(l(
            "Zuiver zwart zonder zachte randen, zodat de driver het zwarte lint gebruikt. Scherper en beter scanbaar.",
            "Pure black without soft edges, so the driver uses the black ribbon. Sharper and easier to scan.",
            ));
        }

        heading(ui, l("Alleen tonen als", "Only show if"));
        let mut on = e.condition.is_some();
        let first = fields.first().cloned().unwrap_or_default();
        if ui.checkbox(&mut on, l("Voorwaarde gebruiken", "Use a condition")).changed() {
            e.condition = on.then(|| Condition { field: first, op: CondOp::Equals, value: String::new() });
        }
        if let Some(c) = &mut e.condition {
            egui::ComboBox::from_id_salt("cond-field").selected_text(c.field.clone()).show_ui(ui, |ui| {
                for f in &fields {
                    ui.selectable_value(&mut c.field, f.clone(), f);
                }
            });
            let ops = [
                (CondOp::Equals, l("is gelijk aan", "equals")),
                (CondOp::NotEquals, l("is niet gelijk aan", "does not equal")),
                (CondOp::Empty, l("is leeg", "is empty")),
                (CondOp::NotEmpty, l("is ingevuld", "is filled in")),
            ];
            let cur = ops.iter().find(|o| o.0 == c.op).unwrap().1;
            egui::ComboBox::from_id_salt("cond-op").selected_text(cur).show_ui(ui, |ui| {
                for (o, n) in ops {
                    ui.selectable_value(&mut c.op, o, n);
                }
            });
            if matches!(c.op, CondOp::Equals | CondOp::NotEquals) {
                ui.text_edit_singleline(&mut c.value);
            }
        }

        heading(ui, l("Uitlijnen op de kaart", "Align to the card"));
        self.align_buttons(ui);
        ui.horizontal(|ui| {
            if ui.button(l("Dupliceren", "Duplicate")).clicked() {
                self.copy();
                self.paste();
            }
            if ui.button(l("Verwijderen", "Delete")).clicked() {
                self.delete();
            }
        });
        if new_picture.is_some() {
            self.replace_picture(id);
        }
    }

    fn replace_picture(&mut self, id: u64) {
        let f = rfd::FileDialog::new()
            .add_filter(l("Afbeeldingen", "Pictures"), &["png", "jpg", "jpeg", "bmp", "gif", "webp", "tif", "tiff"])
            .pick_file();
        let Some(f) = f else { return };
        match std::fs::read(&f).map_err(Error::from).and_then(|b| self.project.assets.add_image(&b)) {
            Ok(a) => {
                if let Some(Kind::Image(i)) =
                    self.side_mut().elements.iter_mut().find(|e| e.id == id).map(|e| &mut e.kind)
                {
                    i.source = ImageSource::Asset(a);
                }
            }
            Err(e) => self.error(e),
        }
    }

    /// One element aligns to the card, several align to each other.
    fn align_buttons(&mut self, ui: &mut Ui) {
        let sel: Vec<&Element> = self.side().elements.iter().filter(|e| self.sel.contains(&e.id)).collect();
        let (x0, y0, x1, y1) = if sel.len() > 1 {
            sel.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |b, e| {
                (b.0.min(e.x), b.1.min(e.y), b.2.max(e.x + e.w), b.3.max(e.y + e.h))
            })
        } else {
            (0.0, 0.0, self.project.size_mm.0, self.project.size_mm.1)
        };
        for (vertical, names) in [
            (false, [l("Links", "Left"), l("Midden", "Middle"), l("Rechts", "Right")]),
            (true, [l("Boven", "Top"), l("Midden", "Middle"), l("Onder", "Bottom")]),
        ] {
            ui.horizontal(|ui| {
                for (i, n) in names.into_iter().enumerate() {
                    if ui.button(n).clicked() {
                        let k = i as f32 / 2.0;
                        self.each_selected(|e| {
                            if vertical {
                                e.y = y0 + (y1 - y0 - e.h) * k;
                            } else {
                                e.x = x0 + (x1 - x0 - e.w) * k;
                            }
                        });
                    }
                }
            });
        }
    }
}

fn mm(ui: &mut Ui, label: &str, v: &mut f32, r: std::ops::RangeInclusive<f32>) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(DragValue::new(v).range(r).speed(0.05).max_decimals(2).suffix(" mm"));
    });
}

fn color_ui(ui: &mut Ui, c: &mut Color) {
    ui.color_edit_button_srgba_unmultiplied(&mut c.0);
}

fn fill_ui(ui: &mut Ui, f: &mut Fill) {
    ui.horizontal(|ui| {
        let solid = matches!(f, Fill::Solid(_));
        if ui.selectable_label(solid, l("Effen", "Solid")).clicked()
            && let Fill::Gradient { from, .. } = *f
        {
            *f = Fill::Solid(from);
        }
        if ui.selectable_label(!solid, l("Verloop", "Gradient")).clicked()
            && let Fill::Solid(c) = *f
        {
            *f = Fill::Gradient { from: c, to: Color::hex(0x9CC5BD), angle: 45.0 };
        }
        match f {
            Fill::Solid(c) => color_ui(ui, c),
            Fill::Gradient { from, to, .. } => {
                color_ui(ui, from);
                color_ui(ui, to);
            }
        }
    });
    if let Fill::Gradient { angle, .. } = f {
        ui.add(egui::Slider::new(angle, 0.0..=360.0).text(l("Hoek", "Angle")).suffix("°").fixed_decimals(0));
    }
}

pub(super) fn field_menu(ui: &mut Ui, fields: &[String], text: &mut String) {
    ui.menu_button(l("Veld invoegen", "Insert field"), |ui| {
        for f in fields {
            if ui.button(f).clicked() {
                text.push_str(&format!("{{{f}}}"));
            }
        }
        ui.separator();
        for (n, f) in [
            (l("Datum van vandaag", "Today's date"), "{_date}"),
            (l("Volgnummer", "Sequence number"), "{_nr:4}"),
            (l("Chipnummer (UID)", "Chip number (UID)"), "{_uid}"),
        ] {
            if ui.button(n).clicked() {
                text.push_str(f);
            }
        }
    });
}

fn font_picker(ui: &mut Ui, families: &[String], filter: &mut String, font: &mut String) {
    let known = families.iter().any(|f| f == font);
    let label = if known { font.clone() } else { tr!("{font} (niet geïnstalleerd)", "{font} (not installed)") };
    egui::ComboBox::from_id_salt("font")
        .selected_text(label)
        .width(220.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            ui.add(egui::TextEdit::singleline(filter).hint_text(l("Zoek lettertype", "Search font")));
            let l = filter.to_lowercase();
            for f in families.iter().filter(|f| f.to_lowercase().contains(&l)).take(300) {
                if ui.selectable_label(f == font, f).clicked() {
                    *font = f.clone();
                    ui.close();
                }
            }
        });
}
