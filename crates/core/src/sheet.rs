//! Several cards on one sheet, for ordinary office printers.

use crate::pdf::Page;
use tiny_skia::*;

#[derive(Clone, Copy, Debug)]
pub struct Sheet {
    pub w_mm: f32,
    pub h_mm: f32,
    pub margin_mm: f32,
    pub gap_mm: f32,
}

pub const A4: Sheet = Sheet { w_mm: 210.0, h_mm: 297.0, margin_mm: 10.0, gap_mm: 1.0 };

impl Sheet {
    pub fn grid(&self, card: (f32, f32)) -> (usize, usize) {
        let n = |page: f32, c: f32| (((page - 2.0 * self.margin_mm + self.gap_mm) / (c + self.gap_mm)) as usize).max(1);
        (n(self.w_mm, card.0), n(self.h_mm, card.1))
    }

    /// Lay out one sheet. `mirrored` puts backs behind their fronts when the
    /// paper is turned over its long edge.
    pub fn compose(&self, cards: &[Pixmap], card: (f32, f32), scale: f32, mirrored: bool) -> Page {
        let (cols, rows) = self.grid(card);
        let mut pix = Pixmap::new((self.w_mm * scale) as u32, (self.h_mm * scale) as u32).unwrap();
        pix.fill(Color::WHITE);
        let (px, py) = (card.0 + self.gap_mm, card.1 + self.gap_mm);
        let x0 = (self.w_mm - cols as f32 * px + self.gap_mm) / 2.0;
        let y0 = (self.h_mm - rows as f32 * py + self.gap_mm) / 2.0;
        let mut black = Paint::default();
        black.set_color_rgba8(0, 0, 0, 255);
        let mut mark = |x: f32, y: f32, w: f32, h: f32| {
            if let Some(r) = Rect::from_xywh(x * scale, y * scale, (w * scale).max(1.0), (h * scale).max(1.0)) {
                pix.fill_rect(r, &black, Transform::identity(), None);
            }
        };
        let used_rows = cards.len().div_ceil(cols).max(1);
        let bottom = y0 + used_rows as f32 * py - self.gap_mm;
        let right = x0 + cols as f32 * px - self.gap_mm;
        for c in 0..cols {
            for x in [x0 + c as f32 * px, x0 + c as f32 * px + card.0] {
                mark(x, y0 - 5.0, 0.1, 4.0);
                mark(x, bottom + 1.0, 0.1, 4.0);
            }
        }
        for r in 0..used_rows {
            for y in [y0 + r as f32 * py, y0 + r as f32 * py + card.1] {
                mark(x0 - 5.0, y, 4.0, 0.1);
                mark(right + 1.0, y, 4.0, 0.1);
            }
        }
        for (i, p) in cards.iter().take(cols * rows).enumerate() {
            let col = if mirrored { cols - 1 - i % cols } else { i % cols };
            let x = ((x0 + col as f32 * px) * scale).round() as i32;
            let y = ((y0 + (i / cols) as f32 * py) * scale).round() as i32;
            pix.draw_pixmap(x, y, p.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        }
        Page { pix, w_mm: self.w_mm, h_mm: self.h_mm }
    }
}
