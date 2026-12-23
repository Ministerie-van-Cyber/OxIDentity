use crate::{Error, Result, Symbology};
use oxidentity_lang::l;
use rxing::pdf417::encoder::Dimensions;
use rxing::{BarcodeFormat, EncodeHints, MultiFormatWriter, Writer};

/// Modules of a symbol without quiet zone; `true` is dark. 1D codes have one row.
#[derive(Debug, Clone, PartialEq)]
pub struct Modules {
    pub w: usize,
    pub h: usize,
    pub dark: Vec<bool>,
}

pub fn encode(sym: Symbology, text: &str) -> Result<Modules> {
    encode_with(sym, text, None)
}

/// How much flatter than drawn by the encoder the modules may become. PDF417
/// rows are drawn four modules high and still scan at two.
pub(crate) fn squash(sym: Symbology) -> f32 {
    if sym == Symbology::Pdf417 { 2.0 } else { 1.0 }
}

/// Like `encode`, but PDF417 gets the number of columns that gives the largest
/// modules in a box of this width/height ratio.
pub fn encode_for(sym: Symbology, text: &str, ratio: f32) -> Result<Modules> {
    if sym != Symbology::Pdf417 {
        return encode(sym, text);
    }
    let module = |m: &Modules| (ratio / m.w as f32).min(squash(sym) / m.h as f32);
    (1..=12)
        .filter_map(|c| encode_with(sym, text, Some(c)).ok())
        .max_by(|a, b| module(a).total_cmp(&module(b)))
        .map_or_else(|| encode(sym, text), Ok)
}

fn encode_with(sym: Symbology, text: &str, columns: Option<usize>) -> Result<Modules> {
    if text.is_empty() {
        return Err(Error::msg(l("Geen inhoud", "No content")));
    }
    let digits = text.bytes().all(|b| b.is_ascii_digit());
    let need = |ok: bool, msg: &str| if ok { Ok(()) } else { Err(Error::msg(msg)) };
    match sym {
        Symbology::Ean13 => need(
            digits && matches!(text.len(), 12 | 13),
            l("EAN-13 heeft 12 of 13 cijfers nodig", "EAN-13 needs 12 or 13 digits"),
        )?,
        Symbology::Ean8 => need(
            digits && matches!(text.len(), 7 | 8),
            l("EAN-8 heeft 7 of 8 cijfers nodig", "EAN-8 needs 7 or 8 digits"),
        )?,
        Symbology::UpcA => need(
            digits && matches!(text.len(), 11 | 12),
            l("UPC-A heeft 11 of 12 cijfers nodig", "UPC-A needs 11 or 12 digits"),
        )?,
        Symbology::Itf => need(
            digits && text.len() <= 80,
            l("Interleaved 2 of 5 kan alleen cijfers bevatten", "Interleaved 2 of 5 can only hold digits"),
        )?,
        Symbology::Code128 | Symbology::Code39 | Symbology::Code93 | Symbology::Codabar => need(
            text.is_ascii() && text.len() <= 80,
            l(
                "Alleen gewone letters en cijfers, maximaal 80 tekens",
                "Only plain letters and digits, 80 characters at most",
            ),
        )?,
        _ => {}
    }
    let mut text = text.to_string();
    if sym == Symbology::Itf && text.len() % 2 == 1 {
        text.insert(0, '0');
    }
    let format = match sym {
        Symbology::Qr => BarcodeFormat::QR_CODE,
        Symbology::DataMatrix => BarcodeFormat::DATA_MATRIX,
        Symbology::Aztec => BarcodeFormat::AZTEC,
        Symbology::Pdf417 => BarcodeFormat::PDF_417,
        Symbology::Code128 => BarcodeFormat::CODE_128,
        Symbology::Code39 => BarcodeFormat::CODE_39,
        Symbology::Code93 => BarcodeFormat::CODE_93,
        Symbology::Ean13 => BarcodeFormat::EAN_13,
        Symbology::Ean8 => BarcodeFormat::EAN_8,
        Symbology::UpcA => BarcodeFormat::UPC_A,
        Symbology::Itf => BarcodeFormat::ITF,
        Symbology::Codabar => BarcodeFormat::CODABAR,
    };
    let mut hints = EncodeHints { Margin: Some("0".into()), ..Default::default() };
    if sym == Symbology::Qr {
        hints.ErrorCorrection = Some("M".into());
    }
    if let Some(c) = columns {
        hints.Pdf417Dimensions = Some(Dimensions::new(c, c, 3, 90));
    }
    if !text.is_ascii() {
        hints.CharacterSet = Some("UTF-8".into());
    }
    // The encoder panics on some odd inputs; treat that as "cannot encode".
    let m = std::panic::catch_unwind(|| MultiFormatWriter.encode_with_hints(&text, &format, 1, 1, &hints))
        .map_err(|_| Error::msg(l("Deze inhoud past niet in de barcode", "This content does not fit in the barcode")))?
        .map_err(|e| Error::msg(format!("Barcode: {e}")))?;

    let (w, h) = (m.getWidth() as usize, m.getHeight() as usize);
    let get = |x: usize, y: usize| m.get(x as u32, y as u32);
    // Trim whatever quiet zone the writer added anyway; the renderer adds its own.
    let cols: Vec<usize> = (0..w).filter(|&x| (0..h).any(|y| get(x, y))).collect();
    let rows: Vec<usize> = (0..h).filter(|&y| (0..w).any(|x| get(x, y))).collect();
    let (Some(&x0), Some(&x1), Some(&y0), Some(&y1)) = (cols.first(), cols.last(), rows.first(), rows.last()) else {
        return Err(Error::msg(l("Lege barcode", "Empty barcode")));
    };
    let y1 = if sym.is_2d() { y1 } else { y0 };
    let mut dark = vec![];
    for y in y0..=y1 {
        dark.extend((x0..=x1).map(|x| get(x, y)));
    }
    Ok(Modules { w: x1 - x0 + 1, h: y1 - y0 + 1, dark })
}
