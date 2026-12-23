//! The card on screen: drawing, selecting, dragging and snapping.

use super::*;
use egui::{Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, Vec2, pos2, vec2};
use oxidentity_core::render::Card;
use oxidentity_core::render::Pixmap;
use oxidentity_lang::l;

#[derive(PartialEq)]
struct Drawn {
    side: Side,
    size: (f32, f32),
    record: Option<Record>,
    number: usize,
    scale: f32,
    assets: usize,
}

enum Drag {
    Move { start: Pos2, orig: Vec<(u64, f32, f32)> },
    Resize { hx: f32, hy: f32, start: Pos2, orig: Element },
    Rotate { id: u64 },
}

#[derive(Default)]
pub struct Canvas {
    tex: Option<TextureHandle>,
    drawn: Option<Drawn>,
    drag: Option<Drag>,
    guides: Vec<(bool, f32)>,
    /// 1.0 fits the card in the window.
    zoom: f32,
}

impl Canvas {
    pub fn reset(&mut self) {
        *self = Canvas { zoom: 1.0, ..Default::default() };
    }
}

pub fn to_image(p: &Pixmap) -> egui::ColorImage {
    egui::ColorImage::from_rgba_premultiplied([p.width() as usize, p.height() as usize], p.data())
}

fn rot(v: Vec2, deg: f32) -> Vec2 {
    let (s, c) = deg.to_radians().sin_cos();
    vec2(v.x * c - v.y * s, v.x * s + v.y * c)
}

fn center(e: &Element) -> Pos2 {
    pos2(e.x + e.w / 2.0, e.y + e.h / 2.0)
}

/// Point in element coordinates relative to its centre.
fn local(e: &Element, p: Pos2) -> Vec2 {
    rot(p - center(e), -e.rotation)
}

fn inside(e: &Element, p: Pos2, slack: f32) -> bool {
    let l = local(e, p);
    l.x.abs() <= e.w / 2.0 + slack && l.y.abs() <= e.h / 2.0 + slack
}

const HANDLES: [(f32, f32); 8] = [(-1., -1.), (0., -1.), (1., -1.), (1., 0.), (1., 1.), (0., 1.), (-1., 1.), (-1., 0.)];

impl App {
    /// Texture of the visible side for the current record.
    pub(super) fn card_texture(&mut self, ctx: &egui::Context, px_per_mm: f32) -> egui::TextureId {
        let want = Drawn {
            side: self.side().clone(),
            size: self.project.size_mm,
            record: self.current().cloned(),
            number: self.record + 1,
            scale: px_per_mm,
            assets: self.project.assets.len(),
        };
        if self.canvas.drawn.as_ref() != Some(&want) || self.canvas.tex.is_none() {
            let card = Card { record: want.record.as_ref(), number: want.number, preview: true };
            let pix = self.renderer.side(&self.project, &want.side, card, px_per_mm);
            let img = to_image(&pix);
            match &mut self.canvas.tex {
                Some(t) => t.set(img, Default::default()),
                None => self.canvas.tex = Some(ctx.load_texture("card", img, Default::default())),
            }
            self.canvas.drawn = Some(want);
        }
        self.canvas.tex.as_ref().unwrap().id()
    }

    /// Draw the card centred in `area` without editing.
    pub(super) fn show_card(&mut self, ui: &egui::Ui, area: Rect, zoom: f32) -> (Rect, f32) {
        let (w, h) = self.project.size_mm;
        let fit = ((area.width() - 80.0) / w).min((area.height() - 80.0) / h).max(1.0);
        let scale = (fit.min(11.0) * zoom).clamp(1.0, 40.0);
        let card = Rect::from_center_size(area.center(), vec2(w, h) * scale);
        let ppp = ui.ctx().pixels_per_point();
        let tex = self.card_texture(ui.ctx(), scale * ppp);
        let round = 3.18 * scale;
        for i in 1..=4 {
            ui.painter().rect_filled(
                card.translate(vec2(0.0, i as f32)).expand(i as f32),
                round,
                Color32::from_black_alpha(9),
            );
        }
        egui::Image::new((tex, card.size())).corner_radius(round).paint_at(ui, card);
        (card, scale)
    }

    pub(super) fn canvas(&mut self, ui: &mut egui::Ui) {
        if self.canvas.zoom == 0.0 {
            self.canvas.zoom = 1.0;
        }
        let area = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(area, Sense::click_and_drag());
        ui.set_clip_rect(area);
        if resp.hovered() {
            let z = ui.input(|i| i.zoom_delta() * (1.0 + i.smooth_scroll_delta().y * 0.002));
            self.canvas.zoom = (self.canvas.zoom * z).clamp(0.3, 6.0);
        }
        let (card, scale) = self.show_card(ui, area, self.canvas.zoom);
        let to_mm = |p: Pos2| pos2((p.x - card.min.x) / scale, (p.y - card.min.y) / scale);
        let to_px = |p: Pos2| card.min + vec2(p.x, p.y) * scale;
        let slack = 5.0 / scale;

        let handle_pos =
            |e: &Element, hx: f32, hy: f32| to_px(center(e) + rot(vec2(hx * e.w / 2.0, hy * e.h / 2.0), e.rotation));
        let rot_pos = |e: &Element| handle_pos(e, 0.0, -1.0) + rot(vec2(0.0, -24.0), e.rotation);
        let single = |app: &App| -> Option<Element> {
            let id = *app.sel.first().filter(|_| app.sel.len() == 1)?;
            app.side().elements.iter().find(|e| e.id == id && !e.locked).cloned()
        };
        // Topmost element first; locked ones do not get in the way.
        let hit = |app: &App, p: Pos2| {
            app.side().elements.iter().rev().find(|e| !e.locked && !e.hidden && inside(e, p, slack)).map(|e| e.id)
        };
        let near = |a: Pos2, b: Pos2| a.distance(b) < 9.0;

        // ------------------------------------------------ interaction
        let origin = ui.input(|i| i.pointer.press_origin());
        if let (true, Some(o)) = (resp.drag_started(), origin) {
            let p = to_mm(o);
            let one = single(self);
            let handle = one.as_ref().and_then(|e| HANDLES.into_iter().find(|(x, y)| near(o, handle_pos(e, *x, *y))));
            self.canvas.drag = if let Some(e) = one.as_ref().filter(|e| near(o, rot_pos(e))) {
                Some(Drag::Rotate { id: e.id })
            } else if let (Some(e), Some((hx, hy))) = (one, handle) {
                Some(Drag::Resize { hx, hy, start: p, orig: e })
            } else {
                let on_sel =
                    self.side().elements.iter().any(|e| self.sel.contains(&e.id) && !e.locked && inside(e, p, slack));
                if !on_sel {
                    self.sel = hit(self, p).into_iter().collect();
                }
                let orig: Vec<_> = self
                    .side()
                    .elements
                    .iter()
                    .filter(|e| self.sel.contains(&e.id) && !e.locked)
                    .map(|e| (e.id, e.x, e.y))
                    .collect();
                (!orig.is_empty()).then_some(Drag::Move { start: p, orig })
            };
        }
        self.canvas.guides.clear();
        if let (true, Some(p)) = (resp.dragged(), resp.interact_pointer_pos()) {
            let (shift, alt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
            self.drag(to_mm(p), shift, !alt, 6.0 / scale);
        }
        if resp.drag_stopped() {
            self.canvas.drag = None;
        }
        if let (true, Some(p)) = (resp.clicked(), resp.interact_pointer_pos()) {
            let h = hit(self, to_mm(p));
            if ui.input(|i| i.modifiers.shift || i.modifiers.command) {
                if let Some(h) = h
                    && !self.sel.remove(&h)
                {
                    self.sel.insert(h);
                }
            } else {
                self.sel = h.into_iter().collect();
            }
        }
        if resp.double_clicked() {
            self.focus_text = !self.sel.is_empty();
        }
        resp.context_menu(|ui| {
            if self.sel.is_empty() {
                hint(ui, l("Selecteer eerst een onderdeel", "Select an element first"));
                return;
            }
            if ui.button(l("Dupliceren", "Duplicate")).clicked() {
                self.copy();
                self.paste();
            }
            if ui.button(l("Naar voren", "Bring forward")).clicked() {
                self.reorder(true);
            }
            if ui.button(l("Naar achteren", "Send backward")).clicked() {
                self.reorder(false);
            }
            if ui.button(l("Verwijderen", "Delete")).clicked() {
                self.delete();
            }
        });

        // ---------------------------------------------------- overlays
        let p = ui.painter();
        let frame = |e: &Element, s: Stroke| {
            let c = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)].map(|(x, y)| handle_pos(e, x, y));
            for i in 0..4 {
                p.line_segment([c[i], c[(i + 1) % 4]], s);
            }
        };
        let hover = resp.hover_pos().filter(|_| self.canvas.drag.is_none());
        if let Some(id) = hover.and_then(|h| hit(self, to_mm(h)))
            && let Some(e) = self.side().elements.iter().find(|e| e.id == id)
        {
            frame(e, Stroke::new(1.0, ACCENT.gamma_multiply(0.6)));
        }
        for e in self.side().elements.iter().filter(|e| self.sel.contains(&e.id)) {
            frame(e, Stroke::new(1.5, if e.locked { MUTED } else { ACCENT }));
        }
        if let Some(e) = single(self) {
            p.line_segment([handle_pos(&e, 0.0, -1.0), rot_pos(&e)], Stroke::new(1.0, ACCENT));
            p.circle(rot_pos(&e), 5.5, Color32::WHITE, Stroke::new(1.5, ACCENT));
            for (x, y) in HANDLES {
                let r = Rect::from_center_size(handle_pos(&e, x, y), Vec2::splat(9.0));
                p.rect(r, 2.0, Color32::WHITE, Stroke::new(1.5, ACCENT), StrokeKind::Inside);
            }
            if let Some(h) = hover {
                if near(h, rot_pos(&e)) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                } else if let Some((x, y)) = HANDLES.into_iter().find(|(x, y)| near(h, handle_pos(&e, *x, *y))) {
                    let a = rot(vec2(x, y), e.rotation).angle().to_degrees().rem_euclid(180.0);
                    ui.ctx().set_cursor_icon(match a {
                        a if !(22.5..157.5).contains(&a) => egui::CursorIcon::ResizeHorizontal,
                        a if a < 67.5 => egui::CursorIcon::ResizeNwSe,
                        a if a < 112.5 => egui::CursorIcon::ResizeVertical,
                        _ => egui::CursorIcon::ResizeNeSw,
                    });
                } else if inside(&e, to_mm(h), slack) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
                }
            }
        }
        let guide = Stroke::new(1.0, Color32::from_rgb(0xE0, 0x3E, 0x7A));
        for (vertical, at) in &self.canvas.guides {
            if *vertical {
                let x = card.min.x + at * scale;
                p.vline(x, card.y_range().expand(12.0), guide);
            } else {
                let y = card.min.y + at * scale;
                p.hline(card.x_range().expand(12.0), y, guide);
            }
        }
    }

    fn drag(&mut self, p: Pos2, shift: bool, snap: bool, reach: f32) {
        let Some(drag) = self.canvas.drag.take() else { return };
        match &drag {
            Drag::Move { start, orig } => {
                let mut d = p - *start;
                if shift {
                    if d.x.abs() > d.y.abs() { d.y = 0.0 } else { d.x = 0.0 }
                }
                if snap {
                    d = self.snap(orig, d, reach);
                }
                for (id, x, y) in orig {
                    if let Some(e) = self.side_mut().elements.iter_mut().find(|e| e.id == *id) {
                        (e.x, e.y) = (x + d.x, y + d.y);
                    }
                }
            }
            Drag::Resize { hx, hy, start, orig } => {
                let d = rot(p - *start, -orig.rotation);
                let mut w = (orig.w + d.x * hx).max(0.5);
                let mut h = (orig.h + d.y * hy).max(0.5);
                // Corners of pictures and 2D codes keep their proportions.
                let fixed = match &orig.kind {
                    Kind::Image(_) => true,
                    Kind::Barcode(b) => b.symbology.is_2d(),
                    _ => false,
                };
                if fixed != shift && *hx != 0.0 && *hy != 0.0 {
                    let k = (w / orig.w).max(h / orig.h);
                    (w, h) = (orig.w * k, orig.h * k);
                }
                // The side opposite the handle stays where it is.
                let c = center(orig) + rot(vec2(hx * (w - orig.w), hy * (h - orig.h)) / 2.0, orig.rotation);
                if let Some(e) = self.side_mut().elements.iter_mut().find(|e| e.id == orig.id) {
                    (e.w, e.h, e.x, e.y) = (w, h, c.x - w / 2.0, c.y - h / 2.0);
                }
            }
            Drag::Rotate { id } => {
                if let Some(e) = self.side_mut().elements.iter_mut().find(|e| e.id == *id) {
                    let v = p - center(e);
                    let mut a = v.angle().to_degrees() + 90.0;
                    let step = if shift { 15.0 } else { 1.0 };
                    a = (a / step).round() * step;
                    let quarter = (a / 90.0).round() * 90.0;
                    if (a - quarter).abs() < 4.0 {
                        a = quarter;
                    }
                    e.rotation = a.rem_euclid(360.0);
                }
            }
        }
        self.canvas.drag = Some(drag);
    }

    /// Pull a move towards card edges, the centre and other elements.
    fn snap(&mut self, orig: &[(u64, f32, f32)], d: Vec2, reach: f32) -> Vec2 {
        let side = self.side();
        let moving = |id: u64| orig.iter().any(|o| o.0 == id);
        let mut b = Rect::NOTHING;
        for (id, x, y) in orig {
            if let Some(e) = side.elements.iter().find(|e| e.id == *id) {
                b = b.union(Rect::from_min_size(pos2(*x, *y), vec2(e.w, e.h)));
            }
        }
        let b = b.translate(d);
        let (w, h) = self.project.size_mm;
        let mut xs = vec![0.0, w / 2.0, w];
        let mut ys = vec![0.0, h / 2.0, h];
        for e in side.elements.iter().filter(|e| !moving(e.id) && !e.hidden && e.rotation % 180.0 == 0.0) {
            xs.extend([e.x, e.x + e.w / 2.0, e.x + e.w]);
            ys.extend([e.y, e.y + e.h / 2.0, e.y + e.h]);
        }
        let best = |edges: [f32; 3], targets: &[f32]| {
            targets
                .iter()
                .flat_map(|t| edges.map(|e| (t - e, *t)))
                .filter(|(d, _)| d.abs() < reach)
                .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
        };
        let mut out = d;
        let mut guides = vec![];
        if let Some((dx, at)) = best([b.min.x, b.center().x, b.max.x], &xs) {
            out.x += dx;
            guides.push((true, at));
        }
        if let Some((dy, at)) = best([b.min.y, b.center().y, b.max.y], &ys) {
            out.y += dy;
            guides.push((false, at));
        }
        self.canvas.guides = guides;
        out
    }

    pub(super) fn reorder(&mut self, front: bool) {
        let sel = self.sel.clone();
        let v = &mut self.side_mut().elements;
        let on = |e: &Element| sel.contains(&e.id);
        if front {
            for i in (0..v.len().saturating_sub(1)).rev() {
                if on(&v[i]) && !on(&v[i + 1]) {
                    v.swap(i, i + 1);
                }
            }
        } else {
            for i in 1..v.len() {
                if on(&v[i]) && !on(&v[i - 1]) {
                    v.swap(i, i - 1);
                }
            }
        }
    }

    pub(super) fn zoom_controls(&mut self, ui: &mut egui::Ui) {
        if ui.button("−").on_hover_text(l("Uitzoomen", "Zoom out")).clicked() {
            self.canvas.zoom = (self.canvas.zoom / 1.2).max(0.3);
        }
        if ui.button(l("Passend", "Fit")).clicked() {
            self.canvas.zoom = 1.0;
        }
        if ui.button("+").on_hover_text(l("Inzoomen", "Zoom in")).clicked() {
            self.canvas.zoom = (self.canvas.zoom * 1.2).min(6.0);
        }
    }
}
