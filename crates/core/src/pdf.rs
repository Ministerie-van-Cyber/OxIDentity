//! Minimal PDF writer: one full-page RGB bitmap per page.

use flate2::{Compression, write::ZlibEncoder};
use std::io::{self, Write};
use tiny_skia::Pixmap;

pub struct Page {
    pub pix: Pixmap,
    pub w_mm: f32,
    pub h_mm: f32,
}

/// Writes pages as they come, so a long batch does not pile up in memory.
pub struct Writer<W: Write> {
    out: W,
    pos: usize,
    /// Byte offset of every object, index = object id - 1.
    offsets: Vec<usize>,
    pages: usize,
}

impl<W: Write> Writer<W> {
    pub fn new(out: W) -> io::Result<Self> {
        let mut w = Writer { out, pos: 0, offsets: vec![0; 2], pages: 0 };
        w.put(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n")?;
        Ok(w)
    }

    fn put(&mut self, b: &[u8]) -> io::Result<()> {
        self.pos += b.len();
        self.out.write_all(b)
    }

    fn obj(&mut self, id: usize, body: &[u8]) -> io::Result<()> {
        if self.offsets.len() < id {
            self.offsets.resize(id, 0);
        }
        self.offsets[id - 1] = self.pos;
        self.put(format!("{id} 0 obj\n").as_bytes())?;
        self.put(body)?;
        self.put(b"\nendobj\n")
    }

    pub fn page(&mut self, p: &Page) -> io::Result<()> {
        let id = 3 + self.pages * 3;
        self.pages += 1;
        let (w, h) = (p.w_mm * 72.0 / 25.4, p.h_mm * 72.0 / 25.4);
        self.obj(id, format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w:.3} {h:.3}] /Contents {} 0 R /Resources << /XObject << /I {} 0 R >> >> >>",
            id + 1, id + 2).as_bytes())?;
        let content = format!("{w:.3} 0 0 {h:.3} 0 0 cm /I Do");
        self.obj(id + 1, format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()).as_bytes())?;
        let mut z = ZlibEncoder::new(vec![], Compression::fast());
        z.write_all(&rgb(&p.pix))?;
        let data = z.finish()?;
        let mut body = format!(
            "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
            p.pix.width(), p.pix.height(), data.len()).into_bytes();
        body.extend(data);
        body.extend(b"\nendstream");
        self.obj(id + 2, &body)
    }

    pub fn finish(mut self) -> io::Result<W> {
        let kids: String = (0..self.pages).map(|i| format!("{} 0 R ", 3 + i * 3)).collect();
        self.obj(1, b"<< /Type /Catalog /Pages 2 0 R >>")?;
        self.obj(2, format!("<< /Type /Pages /Count {} /Kids [ {kids}] >>", self.pages).as_bytes())?;
        let xref = self.pos;
        let mut t = format!("xref\n0 {}\n0000000000 65535 f \n", self.offsets.len() + 1);
        for o in &self.offsets {
            t.push_str(&format!("{o:010} 00000 n \n"));
        }
        t.push_str(&format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", self.offsets.len() + 1));
        self.put(t.as_bytes())?;
        self.out.flush()?;
        Ok(self.out)
    }
}

pub fn write(pages: &[Page]) -> Vec<u8> {
    let run = || -> io::Result<Vec<u8>> {
        let mut w = Writer::new(vec![])?;
        for p in pages {
            w.page(p)?;
        }
        w.finish()
    };
    run().expect("writing to memory")
}

/// Opaque RGB bytes (rendered cards always have an opaque background).
pub fn rgb(p: &Pixmap) -> Vec<u8> {
    p.pixels().iter().flat_map(|c| [c.red(), c.green(), c.blue()]).collect()
}
