//! What the Evolis driver for Linux expects, as found by feeding it test cards.
//!
//! - It prints a sheet that is a little larger than the card. A card-sized page
//!   leaves a thin white edge.
//! - A varnish pattern is a file in `/etc/printers/<printer>/`: width, height
//!   and bits per pixel as 32-bit little endian numbers, then rows padded to
//!   four bytes. Black pixels get varnish. The rows run along the long edge.
//! - Its package opens `/etc/printers` to the group `lp` only, and the driver
//!   keeps settings of its own in there.
//! - `FPageRotate180` turns the print but not the varnish.

use oxidentity_core::{
    pdf::Page,
    render::{Pixmap, quarter_turns},
};
use std::path::{Path, PathBuf};

/// Dots of the sheet at 300 dpi, long edge first.
pub const SHEET: (u32, u32) = (1016, 648);
const MM: f32 = 25.4 / 300.0;
const PREFIX: &str = "oxidentity-";

/// Grow to `w` by `h` by repeating the outermost pixels, or cut to size.
fn grow(p: &Pixmap, w: u32, h: u32) -> Pixmap {
    let mut out = Pixmap::new(w, h).expect("positive size");
    let (pw, ph) = (p.width() as i64, p.height() as i64);
    let (dx, dy) = ((w as i64 - pw).div_euclid(2), (h as i64 - ph).div_euclid(2));
    let src = p.pixels();
    for (i, q) in out.pixels_mut().iter_mut().enumerate() {
        let x = (i as i64 % w as i64 - dx).clamp(0, pw - 1);
        let y = (i as i64 / w as i64 - dy).clamp(0, ph - 1);
        *q = src[(y * pw + x) as usize];
    }
    out
}

/// Shell script that lets user `$1` write in folder `$2`. The owner stays as it
/// is and `lp`, which runs the driver, keeps its access.
pub const GRANT: &str = r#"mkdir -p "$2" && setfacl -m "u:$1:x" "${2%/*}" && setfacl -m "u:$1:rwx,g:lp:rwx" "$2""#;

/// Fill the sheet and stand it upright, so the print system has no reason to
/// turn it. `None` for cards of another size.
fn upright(p: &Pixmap, (w_mm, h_mm): (f32, f32)) -> Option<Pixmap> {
    let (long, short) = (SHEET.0 as f32 * MM, SHEET.1 as f32 * MM);
    let fits = |a: f32, b: f32| (a - b).abs() < 1.5;
    if !fits(w_mm.max(h_mm), long) || !fits(w_mm.min(h_mm), short) {
        return None;
    }
    // Each edge has its own scale: a card is a whole number of dots, and the
    // rounding of the short edge is a dot too many on the long one.
    let (w, h) = if w_mm > h_mm { (long, short) } else { (short, long) };
    let p = grow(p, (w * p.width() as f32 / w_mm).round() as u32, (h * p.height() as f32 / h_mm).round() as u32);
    Some(if w_mm > h_mm { quarter_turns(p, 3) } else { p })
}

pub fn sheet(p: &Page) -> Option<Page> {
    let pix = upright(&p.pix, (p.w_mm, p.h_mm))?;
    Some(Page { pix, w_mm: SHEET.1 as f32 * MM, h_mm: SHEET.0 as f32 * MM })
}

/// The pattern file for a page drawn at 300 dpi.
pub fn pattern(mask: &Pixmap, size_mm: (f32, f32), turned: bool) -> Option<Vec<u8>> {
    let mut p = upright(mask, size_mm).filter(|p| (p.height(), p.width()) == SHEET)?;
    if turned {
        p = quarter_turns(p, 2);
    }
    let stride = SHEET.0.div_ceil(32) as usize * 4;
    let mut out: Vec<u8> = [SHEET.0, SHEET.1, 1].iter().flat_map(|v| v.to_le_bytes()).collect();
    let px = p.pixels();
    for x in 0..SHEET.1 as usize {
        let mut row = vec![0xFF; stride];
        for y in 0..SHEET.0 as usize {
            if px[y * SHEET.1 as usize + x].red() < 128 {
                row[y / 8] &= !(0x80 >> (y % 8));
            }
        }
        out.extend(row);
    }
    Some(out)
}

pub fn folder(printer: &str) -> PathBuf {
    Path::new("/etc/printers").join(printer)
}

/// Store a pattern and return the name to give to the driver. The name follows
/// from the content, so waiting jobs never get each other's pattern.
pub fn store(dir: &Path, data: &[u8]) -> std::io::Result<String> {
    // FNV-1a
    let hash = data.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3));
    let name = format!("{PREFIX}{hash:016x}");
    let tmp = dir.join(format!("{name}.{}", std::process::id()));
    std::fs::write(&tmp, data)?;
    // The driver runs as another user.
    #[cfg(unix)]
    std::fs::set_permissions(&tmp, std::os::unix::fs::PermissionsExt::from_mode(0o644))?;
    std::fs::rename(tmp, dir.join(&name))?;
    Ok(name)
}

/// Remove our patterns that have not been used for a week.
pub fn clean(dir: &Path) {
    let old = |e: &std::fs::DirEntry| {
        e.file_name().to_string_lossy().starts_with(PREFIX)
            && e.metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|d| d.as_secs() > 7 * 86_400))
    };
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten().filter(old) {
        let _ = std::fs::remove_file(e.path());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// White card with a black block in the top left corner.
    fn card() -> Pixmap {
        let mut p = Pixmap::new(1011, 638).unwrap();
        for (i, c) in p.data_mut().chunks_mut(4).enumerate() {
            let v = if i % 1011 < 200 && i / 1011 < 100 { 0 } else { 255 };
            c.copy_from_slice(&[v, v, v, 255]);
        }
        p
    }

    #[test]
    fn sheet_has_no_white_edge() {
        let s = sheet(&Page { pix: card(), w_mm: 85.6, h_mm: 53.98 }).unwrap();
        assert_eq!((s.pix.width(), s.pix.height()), (648, 1016));
        // A quarter turn to the left puts the top left corner at the bottom left.
        assert_eq!(s.pix.pixel(0, 1015).unwrap().red(), 0);
        assert_eq!(s.pix.pixel(0, 0).unwrap().red(), 255);
        assert!(sheet(&Page { pix: card(), w_mm: 98.5, h_mm: 67.0 }).is_none());
    }

    #[test]
    fn pattern_file() {
        let size = (85.6, 53.98);
        let f = pattern(&card(), size, false).unwrap();
        assert_eq!(f.len(), 12 + 128 * 648);
        assert_eq!(f[..12], [0xF8, 3, 0, 0, 0x88, 2, 0, 0, 1, 0, 0, 0]);
        let black: u32 = f[12..].iter().map(|b| b.count_zeros()).sum();
        // The block grows with the sheet on its two outer sides.
        assert_eq!(black, 202 * 105);
        // Row 0 is the left edge of the upright sheet; it ends in the block.
        assert_eq!((f[12], f[12 + 126]), (0xFF, 0));
        let turned = pattern(&card(), size, true).unwrap();
        // Both the order of the rows and the dots within them turn around.
        assert_eq!((turned[12 + 647 * 128], turned[12 + 647 * 128 + 126], turned[12]), (0, 0xFF, 0xFF));
    }

    #[test]
    fn upright_card_keeps_its_pattern() {
        let mask = quarter_turns(card(), 1);
        assert_eq!((mask.width(), mask.height()), (638, 1011));
        assert!(pattern(&mask, (53.98, 85.6), false).is_some());
        let s = sheet(&Page { pix: mask, w_mm: 53.98, h_mm: 85.6 }).unwrap();
        assert_eq!((s.pix.width(), s.pix.height()), (648, 1016));
    }

    #[test]
    fn stores_by_content() {
        let d = tempfile::tempdir().unwrap();
        let a = store(d.path(), b"one").unwrap();
        assert_eq!(a, store(d.path(), b"one").unwrap());
        assert_ne!(a, store(d.path(), b"two").unwrap());
        clean(d.path());
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 2);
    }
}
