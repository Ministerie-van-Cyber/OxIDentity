//! Pictures drawn for this program: the Nietje mascot and card backgrounds.

use crate::{Color, Result, assets::Assets};
use tiny_skia::{Color as Rgb, *};

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint { anti_alias: true, ..Default::default() };
    p.set_color_rgba8(c.0[0], c.0[1], c.0[2], c.0[3]);
    p
}

/// Store a drawing in the design and return its name.
pub fn embed(a: &mut Assets, p: &Pixmap) -> Result<String> {
    a.add_image(&p.encode_png().map_err(|e| crate::Error::msg(e.to_string()))?)
}

/// Nietje is 14 by 14 cells, the same drawing as in pixelslop and webbouw.
pub const NIETJE_CELLS: u32 = 14;

/// The coloured cells of Nietje as x, y and colour, to be drawn in order.
/// `look` moves the pupils from -1 (left) to 1 (right).
pub fn nietje_cells(look: i32) -> Vec<(f32, f32, Color)> {
    const ART: [&str; NIETJE_CELLS as usize] = [
        ".SSSSSSSSSSSS.",
        "SLLLLLLLLLLLLS",
        "SLWWWLLLLWWWLS",
        "SLWWWLLLLWWWLS",
        "SLWWWLLLLWWWLS",
        "SLLLLLLLLLLLLS",
        "SLLSSSSSSSSLLS",
        "SLLS......SLLS",
        "SLLS......SLLS",
        "SLLS......SLLS",
        "SLLS......SLLS",
        "SLLS......SLLS",
        "SLLS......SLLS",
        ".SS........SS.",
    ];
    let mut v = vec![];
    for (y, row) in ART.iter().enumerate() {
        for (x, ch) in row.chars().enumerate() {
            let c = match ch {
                'S' => Color::rgb(90, 95, 110),
                'L' => Color::rgb(200, 205, 220),
                'W' => Color::WHITE,
                _ => continue,
            };
            v.push((x as f32, y as f32, c));
        }
    }
    let look = look.clamp(-1, 1) as f32;
    v.extend([3.0, 10.0].map(|x| (x + look, 3.0, Color::BLACK)));
    v.extend([(5.0, 5.0), (8.0, 5.0), (6.0, 5.5), (7.0, 5.5)].map(|(x, y)| (x, y, Color::rgb(40, 20, 20))));
    v
}

/// Nietje as a picture for on a card.
pub fn nietje() -> Pixmap {
    let cell = 24.0;
    let size = NIETJE_CELLS * cell as u32;
    let mut p = Pixmap::new(size, size).expect("positive size");
    for (x, y, c) in nietje_cells(0) {
        let r = Rect::from_xywh(x * cell, y * cell, cell, cell).unwrap();
        p.fill_rect(r, &paint(c), Transform::identity(), None);
    }
    p
}

/// Woven fine lines in two tints, as a quiet card background.
pub fn weave(w: u32, h: u32, base: Color, a: Color, b: Color) -> Pixmap {
    let mut p = Pixmap::new(w, h).expect("positive size");
    p.fill(Rgb::from_rgba8(base.0[0], base.0[1], base.0[2], 255));
    let (fw, fh) = (w as f32, h as f32);
    for i in 0..64 {
        let k = i as f32 / 63.0;
        for (c, phase, swing) in [(a, 0.0f32, 0.16), (b, 2.1, 0.22)] {
            let mut path = PathBuilder::new();
            for s in 0..=80 {
                let x = s as f32 / 80.0;
                let y = k * 1.3 - 0.15 + swing * (x * 6.3 + phase + k * 3.0).sin() * (0.4 + 0.6 * k);
                if s == 0 { path.move_to(0.0, y * fh) } else { path.line_to(x * fw, y * fh) }
            }
            let stroke = Stroke { width: 1.3, ..Default::default() };
            p.stroke_path(&path.finish().unwrap(), &paint(c), &stroke, Transform::identity(), None);
        }
    }
    p
}

/// Colour band that breaks up into pixels from one colour to the next.
pub fn pixels(cols: u32, rows: u32, cell: u32, colors: &[Color]) -> Pixmap {
    let mut p = Pixmap::new(cols * cell, rows * cell).expect("positive size");
    let steps = (colors.len() - 1) as f32;
    for y in 0..rows {
        for x in 0..cols {
            // A fixed scramble, so the pattern is the same on every card.
            let n = (x * 7919 + y * 104_729 + x * y * 31) % 97;
            let at = x as f32 / cols as f32 * steps + (n as f32 / 97.0 - 0.5) * 0.8;
            let c = colors[at.round().clamp(0.0, steps) as usize];
            let r = Rect::from_xywh((x * cell) as f32, (y * cell) as f32, cell as f32, cell as f32).unwrap();
            let mut q = paint(c);
            q.anti_alias = false;
            p.fill_rect(r, &q, Transform::identity(), None);
        }
    }
    p
}

/// Lilac, pink and blue clouds under a fine line pattern.
pub fn pastel(w: u32, h: u32) -> Pixmap {
    let mut p = weave(w, h, Color::WHITE, Color([196, 130, 200, 60]), Color([110, 140, 215, 60]));
    let tints = [[236.0, 232.0, 250.0], [249.0, 226.0, 242.0], [222.0, 236.0, 251.0], [236.0, 247.0, 238.0]];
    for (i, q) in p.pixels_mut().iter_mut().enumerate() {
        let (x, y) = ((i as u32 % w) as f32 / w as f32, (i as u32 / w) as f32 / w as f32);
        let k = [
            1.4,
            1.0 + (x * 7.0 + y * 4.0).sin(),
            1.0 + (x * 4.0 - y * 9.0 + 1.0).sin(),
            0.6 + 0.6 * (x * 9.0 + y * 7.0 + 3.0).sin(),
        ];
        let sum: f32 = k.iter().sum();
        let mix = |c: usize, v: u8| {
            let t: f32 = (0..4).map(|n| k[n] * tints[n][c]).sum::<f32>() / sum;
            (t * v as f32 / 255.0) as u8
        };
        *q = ColorU8::from_rgba(mix(0, q.red()), mix(1, q.green()), mix(2, q.blue()), 255).premultiply();
    }
    p
}

/// Equal bands from top to bottom, or leaning like `/` from left to right.
pub fn stripes(w: u32, h: u32, colors: &[Color], lean: Option<f32>) -> Pixmap {
    let mut p = Pixmap::new(w, h).expect("positive size");
    let (fw, fh, n) = (w as f32, h as f32, colors.len() as f32);
    for (i, c) in colors.iter().enumerate() {
        let i = i as f32;
        let mut b = PathBuilder::new();
        match lean {
            None => b.push_rect(Rect::from_ltrb(0.0, fh * i / n, fw, fh).unwrap()),
            Some(d) => {
                // Every stripe runs on to the right; the next one covers it.
                let x = if i == 0.0 { -d } else { (fw + d) * i / n - d };
                b.move_to(x + d, 0.0);
                b.line_to(fw + d, 0.0);
                b.line_to(fw + d, fh);
                b.line_to(x, fh);
                b.close();
            }
        }
        p.fill_path(&b.finish().unwrap(), &paint(*c), FillRule::Winding, Transform::identity(), None);
    }
    p
}

/// Gold contact plate.
pub fn chip() -> Pixmap {
    let mut p = Pixmap::new(300, 240).expect("positive size");
    let t = Transform::identity();
    let stroke = Stroke { width: 7.0, line_join: LineJoin::Round, ..Default::default() };
    let line = |pts: &[(f32, f32)]| {
        let mut b = PathBuilder::new();
        b.move_to(pts[0].0, pts[0].1);
        pts[1..].iter().for_each(|q| b.line_to(q.0, q.1));
        b.finish().unwrap()
    };
    let (ink, gold) = (paint(Color::hex(0x2B2413)), paint(Color::hex(0xE2B955)));
    let mut plate = PathBuilder::new();
    plate.move_to(34.0, 6.0);
    for (cx, cy, x, y) in
        [(294.0, 6.0, 294.0, 34.0), (294.0, 234.0, 266.0, 234.0), (6.0, 234.0, 6.0, 206.0), (6.0, 6.0, 34.0, 6.0)]
    {
        let near = match (cx > 100.0, cy > 100.0) {
            (true, false) => (266.0, 6.0),
            (true, true) => (294.0, 206.0),
            (false, true) => (34.0, 234.0),
            _ => (6.0, 34.0),
        };
        plate.line_to(near.0, near.1);
        plate.quad_to(cx, cy, x, y);
    }
    plate.close();
    let plate = plate.finish().unwrap();
    p.fill_path(&plate, &gold, FillRule::Winding, t, None);
    p.stroke_path(&plate, &ink, &stroke, t, None);
    for x in [6.0f32, 294.0] {
        let inner = if x < 100.0 { 105.0 } else { 195.0 };
        for y in [63.0, 120.0, 177.0] {
            p.stroke_path(&line(&[(x, y), (inner, y)]), &ink, &stroke, t, None);
        }
        p.stroke_path(&line(&[(inner, 40.0), (inner, 200.0)]), &ink, &stroke, t, None);
    }
    p.stroke_path(&line(&[(60.0, 40.0), (240.0, 40.0)]), &ink, &stroke, t, None);
    p.stroke_path(&line(&[(105.0, 200.0), (195.0, 200.0)]), &ink, &stroke, t, None);
    p
}

/// The app logo: a smart ID card with a chip and contactless waves, on the
/// house teal. Drawn on a 256 field and scaled to `size`.
pub fn logo(size: u32) -> Pixmap {
    let mut p = Pixmap::new(size, size).expect("positive size");
    let t = Transform::from_scale(size as f32 / 256.0, size as f32 / 256.0);
    let teal = Color::hex(0x0B3F39);
    let deep = Color::hex(0x08302B);
    let cream = Color::hex(0xF4F1EA);
    let soft = Color::hex(0xC9D5D1);
    let gold = Color::hex(0xE2B955);
    let ink = Color::hex(0x223129);

    let rr = |x: f32, y: f32, w: f32, h: f32, r: f32| {
        let mut b = PathBuilder::new();
        b.move_to(x + r, y);
        b.line_to(x + w - r, y);
        b.quad_to(x + w, y, x + w, y + r);
        b.line_to(x + w, y + h - r);
        b.quad_to(x + w, y + h, x + w - r, y + h);
        b.line_to(x + r, y + h);
        b.quad_to(x, y + h, x, y + h - r);
        b.line_to(x, y + r);
        b.quad_to(x, y, x + r, y);
        b.finish().unwrap()
    };
    let fill = |p: &mut Pixmap, path: &Path, c: Color| p.fill_path(path, &paint(c), FillRule::Winding, t, None);

    // Rounded background with a slightly deeper rim.
    fill(&mut p, &rr(0.0, 0.0, 256.0, 256.0, 56.0), deep);
    fill(&mut p, &rr(6.0, 6.0, 244.0, 244.0, 50.0), teal);

    // The card.
    let card = rr(40.0, 58.0, 176.0, 140.0, 20.0);
    fill(&mut p, &card, cream);
    let stroke = Stroke { width: 3.0, line_join: LineJoin::Round, ..Default::default() };
    p.stroke_path(&card, &paint(ink), &stroke, t, None);

    // Portrait and two field lines.
    fill(&mut p, &rr(58.0, 78.0, 46.0, 56.0, 9.0), soft);
    fill(&mut p, &rr(118.0, 84.0, 78.0, 12.0, 6.0), soft);
    fill(&mut p, &rr(118.0, 106.0, 58.0, 12.0, 6.0), soft);

    // A gold chip, like a smart card.
    let chip = rr(58.0, 150.0, 40.0, 30.0, 6.0);
    fill(&mut p, &chip, gold);
    p.stroke_path(&chip, &paint(ink), &Stroke { width: 2.0, ..Default::default() }, t, None);
    let seg = |p: &mut Pixmap, pts: &[(f32, f32)]| {
        let mut b = PathBuilder::new();
        b.move_to(pts[0].0, pts[0].1);
        pts[1..].iter().for_each(|q| b.line_to(q.0, q.1));
        p.stroke_path(&b.finish().unwrap(), &paint(ink), &Stroke { width: 2.0, ..Default::default() }, t, None);
    };
    seg(&mut p, &[(78.0, 150.0), (78.0, 180.0)]);
    seg(&mut p, &[(58.0, 165.0), (98.0, 165.0)]);

    // Contactless waves to the right of the chip.
    let arc = |p: &mut Pixmap, cx: f32, cy: f32, r: f32| {
        let mut b = PathBuilder::new();
        let n = 24;
        for i in 0..=n {
            let a = (-50.0 + 100.0 * i as f32 / n as f32) * std::f32::consts::PI / 180.0;
            let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
            if i == 0 { b.move_to(x, y) } else { b.line_to(x, y) }
        }
        let w = Stroke { width: 7.0, line_cap: LineCap::Round, ..Default::default() };
        p.stroke_path(&b.finish().unwrap(), &paint(gold), &w, t, None);
    };
    for r in [16.0, 30.0, 44.0] {
        arc(&mut p, 120.0, 165.0, r);
    }
    p
}

/// A leaping fish, on a 270 by 270 field.
pub fn fish(size: u32, color: Color) -> Pixmap {
    let mut p = Pixmap::new(size, size).expect("positive size");
    let t = Transform::from_scale(size as f32 / 270.0, size as f32 / 270.0);
    let mut draw = |f: &dyn Fn(&mut PathBuilder)| {
        let mut b = PathBuilder::new();
        f(&mut b);
        b.close();
        p.fill_path(&b.finish().unwrap(), &paint(color), FillRule::EvenOdd, t, None);
    };
    // Tail fin.
    draw(&|b| {
        b.move_to(150.0, 0.0);
        b.cubic_to(185.0, 30.0, 240.0, 32.0, 252.0, 78.0);
        b.cubic_to(228.0, 56.0, 198.0, 54.0, 165.0, 62.0);
        b.cubic_to(178.0, 40.0, 166.0, 16.0, 150.0, 0.0);
    });
    // Head and back, with a round eye left open.
    draw(&|b| {
        b.move_to(8.0, 210.0);
        b.cubic_to(36.0, 176.0, 70.0, 153.0, 108.0, 142.0);
        b.line_to(122.0, 98.0);
        b.cubic_to(150.0, 107.0, 180.0, 108.0, 209.0, 103.0);
        b.cubic_to(200.0, 111.0, 194.0, 120.0, 190.0, 130.0);
        b.cubic_to(225.0, 118.0, 248.0, 96.0, 255.0, 66.0);
        b.cubic_to(266.0, 112.0, 246.0, 150.0, 205.0, 165.0);
        b.cubic_to(165.0, 179.0, 130.0, 176.0, 101.0, 193.0);
        b.cubic_to(84.0, 204.0, 84.0, 234.0, 58.0, 245.0);
        b.line_to(2.0, 243.0);
        b.line_to(42.0, 228.0);
        b.close();
        b.push_circle(41.0, 196.0, 7.0);
    });
    // Belly.
    draw(&|b| {
        b.move_to(106.0, 198.0);
        b.cubic_to(148.0, 183.0, 192.0, 181.0, 226.0, 160.0);
        b.cubic_to(243.0, 149.0, 252.0, 139.0, 258.0, 127.0);
        b.cubic_to(256.0, 180.0, 226.0, 224.0, 170.0, 236.0);
        b.cubic_to(140.0, 243.0, 110.0, 245.0, 78.0, 245.0);
        b.cubic_to(92.0, 230.0, 94.0, 210.0, 106.0, 198.0);
    });
    // Fin below.
    draw(&|b| {
        b.move_to(150.0, 245.0);
        b.cubic_to(175.0, 243.0, 195.0, 239.0, 214.0, 232.0);
        b.cubic_to(202.0, 246.0, 187.0, 259.0, 172.0, 269.0);
        b.cubic_to(168.0, 257.0, 160.0, 249.0, 150.0, 245.0);
    });
    p
}

/// A swimming fish of `w` by `w / 2`, for patterns.
fn swimmer(w: f32) -> Path {
    let mut b = PathBuilder::new();
    let (x, y) = (|v: f32| v * w, |v: f32| v * w);
    b.move_to(0.0, y(0.06));
    b.cubic_to(x(0.08), y(0.14), x(0.12), y(0.18), x(0.2), y(0.2));
    b.cubic_to(x(0.42), y(0.02), x(0.8), y(0.02), x(1.0), y(0.26));
    b.cubic_to(x(0.8), y(0.46), x(0.42), y(0.46), x(0.2), y(0.3));
    b.cubic_to(x(0.12), y(0.33), x(0.08), y(0.38), 0.0, y(0.46));
    b.cubic_to(x(0.05), y(0.32), x(0.05), y(0.2), 0.0, y(0.06));
    b.close();
    b.push_circle(x(0.86), y(0.22), w * 0.018);
    b.finish().unwrap()
}

/// Fish swimming in staggered rows, on a transparent background.
pub fn shoal(w: u32, h: u32, len: f32, color: Color) -> Pixmap {
    let mut p = Pixmap::new(w, h).expect("positive size");
    let fish = swimmer(len);
    for (x, y) in staggered(w as f32, h as f32, len * 1.06, len * 0.38) {
        p.fill_path(&fish, &paint(color), FillRule::EvenOdd, Transform::from_translate(x, y), None);
    }
    p
}

/// Places for a repeated picture; every other row moves up half a step.
fn staggered(w: f32, h: f32, dx: f32, dy: f32) -> Vec<(f32, f32)> {
    let mut v = vec![];
    for r in 0..=(h / dy) as i32 + 1 {
        for c in 0..=(w / dx) as i32 + 1 {
            v.push((c as f32 * dx - if r % 2 == 0 { dx } else { dx / 2.0 }, r as f32 * dy - dy));
        }
    }
    v
}

/// Repeat a picture over the card, `size` pixels wide with room around it.
pub fn repeat(stamp: &Pixmap, w: u32, h: u32, size: f32) -> Pixmap {
    let mut p = Pixmap::new(w, h).expect("positive size");
    let k = size / stamp.width() as f32;
    let high = stamp.height() as f32 * k;
    let q = PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() };
    for (x, y) in staggered(w as f32, h as f32, size * 1.7, high * 1.4) {
        p.draw_pixmap(0, 0, stamp.as_ref(), &q, Transform::from_scale(k, k).post_translate(x, y), None);
    }
    p
}

/// Rolling lines that run together and apart, on a transparent background.
pub fn waves(w: u32, h: u32, step: f32, width: f32, color: Color) -> Pixmap {
    let mut p = Pixmap::new(w, h).expect("positive size");
    let (fw, fh) = (w as f32, h as f32);
    let swing = fw * 0.022;
    let stroke = Stroke { width, ..Default::default() };
    for i in 0..((fh + 4.0 * swing) / step) as i32 {
        let mut b = PathBuilder::new();
        let base = i as f32 * step - 2.0 * swing;
        for s in 0..=160 {
            let x = s as f32 / 160.0;
            let y =
                base + swing * (x * 38.0 + base * 6.0 / fh).sin() + swing * 0.6 * (x * 17.0 - base * 9.0 / fh).sin();
            if s == 0 { b.move_to(0.0, y) } else { b.line_to(x * fw, y) }
        }
        p.stroke_path(&b.finish().unwrap(), &paint(color), &stroke, Transform::identity(), None);
    }
    p
}

/// A picture as pixels, to repeat it over the card.
pub fn from_file(bytes: &[u8]) -> Result<Pixmap> {
    let (img, _) = crate::assets::decode(bytes)?;
    let img = img.thumbnail(600, 600).to_rgba8();
    let mut p = Pixmap::new(img.width(), img.height()).ok_or_else(|| crate::Error::msg("0 px"))?;
    for (q, c) in p.pixels_mut().iter_mut().zip(img.pixels()) {
        *q = ColorU8::from_rgba(c.0[0], c.0[1], c.0[2], c.0[3]).premultiply();
    }
    Ok(p)
}

/// A picture in the middle of a transparent square, filling `part` of it.
pub fn centered(stamp: &Pixmap, size: u32, part: f32) -> Pixmap {
    let mut p = Pixmap::new(size, size).expect("positive size");
    let k = size as f32 * part / stamp.width().max(stamp.height()) as f32;
    let at = |v: u32| (size as f32 - v as f32 * k) / 2.0;
    let t = Transform::from_scale(k, k).post_translate(at(stamp.width()), at(stamp.height()));
    let q = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
    p.draw_pixmap(0, 0, stamp.as_ref(), &q, t, None);
    p
}
