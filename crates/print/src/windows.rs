use crate::*;
use oxidentity_lang::{l, tr};
use std::os::windows::ffi::OsStrExt;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Printing::*;
use windows::Win32::Storage::Xps::{AbortDoc, DOCINFOW, EndDoc, EndPage, StartDocW, StartPage};
use windows::core::PCWSTR;

fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

fn fail<T>(what: &str) -> Result<T> {
    Err(Error::Msg(format!("{what}: {}", windows::core::Error::from_thread().message())))
}

pub fn printers() -> Result<Vec<String>> {
    let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    let (mut need, mut n) = (0, 0);
    unsafe {
        let _ = EnumPrintersW(flags, PCWSTR::null(), 4, None, &mut need, &mut n);
        if need == 0 {
            return Ok(vec![]);
        }
        // u64 keeps the structs inside the buffer aligned.
        let mut buf = vec![0u64; (need as usize).div_ceil(8)];
        let bytes = std::slice::from_raw_parts_mut(buf.as_mut_ptr().cast::<u8>(), need as usize);
        EnumPrintersW(flags, PCWSTR::null(), 4, Some(bytes), &mut need, &mut n)
            .map_err(|e| Error::Msg(tr!("Printers opvragen: {}", "Listing printers: {}", e.message())))?;
        let info = std::slice::from_raw_parts(buf.as_ptr().cast::<PRINTER_INFO_4W>(), n as usize);
        Ok(info.iter().filter_map(|i| i.pPrinterName.to_string().ok()).collect())
    }
}

pub fn options(_: &str) -> Vec<DriverOption> {
    vec![]
}

struct Printer(PRINTER_HANDLE);
impl Drop for Printer {
    fn drop(&mut self) {
        unsafe {
            let _ = ClosePrinter(self.0);
        }
    }
}

struct Dc(HDC);
impl Drop for Dc {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.0);
        }
    }
}

/// A DEVMODE with the driver's private data behind it.
struct DevMode(Vec<u64>);

impl DevMode {
    fn ptr(&mut self) -> *mut DEVMODEW {
        self.0.as_mut_ptr().cast()
    }
    fn get(&mut self) -> &mut DEVMODEW {
        // SAFETY: the buffer is aligned and `load` checked that it holds a full struct.
        unsafe { &mut *self.ptr() }
    }
    fn bytes(&self) -> Vec<u8> {
        self.0.iter().flat_map(|v| v.to_ne_bytes()).collect()
    }
}

/// Current settings, merged with saved ones; optionally shows the dialog.
fn load(name: &str, s: &DriverSettings, dialog: bool) -> Result<Option<DevMode>> {
    let n = wide(name);
    let pn = PCWSTR(n.as_ptr());
    unsafe {
        let mut h = PRINTER_HANDLE::default();
        OpenPrinterW(pn, &mut h, None)
            .map_err(|e| Error::Msg(tr!("Printer openen: {}", "Opening printer: {}", e.message())))?;
        let h = Printer(h);
        let size = DocumentPropertiesW(None, h.0, pn, None, None, 0);
        if size < size_of::<DEVMODEW>() as i32 {
            return fail(l("Printerinstellingen", "Printer settings"));
        }
        let words = (size as usize).div_ceil(8);
        let mut out = DevMode(vec![0; words]);
        if DocumentPropertiesW(None, h.0, pn, Some(out.ptr()), None, DM_OUT_BUFFER.0) < 0 {
            return fail(l("Printerinstellingen", "Printer settings"));
        }
        // Saved data is only usable when it came from this same driver version.
        let mut saved = DevMode(s.devmode.as_chunks::<8>().0.iter().map(|c| u64::from_ne_bytes(*c)).collect());
        let usable = saved.0.len() == words && {
            let (cur, old) = (out.get(), saved.get());
            let sig = |d: &DEVMODEW| (d.dmSpecVersion, d.dmDriverVersion, d.dmSize, d.dmDriverExtra);
            sig(cur) == sig(old)
        };
        let input = usable.then(|| saved.ptr() as *const DEVMODEW);
        let mut mode = DM_OUT_BUFFER.0;
        if usable {
            mode |= DM_IN_BUFFER.0;
        }
        if dialog {
            mode |= DM_IN_PROMPT.0;
        }
        let owner = dialog.then(|| windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow());
        match DocumentPropertiesW(owner, h.0, pn, Some(out.ptr()), input, mode) {
            1 => Ok(Some(out)),
            2 => Ok(None),
            _ => fail(l("Printerinstellingen", "Printer settings")),
        }
    }
}

pub fn overlay(_: &str) -> Overlay {
    Overlay::ByHand
}

pub fn prepare_overlay(_: &str) -> Result<()> {
    Ok(())
}

pub fn native_dialog(name: &str, s: &mut DriverSettings) -> Result<()> {
    if let Some(d) = load(name, s, true)? {
        s.devmode = d.bytes();
    }
    Ok(())
}

pub fn dpi(name: &str, s: &DriverSettings) -> Option<f32> {
    let mut dm = load(name, s, false).ok()??;
    let n = wide(name);
    unsafe {
        let dc = CreateICW(PCWSTR::null(), PCWSTR(n.as_ptr()), PCWSTR::null(), Some(dm.ptr()));
        if dc.is_invalid() {
            return None;
        }
        let dc = Dc(dc);
        Some(GetDeviceCaps(Some(dc.0), LOGPIXELSX) as f32)
    }
}

pub fn print(name: &str, job: &Job) -> Result<()> {
    let Some(mut dm) = load(name, job.settings, false)? else {
        return fail(l("Printerinstellingen", "Printer settings"));
    };
    let first = &job.pages[0];
    if job.settings.devmode.is_empty() {
        // Nothing chosen by the user: follow the design.
        let d = dm.get();
        d.dmFields |= DM_ORIENTATION;
        d.Anonymous1.Anonymous1.dmOrientation = if first.w_mm > first.h_mm { 2 } else { 1 };
        if job.pages.len() > 1 {
            d.dmFields |= DM_DUPLEX;
            d.dmDuplex = DMDUP_VERTICAL;
        }
    }
    let n = wide(name);
    let title = wide(job.title);
    let output = job.output.map(wide);
    unsafe {
        let dc = CreateDCW(PCWSTR::null(), PCWSTR(n.as_ptr()), PCWSTR::null(), Some(dm.ptr()));
        if dc.is_invalid() {
            return fail(l("Printer openen", "Opening printer"));
        }
        let dc = Dc(dc);
        let info = DOCINFOW {
            cbSize: size_of::<DOCINFOW>() as i32,
            lpszDocName: PCWSTR(title.as_ptr()),
            lpszOutput: output.as_ref().map_or(PCWSTR::null(), |o| PCWSTR(o.as_ptr())),
            ..Default::default()
        };
        if StartDocW(dc.0, &info) <= 0 {
            return fail(l("Afdrukken starten", "Starting to print"));
        }
        for (i, p) in job.pages.iter().enumerate() {
            if StartPage(dc.0) <= 0 {
                AbortDoc(dc.0);
                return fail(l("Afdrukken", "Printing"));
            }
            if let Err(e) = page(dc.0, p, if i == 0 { job.mag } else { &[] }) {
                AbortDoc(dc.0);
                return Err(e);
            }
            if EndPage(dc.0) <= 0 {
                AbortDoc(dc.0);
                return fail(l("Afdrukken", "Printing"));
            }
        }
        if EndDoc(dc.0) <= 0 {
            return fail(l("Afdrukken afronden", "Finishing the print"));
        }
    }
    Ok(())
}

unsafe fn page(dc: HDC, p: &Page, mag: &[String]) -> Result<()> {
    unsafe {
        let cap = |i| GetDeviceCaps(Some(dc), i);
        for (i, m) in mag.iter().enumerate() {
            // Drivers intercept these text commands and encode instead of print.
            let t: Vec<u16> = m.encode_utf16().collect();
            if !TextOutW(dc, 0, i as i32 * 40, &t).as_bool() {
                return fail(l("Magneetstrip", "Magnetic stripe"));
            }
        }
        let (dx, dy) = (cap(LOGPIXELSX) as f32 / 25.4, cap(LOGPIXELSY) as f32 / 25.4);
        let (pw, ph) = (cap(PHYSICALWIDTH), cap(PHYSICALHEIGHT));
        let (ox, oy) = (cap(PHYSICALOFFSETX), cap(PHYSICALOFFSETY));

        // Some drivers ignore the requested orientation.
        let turned;
        let (pix, w_mm, h_mm) = if (p.w_mm > p.h_mm) != (pw > ph) && p.w_mm != p.h_mm {
            turned = oxidentity_core::render::quarter_turns(p.pix.clone(), 1);
            (&turned, p.h_mm, p.w_mm)
        } else {
            (&p.pix, p.w_mm, p.h_mm)
        };
        let (mut w, mut h) = ((w_mm * dx).round() as i32, (h_mm * dy).round() as i32);
        // Drivers report slightly different card sizes; fill the card edge to edge.
        if (w - pw).abs() as f32 <= 4.0 * dx && (h - ph).abs() as f32 <= 4.0 * dy {
            (w, h) = (pw, ph);
        }
        let bgra: Vec<u8> = pix.pixels().iter().flat_map(|c| [c.blue(), c.green(), c.red(), 0]).collect();
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: pix.width() as i32,
                biHeight: -(pix.height() as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // COLORONCOLOR never blends, so pure black stays pure black.
        SetStretchBltMode(dc, COLORONCOLOR);
        let n = StretchDIBits(
            dc,
            -ox,
            -oy,
            w,
            h,
            0,
            0,
            pix.width() as i32,
            pix.height() as i32,
            Some(bgra.as_ptr().cast()),
            &bmi,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        if n == 0 { fail(l("Afbeelding naar printer sturen", "Sending picture to printer")) } else { Ok(()) }
    }
}
