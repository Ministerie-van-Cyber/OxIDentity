use oxidentity_core::{render::*, *};
use rxing::{BarcodeFormat, DecodeHintValue, DecodeHints};
use std::collections::HashSet;
use tiny_skia::Pixmap;

fn card(r: Option<&Record>) -> Card<'_> {
    Card { record: r, number: 1, preview: false }
}

fn luma(p: &Pixmap) -> Vec<u8> {
    p.pixels().iter().map(|c| ((c.red() as u32 + c.green() as u32 + c.blue() as u32) / 3) as u8).collect()
}

fn format_of(s: Symbology) -> BarcodeFormat {
    match s {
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
    }
}

/// Every symbology must be readable from a 300 dpi card, also when turned.
#[test]
fn barcodes_scan() {
    let mut r = Renderer::new();
    for (s, label) in Symbology::ALL {
        let (content, expect) = match s {
            Symbology::Ean13 => ("871125300120", "8711253001202"),
            Symbology::Ean8 => ("9638507", "96385074"),
            Symbology::UpcA => ("03600029145", "036000291452"),
            Symbology::Itf => ("12345678", "12345678"),
            Symbology::Codabar => ("A12345B", "12345"),
            _ => ("KEV-12345", "KEV-12345"),
        };
        for rotation in [0.0, 90.0, 180.0] {
            let mut p = Project::default();
            let (w, h) = if s.is_2d() { (50.0, 40.0) } else { (52.0, 18.0) };
            let mut e = Element::new(
                "b",
                (15.0, if s.is_2d() { 6.0 } else { 18.0 }, w, h),
                Kind::Barcode(Barcode { symbology: s, text: content.into(), show_text: true, ..Default::default() }),
            );
            e.rotation = rotation;
            e.k_panel = true;
            p.front.elements.push(e);
            assert!(r.problems(&p, card(None), 300.0).is_empty(), "{label}");
            let pix = r.side(&p, &p.front, card(None), dpi_scale(300.0));
            let mut hints = DecodeHints::default().with(DecodeHintValue::TryHarder(true));
            hints = hints.with(DecodeHintValue::PossibleFormats(HashSet::from([format_of(s)])));
            let got =
                rxing::helpers::detect_in_luma_with_hints(luma(&pix), pix.width(), pix.height(), None, &mut hints)
                    .unwrap_or_else(|e| panic!("{label} {rotation}: {e}"));
            let text = got.getText().trim_matches(|c: char| s == Symbology::Codabar && c.is_alphabetic());
            assert_eq!(text, expect, "{label} {rotation}");
        }
    }
}

#[test]
fn k_panel_is_pure_black() {
    let mut p = Project::default();
    for (y, rotation) in [(5.0, 0.0), (25.0, 12.0)] {
        let mut e = Element::new(
            "t",
            (10.0, y, 60.0, 14.0),
            Kind::Text(Text { text: "Zwart".into(), size_pt: 24.0, ..Default::default() }),
        );
        e.k_panel = true;
        e.rotation = rotation;
        p.front.elements.push(e);
    }
    let pix = Renderer::new().side(&p, &p.front, card(None), dpi_scale(300.0));
    let mut black = 0;
    for c in pix.pixels() {
        let v = (c.red(), c.green(), c.blue());
        assert!(v == (0, 0, 0) || v == (255, 255, 255), "{v:?}");
        black += (v.0 == 0) as usize;
    }
    assert!(black > 2000);
}

/// Bounding box of ink, in mm.
fn ink(p: &Pixmap, scale: f32) -> (f32, f32) {
    let w = p.width() as usize;
    let xs: Vec<usize> = luma(p).iter().enumerate().filter(|(_, l)| **l < 128).map(|(i, _)| i % w).collect();
    (*xs.iter().min().unwrap() as f32 / scale, *xs.iter().max().unwrap() as f32 / scale)
}

#[test]
fn autofit_and_alignment() {
    let mut r = Renderer::new();
    let s = dpi_scale(300.0);
    let mut p = Project::default();
    let t = Text { text: "Een hele lange naam die nooit past".into(), size_pt: 24.0, ..Default::default() };
    p.front.elements.push(Element::new("t", (10.0, 10.0, 40.0, 10.0), Kind::Text(t.clone())));
    let (a, b) = ink(&r.side(&p, &p.front, card(None), s), s);
    assert!(a >= 9.9 && b <= 50.2 && b > 45.0, "{a} {b}");
    p.front.elements[0].kind = Kind::Text(Text { text: "kort".into(), align: HAlign::Right, size_pt: 10.0, ..t });
    let (a, b) = ink(&r.side(&p, &p.front, card(None), s), s);
    assert!(a > 35.0 && (49.0..50.2).contains(&b), "{a} {b}");
}

#[test]
fn save_load_and_share() {
    let mut p = templates::TEMPLATES[2].build();
    let mut png = std::io::Cursor::new(vec![]);
    image::RgbImage::from_fn(300, 400, |x, y| image::Rgb([x as u8, y as u8, 90]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let id = p.assets.add_image(png.get_ref()).unwrap();
    p.records.push([("Voornaam".to_string(), "Jan".to_string()), ("Foto".to_string(), id.clone())].into());
    let back = file::from_bytes(&file::to_bytes(&p.clone().into()).unwrap()).unwrap().cards.remove(0);
    assert_eq!(back, p);
    let shared = file::to_bytes(&p.without_data().into()).unwrap();
    let shared = file::from_bytes(&shared).unwrap().cards.remove(0);
    // Records and the uploaded photo are gone; built-in artwork may remain.
    assert!(shared.records.is_empty() && shared.assets.get(&id).is_none());
    assert_eq!(shared.front, p.front);
    assert!(file::from_bytes(b"nonsense").is_err());
}

#[test]
fn templates_have_no_problems() {
    let r = Renderer::new();
    for t in templates::TEMPLATES {
        let p = t.build();
        assert_eq!(p.missing_fields(), Vec::<String>::new(), "{}", t.name());
        let rec: Record = p.fields.iter().map(|f| (f.clone(), "10012345".to_string())).collect();
        let probs = r.problems(&p, Card { record: Some(&rec), number: 1, preview: false }, 300.0);
        assert!(probs.iter().all(|p| p.starts_with("Foto")), "{}: {probs:?}", t.name());
    }
}

#[test]
fn conditions_hide_elements() {
    let mut p = Project::default();
    let mut e = Element::new("s", (0.0, 0.0, 85.6, 54.0), Kind::Shape(Shape::default()));
    e.condition = Some(Condition { field: "Rol".into(), op: CondOp::Equals, value: "bhv".into() });
    p.front.elements.push(e);
    let mut r = Renderer::new();
    let mut white = |v: &str| {
        let rec: Record = [("Rol".to_string(), v.to_string())].into();
        let pix = r.side(&p, &p.front, card(Some(&rec)), 4.0);
        pix.pixels()[500].red() == 255
    };
    assert!(!white("BHV"));
    assert!(white("gast"));
}

#[test]
fn varnish_stays_out_of_the_print() {
    let mut p = Project::default();
    let plain = p.clone();
    let block = Kind::Shape(Shape { fill: Some(Fill::Solid(Color::WHITE)), ..Default::default() });
    let e = Element::new("lak", (10.0, 10.0, 20.0, 10.0), block);
    p.front.elements.push(Element { overlay: true, ..e });
    let mut r = Renderer::new();
    let s = dpi_scale(300.0);
    let at = |m: &Pixmap| (m.pixel(200, 150).unwrap().red(), m.pixel(600, 400).unwrap().red());
    assert!(r.overlay(&plain, &plain.front, card(None), s).is_none());
    // Covered everywhere except the pattern, or the other way round.
    assert_eq!(at(&r.overlay(&p, &p.front, card(None), s).unwrap()), (255, 0));
    p.front.varnish_only_pattern = true;
    assert_eq!(at(&r.overlay(&p, &p.front, card(None), s).unwrap()), (0, 255));
    let real = Card { preview: false, ..card(None) };
    assert_eq!(r.side(&p, &p.front, real, s).data(), r.side(&plain, &plain.front, real, s).data());
    let seen = Card { preview: true, ..card(None) };
    assert_ne!(r.side(&p, &p.front, seen, s).data(), r.side(&plain, &plain.front, seen, s).data());
}

#[test]
fn files_from_before_bundles_still_open() {
    use std::io::Write;
    let mut p = oxidentity_core::templates::TEMPLATES[2].build();
    p.version = 2;
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    z.start_file("project.json", zip::write::SimpleFileOptions::default()).unwrap();
    z.write_all(&serde_json::to_vec(&p).unwrap()).unwrap();
    let b = file::from_bytes(&z.finish().unwrap().into_inner()).unwrap();
    assert_eq!((b.name, b.cards[0].fields.clone()), (p.name, p.fields));
}
