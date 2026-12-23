//! One renderer for screen, PDF and printer, so the preview is what you get.

use crate::{
    assets::{self, Assets},
    barcode,
    fields::{self, Ctx},
    *,
};
use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Style, SwashCache, Weight, Wrap, fontdb};
use oxidentity_lang::tr;
use std::collections::HashMap;
use std::sync::Arc;
pub use tiny_skia::Pixmap;
use tiny_skia::*;

const PT_MM: f32 = 25.4 / 72.0;
const LINE_HEIGHT: f32 = 1.2;
const MAX_PX: u32 = 8192;

const FONTS: [&[u8]; 6] = [
    include_bytes!("../../../assets/fonts/Lato-Regular.ttf"),
    include_bytes!("../../../assets/fonts/Lato-Bold.ttf"),
    include_bytes!("../../../assets/fonts/Lato-Italic.ttf"),
    include_bytes!("../../../assets/fonts/Lato-BoldItalic.ttf"),
    include_bytes!("../../../assets/fonts/JetBrainsMono.ttf"),
    include_bytes!("../../../assets/fonts/Wallpoet-Regular.ttf"),
];

pub fn dpi_scale(dpi: f32) -> f32 {
    dpi / 25.4
}

/// Which card is drawn.
#[derive(Clone, Copy)]
pub struct Card<'a> {
    pub record: Option<&'a Record>,
    /// 1-based position in the batch.
    pub number: usize,
    /// Editor mode: show field names and photo placeholders for missing data.
    pub preview: bool,
}

impl<'a> Card<'a> {
    fn ctx(&self) -> Ctx<'a> {
        Ctx { record: self.record, number: self.number, preview: self.preview }
    }
}

type ImageKey = (String, u32, u32, u8, bool);

pub struct Renderer {
    fonts: FontSystem,
    swash: SwashCache,
    images: HashMap<ImageKey, Arc<Pixmap>>,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

/// Drawn element with `pad` extra pixels on every side of its box.
struct Layer {
    pix: Pixmap,
}

impl Renderer {
    pub fn new() -> Self {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        for f in FONTS {
            db.load_font_data(f.to_vec());
        }
        db.set_sans_serif_family(DEFAULT_FONT);
        Self {
            fonts: FontSystem::new_with_locale_and_db("nl-NL".into(), db),
            swash: SwashCache::new(),
            images: HashMap::new(),
        }
    }

    pub fn font_families(&self) -> Vec<String> {
        let mut v: Vec<String> =
            self.fonts.db().faces().filter_map(|f| f.families.first().map(|(n, _)| n.clone())).collect();
        v.sort_by_key(|s| s.to_lowercase());
        v.dedup();
        v
    }

    /// Draw one side at `scale` pixels per millimetre.
    pub fn side(&mut self, p: &Project, side: &Side, card: Card, scale: f32) -> Pixmap {
        let px = |mm: f32| ((mm * scale).round() as u32).clamp(1, MAX_PX);
        let (w, h) = (px(p.size_mm.0), px(p.size_mm.1));
        let mut out = Pixmap::new(w, h).expect("clamped size");
        out.fill(tiny_skia::Color::WHITE);
        let full = Rect::from_xywh(0.0, 0.0, w as f32, h as f32).unwrap();
        out.fill_rect(full, &fill_paint(&side.background, w as f32, h as f32), Transform::identity(), None);

        let empty = Record::new();
        for e in &side.elements {
            if e.hidden || e.condition.as_ref().is_some_and(|c| !c.holds(card.record.unwrap_or(&empty))) {
                continue;
            }
            if !e.overlay
                && let Some(l) = self.element(p, e, card, scale)
            {
                composite(&mut out, l, e, scale);
            }
        }
        if card.preview
            && let Some(m) = self.pattern(p, side, card, scale)
        {
            shimmer(&mut out, &m);
        }
        if self.images.len() > 256 {
            self.images.clear();
        }
        out
    }

    /// Everything in the overlay as opaque pixels on a transparent card.
    fn pattern(&mut self, p: &Project, side: &Side, card: Card, scale: f32) -> Option<Pixmap> {
        if !side.has_overlay() {
            return None;
        }
        let px = |mm: f32| ((mm * scale).round() as u32).clamp(1, MAX_PX);
        let mut out = Pixmap::new(px(p.size_mm.0), px(p.size_mm.1))?;
        let empty = Record::new();
        for e in side.elements.iter().filter(|e| e.overlay && !e.hidden) {
            if e.condition.as_ref().is_some_and(|c| !c.holds(card.record.unwrap_or(&empty))) {
                continue;
            }
            let Some(mut l) = self.element(p, e, card, scale) else { continue };
            // In pictures and codes the dark parts make the pattern.
            if matches!(e.kind, Kind::Image(_) | Kind::Barcode(_)) {
                for q in l.pix.pixels_mut() {
                    let c = q.demultiply();
                    if c.red() as u32 * 3 + c.green() as u32 * 6 + c.blue() as u32 >= 1280 {
                        *q = PremultipliedColorU8::TRANSPARENT;
                    }
                }
            }
            harden(&mut l.pix);
            composite(&mut out, l, &Element { opacity: 1.0, k_panel: false, ..e.clone() }, scale);
        }
        Some(out)
    }

    /// The varnish of one side: black where it goes, white where it does not.
    /// `None` when the design leaves it to the driver.
    pub fn overlay(&mut self, p: &Project, side: &Side, card: Card, scale: f32) -> Option<Pixmap> {
        let mut m = self.pattern(p, side, card, scale)?;
        for q in m.pixels_mut() {
            let v = if (q.alpha() >= 128) == side.varnish_only_pattern { 0 } else { 255 };
            *q = PremultipliedColorU8::from_rgba(v, v, v, 255).unwrap();
        }
        Some(m)
    }

    fn element(&mut self, p: &Project, e: &Element, card: Card, scale: f32) -> Option<Layer> {
        let w = ((e.w * scale).round() as u32).clamp(1, MAX_PX);
        let h = ((e.h * scale).round() as u32).clamp(1, MAX_PX);
        let mut pix = Pixmap::new(w, h)?;
        match &e.kind {
            Kind::Shape(s) => {
                let path = outline(w as f32, h as f32, Form::new(s.ellipse, false), s.radius * scale)?;
                if let Some(f) = &s.fill {
                    pix.fill_path(
                        &path,
                        &fill_paint(f, w as f32, h as f32),
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    );
                }
                border(&mut pix, Form::new(s.ellipse, false), s.radius * scale, s.stroke, s.stroke_mm * scale);
            }
            Kind::Image(i) => self.image(p, i, card, &mut pix, scale)?,
            Kind::Barcode(b) => {
                let text = fields::expand(&b.text, &card.ctx());
                match barcode::encode_for(b.symbology, &text, e.w / e.h) {
                    Ok(m) => self.barcode(b, &m, &text, &mut pix),
                    Err(err) if card.preview => {
                        pix.fill(tiny_skia::Color::from_rgba8(255, 235, 235, 255));
                        border(&mut pix, Form::Box, 0.0, crate::Color::hex(0xC62828), (0.2 * scale).max(1.0));
                        let t = Text {
                            text: format!("{}\n{err}", b.symbology.label()),
                            size_pt: 7.0,
                            color: crate::Color::hex(0xC62828),
                            align: HAlign::Center,
                            wrap: true,
                            ..Default::default()
                        };
                        let body = t.text.clone();
                        pix = self.text(&t, &body, w, h, scale)?;
                    }
                    Err(_) => return None,
                }
            }
            Kind::Text(t) => {
                let text = fields::expand(&t.text, &card.ctx());
                pix = self.text(t, &text, w, h, scale)?;
            }
        }
        Some(Layer { pix })
    }

    /// The result is larger than the box by the same amount on all sides, so
    /// accents and descenders are not cut off.
    fn text(&mut self, t: &Text, text: &str, w: u32, h: u32, scale: f32) -> Option<Pixmap> {
        if text.trim().is_empty() {
            return None;
        }
        let mut size = (t.size_pt * PT_MM * scale).max(0.5);
        let min = size * 0.2;
        let mut buf = Buffer::new(&mut self.fonts, Metrics::relative(size, LINE_HEIGHT));
        let attrs = Attrs::new()
            .family(Family::Name(&t.font))
            .weight(if t.bold { Weight::BOLD } else { Weight::NORMAL })
            .style(if t.italic { Style::Italic } else { Style::Normal });
        buf.set_wrap(if t.wrap { Wrap::WordOrGlyph } else { Wrap::None });
        buf.set_size(t.wrap.then_some(w as f32), None);
        buf.set_text(text, &attrs, Shaping::Advanced, None);
        let (lines, height) = loop {
            buf.set_metrics(Metrics::relative(size, LINE_HEIGHT));
            buf.shape_until_scroll(&mut self.fonts, false);
            let lines: Vec<f32> = buf.layout_runs().map(|r| r.line_w).collect();
            let width = lines.iter().copied().fold(0.0, f32::max);
            let height = lines.len() as f32 * size * LINE_HEIGHT;
            // Half a pixel of tolerance keeps rounding from shrinking exact fits.
            let fits = width <= w as f32 + 0.5 && height <= h as f32 + 0.5;
            if !t.autofit || fits || size <= min {
                break (lines, height);
            }
            size *= 0.96;
        };

        let pad = (size.ceil() as u32).min(MAX_PX / 4);
        let mut pix = Pixmap::new(w + 2 * pad, h + 2 * pad)?;
        let y0 = match t.valign {
            VAlign::Top => 0.0,
            VAlign::Middle => (h as f32 - height) / 2.0,
            VAlign::Bottom => h as f32 - height,
        };
        let (pw, ph) = (pix.width() as i32, pix.height() as i32);
        let [r, g, b, a] = t.color.0;
        let color = cosmic_text::Color::rgba(r, g, b, a);
        let runs: Vec<_> = buf
            .layout_runs()
            .zip(&lines)
            .flat_map(|(run, lw)| {
                let x0 = match t.align {
                    HAlign::Left => 0.0,
                    HAlign::Center => (w as f32 - lw) / 2.0,
                    HAlign::Right => w as f32 - lw,
                };
                // Advanced shaping starts RTL lines at the far edge when a width is set.
                let start = run.glyphs.iter().map(|g| g.x).fold(f32::INFINITY, f32::min);
                let start = if start.is_finite() { start } else { 0.0 };
                let off = (pad as f32 + x0 - start, pad as f32 + y0 + run.line_y);
                run.glyphs.iter().map(|g| g.physical(off, 1.0)).collect::<Vec<_>>()
            })
            .collect();
        let data = pix.pixels_mut();
        for g in runs {
            self.swash.with_pixels(&mut self.fonts, g.cache_key, color, |x, y, c| {
                let (x, y) = (g.x + x, g.y + y);
                if x >= 0 && y >= 0 && x < pw && y < ph && c.a() > 0 {
                    over(&mut data[(y * pw + x) as usize], [c.r(), c.g(), c.b(), c.a()]);
                }
            });
        }
        Some(pix)
    }

    fn image(&mut self, p: &Project, i: &Image, card: Card, pix: &mut Pixmap, scale: f32) -> Option<()> {
        let id = match &i.source {
            ImageSource::Asset(id) => id.clone(),
            ImageSource::Field(f) => card.record.and_then(|r| r.get(f)).cloned().unwrap_or_default(),
        };
        let (w, h) = (pix.width(), pix.height());
        let path = outline(w as f32, h as f32, Form::new(i.ellipse, i.arch), i.radius * scale)?;
        match self.picture(p, &id, i, w, h) {
            Some(img) => {
                let (dx, dy) = ((w as i32 - img.width() as i32) / 2, (h as i32 - img.height() as i32) / 2);
                let paint = Paint {
                    shader: Pattern::new(
                        img.as_ref().as_ref(),
                        SpreadMode::Pad,
                        FilterQuality::Nearest,
                        1.0,
                        Transform::from_translate(dx as f32, dy as f32),
                    ),
                    anti_alias: true,
                    ..Default::default()
                };
                if i.fit == Fit::Contain {
                    // Padding would smear the edge pixels into the empty area.
                    let mut mask = Mask::new(w, h)?;
                    mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
                    pix.draw_pixmap(
                        dx,
                        dy,
                        img.as_ref().as_ref(),
                        &PixmapPaint::default(),
                        Transform::identity(),
                        Some(&mask),
                    );
                } else {
                    pix.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
                }
            }
            None if card.preview => placeholder(pix, &path)?,
            None => return None,
        }
        border(pix, Form::new(i.ellipse, i.arch), i.radius * scale, i.stroke, i.stroke_mm * scale);
        Some(())
    }

    fn picture(&mut self, p: &Project, id: &str, i: &Image, w: u32, h: u32) -> Option<Arc<Pixmap>> {
        if !Assets::is_id(id) {
            return None;
        }
        let key = (id.to_string(), w, h, i.fit as u8, i.grayscale);
        if let Some(x) = self.images.get(&key) {
            return Some(x.clone());
        }
        let (img, _) = assets::decode(p.assets.get(id)?).ok()?;
        let f = image::imageops::FilterType::CatmullRom;
        let mut img = match i.fit {
            Fit::Cover => img.resize_to_fill(w, h, f),
            Fit::Contain => img.resize(w, h, f),
            Fit::Stretch => img.resize_exact(w, h, f),
        };
        if i.grayscale {
            img = img.grayscale();
        }
        let img = img.to_rgba8();
        let mut out = Pixmap::new(img.width(), img.height())?;
        for (d, s) in out.pixels_mut().iter_mut().zip(img.pixels()) {
            *d = ColorU8::from_rgba(s[0], s[1], s[2], s[3]).premultiply();
        }
        let out = Arc::new(out);
        self.images.insert(key, out.clone());
        Some(out)
    }

    fn barcode(&mut self, b: &Barcode, m: &barcode::Modules, text: &str, pix: &mut Pixmap) {
        let (w, h) = (pix.width() as usize, pix.height() as usize);
        if let Some(c) = b.background {
            pix.fill(color(c));
        }
        let fg = ColorU8::from_rgba(b.color.0[0], b.color.0[1], b.color.0[2], b.color.0[3]).premultiply();
        let label_h = if b.show_text && !b.symbology.is_2d() { h / 4 } else { 0 };
        let g = Grid::new(b, m, w, h - label_h);
        let data = pix.pixels_mut();
        for y in 0..g.h {
            for x in 0..g.w {
                let (mx, my) = (((x as f32 + 0.5) / g.module) as usize, ((y as f32 + 0.5) / g.module_y) as usize);
                if mx < m.w && my < m.h && m.dark[my * m.w + mx] {
                    data[(y + g.y) * w + x + g.x] = fg;
                }
            }
        }
        if label_h > 0 {
            let t = Text {
                size_pt: label_h as f32 * 0.85 / LINE_HEIGHT / PT_MM,
                color: b.color,
                align: HAlign::Center,
                ..Default::default()
            };
            let label = with_check_digit(b.symbology, text);
            if let Some(l) = self.text(&t, &label, w as u32, label_h as u32, 1.0) {
                let pad = (l.width() as i32 - w as i32) / 2;
                let y = (h - label_h) as i32 - pad;
                pix.draw_pixmap(-pad, y, l.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
            }
        }
    }

    /// Problems that would spoil a printed card, in plain language.
    pub fn problems(&self, p: &Project, card: Card, dpi: f32) -> Vec<String> {
        let mut out = vec![];
        let empty = Record::new();
        for e in p.sides().flat_map(|s| &s.elements) {
            if e.hidden || e.condition.as_ref().is_some_and(|c| !c.holds(card.record.unwrap_or(&empty))) {
                continue;
            }
            match &e.kind {
                Kind::Barcode(b) => {
                    let text = fields::expand(&b.text, &card.ctx());
                    match barcode::encode_for(b.symbology, &text, e.w / e.h) {
                        Err(err) => out.push(format!("{}: {err}", e.name)),
                        Ok(m) => {
                            let s = dpi_scale(dpi);
                            let g = Grid::new(b, &m, (e.w * s) as usize, (e.h * s) as usize);
                            if g.module < 2.0 {
                                out.push(tr!(
                                    "{}: barcode is te klein om betrouwbaar te scannen",
                                    "{}: barcode is too small to scan reliably",
                                    e.name
                                ));
                            }
                        }
                    }
                }
                Kind::Image(i) => {
                    let id = match &i.source {
                        ImageSource::Asset(id) => Some(id),
                        ImageSource::Field(f) => card.record.and_then(|r| r.get(f)),
                    };
                    if id.is_none_or(|id| p.assets.get(id).is_none()) {
                        out.push(tr!("{}: afbeelding ontbreekt", "{}: picture is missing", e.name));
                    }
                }
                _ => {}
            }
        }
        out
    }
}

/// Placement of barcode modules inside its box, snapped to whole pixels.
struct Grid {
    module: f32,
    module_y: f32,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

impl Grid {
    fn new(b: &Barcode, m: &barcode::Modules, w: usize, h: usize) -> Grid {
        // Without a background the design itself has to provide the quiet zone.
        let quiet = match (b.background, b.symbology) {
            (None, _) => 0,
            (_, Symbology::Qr) => 4,
            (_, Symbology::DataMatrix | Symbology::Aztec | Symbology::Pdf417) => 2,
            _ => 10,
        };
        let two_d = b.symbology.is_2d();
        let fit_x = w as f32 / (m.w + 2 * quiet) as f32;
        let mut module = fit_x;
        if two_d {
            module = module.min(h as f32 / (m.h + 2 * quiet) as f32 * barcode::squash(b.symbology));
        }
        if module >= 1.0 {
            module = module.floor();
        }
        let gw = ((m.w as f32 * module).round() as usize).min(w);
        if b.symbology == Symbology::Pdf417 {
            // Rows may be any height, so they fill the box like on official cards.
            let gh = h.saturating_sub((2.0 * quiet as f32 * module) as usize).max(1);
            return Grid { module, module_y: gh as f32 / m.h as f32, x: (w - gw) / 2, y: (h - gh) / 2, w: gw, h: gh };
        }
        let (gh, module_y) =
            if two_d { (((m.h as f32 * module).round() as usize).min(h), module) } else { (h, h.max(1) as f32) };
        Grid { module, module_y, x: (w - gw) / 2, y: (h - gh) / 2, w: gw, h: gh }
    }
}

fn with_check_digit(s: Symbology, t: &str) -> String {
    let full = match s {
        Symbology::Ean13 => 13,
        Symbology::Ean8 => 8,
        Symbology::UpcA => 12,
        _ => return t.to_string(),
    };
    if t.len() + 1 != full {
        return t.to_string();
    }
    let sum: u32 = t.bytes().rev().enumerate().map(|(i, b)| (b - b'0') as u32 * if i % 2 == 0 { 3 } else { 1 }).sum();
    format!("{t}{}", (10 - sum % 10) % 10)
}

fn color(c: crate::Color) -> tiny_skia::Color {
    let [r, g, b, a] = c.0;
    tiny_skia::Color::from_rgba8(r, g, b, a)
}

fn fill_paint(f: &Fill, w: f32, h: f32) -> Paint<'static> {
    let mut p = Paint { anti_alias: true, ..Default::default() };
    match f {
        Fill::Solid(c) => p.set_color(color(*c)),
        Fill::Gradient { from, to, angle } => {
            let (s, c) = angle.to_radians().sin_cos();
            let half = (w * c.abs() + h * s.abs()) / 2.0;
            let at = |k: f32| Point::from_xy(w / 2.0 + c * half * k, h / 2.0 + s * half * k);
            let stops = vec![GradientStop::new(0.0, color(*from)), GradientStop::new(1.0, color(*to))];
            match LinearGradient::new(at(-1.0), at(1.0), stops, SpreadMode::Pad, Transform::identity()) {
                Some(g) => p.shader = g,
                None => p.set_color(color(*from)),
            }
        }
    }
    p
}

#[derive(Clone, Copy)]
enum Form {
    Box,
    Ellipse,
    Arch,
}

impl Form {
    fn new(ellipse: bool, arch: bool) -> Form {
        match (ellipse, arch) {
            (true, _) => Form::Ellipse,
            (_, true) => Form::Arch,
            _ => Form::Box,
        }
    }
}

fn outline(w: f32, h: f32, form: Form, radius: f32) -> Option<Path> {
    path_in(Rect::from_xywh(0.0, 0.0, w, h)?, form, radius)
}

fn path_in(r: Rect, form: Form, radius: f32) -> Option<Path> {
    match form {
        Form::Ellipse => return PathBuilder::from_oval(r),
        Form::Arch => {
            let (l, t, rt, b, m) = (r.left(), r.top(), r.right(), r.bottom(), (r.left() + r.right()) / 2.0);
            let side = t + (r.width() * 0.3).min(r.height() / 2.0);
            let (kx, ky) = ((m - l) * 0.55, (side - t) * 0.55);
            let mut p = PathBuilder::new();
            p.move_to(l, b);
            p.line_to(l, side);
            p.cubic_to(l, side - ky, m - kx, t, m, t);
            p.cubic_to(m + kx, t, rt, side - ky, rt, side);
            p.line_to(rt, b);
            p.close();
            return p.finish();
        }
        Form::Box => {}
    }
    let rad = radius.max(0.0).min(r.width().min(r.height()) / 2.0);
    if rad < 0.1 {
        return Some(PathBuilder::from_rect(r));
    }
    // Cubic approximation of a quarter circle.
    let k = rad * 0.447_715_24;
    let (l, t, rt, b) = (r.left(), r.top(), r.right(), r.bottom());
    let mut p = PathBuilder::new();
    p.move_to(l + rad, t);
    p.line_to(rt - rad, t);
    p.cubic_to(rt - k, t, rt, t + k, rt, t + rad);
    p.line_to(rt, b - rad);
    p.cubic_to(rt, b - k, rt - k, b, rt - rad, b);
    p.line_to(l + rad, b);
    p.cubic_to(l + k, b, l, b - k, l, b - rad);
    p.line_to(l, t + rad);
    p.cubic_to(l, t + k, l + k, t, l + rad, t);
    p.close();
    p.finish()
}

/// Stroke completely inside the box.
fn border(pix: &mut Pixmap, form: Form, radius: f32, c: crate::Color, width: f32) {
    let (w, h) = (pix.width() as f32, pix.height() as f32);
    let width = width.min(w.min(h) / 2.0);
    if width <= 0.0 {
        return;
    }
    let half = width / 2.0;
    let Some(r) = Rect::from_xywh(half, half, w - width, h - width) else { return };
    if let Some(p) = path_in(r, form, radius - half) {
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        paint.set_color(color(c));
        pix.stroke_path(&p, &paint, &Stroke { width, ..Default::default() }, Transform::identity(), None);
    }
}

fn placeholder(pix: &mut Pixmap, path: &Path) -> Option<()> {
    let (w, h) = (pix.width() as f32, pix.height() as f32);
    let mut mask = Mask::new(pix.width(), pix.height())?;
    mask.fill_path(path, FillRule::Winding, true, Transform::identity());
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color_rgba8(214, 221, 224, 255);
    pix.fill_path(path, &paint, FillRule::Winding, Transform::identity(), None);
    paint.set_color_rgba8(158, 172, 178, 255);
    let s = w.min(h);
    let mut oval = |cx: f32, cy: f32, rx: f32, ry: f32| {
        let p = PathBuilder::from_oval(Rect::from_ltrb(cx - rx, cy - ry, cx + rx, cy + ry)?)?;
        pix.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), Some(&mask));
        Some(())
    };
    oval(w / 2.0, h / 2.0 - s * 0.1, s * 0.17, s * 0.2)?;
    oval(w / 2.0, h / 2.0 + s * 0.55, s * 0.36, s * 0.38)
}

fn over(d: &mut PremultipliedColorU8, [r, g, b, a]: [u8; 4]) {
    let s = ColorU8::from_rgba(r, g, b, a).premultiply();
    let inv = 255 - a as u32;
    let mix = |s: u8, d: u8| (s as u32 + (d as u32 * inv + 127) / 255).min(255) as u8;
    let a = mix(s.alpha(), d.alpha());
    let m = |s, d| mix(s, d).min(a);
    *d = PremultipliedColorU8::from_rgba(m(s.red(), d.red()), m(s.green(), d.green()), m(s.blue(), d.blue()), a)
        .unwrap();
}

/// Printer drivers route pixels to the resin panel only when they are exactly
/// black, so soft edges must become hard ones.
fn harden(p: &mut Pixmap) {
    for px in p.pixels_mut() {
        *px = if px.alpha() >= 128 {
            PremultipliedColorU8::from_rgba(0, 0, 0, 255).unwrap()
        } else {
            PremultipliedColorU8::TRANSPARENT
        };
    }
}

/// Show the varnish pattern on screen the way it catches the light.
fn shimmer(out: &mut Pixmap, m: &Pixmap) {
    const TINTS: [[f32; 3]; 3] = [[70.0, 190.0, 215.0], [150.0, 110.0, 225.0], [235.0, 120.0, 170.0]];
    let (w, span) = (out.width() as usize, (out.width() + out.height()) as f32);
    for (i, (d, s)) in out.pixels_mut().iter_mut().zip(m.pixels()).enumerate() {
        if s.alpha() == 0 {
            continue;
        }
        let at = (i % w + i / w) as f32 / span * 6.0;
        let (n, k) = (at as usize, at.fract());
        let c = |j: usize| (TINTS[n % 3][j] * (1.0 - k) + TINTS[(n + 1) % 3][j] * k) as u8;
        over(d, [c(0), c(1), c(2), (s.alpha() as u32 * 75 / 255) as u8]);
    }
}

fn composite(out: &mut Pixmap, mut l: Layer, e: &Element, scale: f32) {
    let (cx, cy) = ((e.x + e.w / 2.0) * scale, (e.y + e.h / 2.0) * scale);
    let paint = PixmapPaint {
        opacity: if e.k_panel { 1.0 } else { e.opacity },
        quality: FilterQuality::Bilinear,
        ..Default::default()
    };
    let rot = e.rotation.rem_euclid(360.0);
    if rot % 90.0 == 0.0 {
        // Quarter turns move whole pixels, which keeps barcodes sharp.
        if e.k_panel && !matches!(e.kind, Kind::Barcode(_)) {
            harden(&mut l.pix);
        }
        let pix = quarter_turns(l.pix, (rot / 90.0) as u32);
        let x = (cx - pix.width() as f32 / 2.0).round() as i32;
        let y = (cy - pix.height() as f32 / 2.0).round() as i32;
        out.draw_pixmap(x, y, pix.as_ref(), &paint, Transform::identity(), None);
        return;
    }
    let (w, h) = (l.pix.width() as f32, l.pix.height() as f32);
    let t = Transform::from_translate(-w / 2.0, -h / 2.0).post_rotate(rot).post_translate(cx, cy);
    if e.k_panel && !matches!(e.kind, Kind::Barcode(_)) {
        let mut layer = Pixmap::new(out.width(), out.height()).unwrap();
        layer.draw_pixmap(0, 0, l.pix.as_ref(), &paint, t, None);
        harden(&mut layer);
        out.draw_pixmap(0, 0, layer.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    } else {
        out.draw_pixmap(0, 0, l.pix.as_ref(), &paint, t, None);
    }
}

/// Rotate clockwise by `n` quarter turns without resampling.
pub fn quarter_turns(p: Pixmap, n: u32) -> Pixmap {
    if n == 0 {
        return p;
    }
    let (w, h) = (p.width() as usize, p.height() as usize);
    let (nw, nh) = if n == 2 { (w, h) } else { (h, w) };
    let mut out = Pixmap::new(nw as u32, nh as u32).unwrap();
    let src = p.pixels();
    let dst = out.pixels_mut();
    for y in 0..h {
        for x in 0..w {
            let (nx, ny) = match n {
                1 => (h - 1 - y, x),
                2 => (w - 1 - x, h - 1 - y),
                _ => (y, w - 1 - x),
            };
            dst[ny * nw + nx] = src[y * w + x];
        }
    }
    out
}
