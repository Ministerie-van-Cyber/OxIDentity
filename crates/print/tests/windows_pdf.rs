//! Real GDI printing through the PDF printer that ships with Windows.
#![cfg(windows)]
use oxidentity_core::{pdf::Page, render::*, templates::TEMPLATES};
use oxidentity_print::*;

/// A driver that waits for a window nobody sees would hang the whole run.
#[test]
fn prints_through_gdi() {
    let t = std::thread::spawn(print_card);
    for _ in 0..180 {
        if t.is_finished() {
            return t.join().unwrap();
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    panic!("printing hangs; see the last line above for how far it came");
}

fn print_card() {
    let name = "Microsoft Print to PDF";
    let all = printers().unwrap();
    println!("printers: {all:?}");
    if !all.iter().any(|p| p == name) {
        println!("SKIPPED: {name} not installed");
        return;
    }
    let s = DriverSettings::default();
    println!("dpi: {}", dpi(name, &s));
    let p = TEMPLATES[2].build();
    let mut r = Renderer::new();
    let pages: Vec<Page> = p
        .sides()
        .map(|side| Page {
            pix: r.side(&p, side, Card { record: None, number: 1, preview: true }, dpi_scale(300.0)),
            w_mm: p.size_mm.0,
            h_mm: p.size_mm.1,
        })
        .collect();
    let out = std::env::temp_dir().join("oxidentity-gdi.pdf");
    let _ = std::fs::remove_file(&out);
    println!("sending {} pages", pages.len());
    print(name, &Job { title: "test", pages: &pages, overlay: &[], settings: &s, mag: &[], output: Some(&out) })
        .unwrap();
    println!("sent");
    // The spooler finishes the file in the background.
    for _ in 0..60 {
        if std::fs::read(&out).is_ok_and(|b| b.starts_with(b"%PDF") && b.len() > 5000) {
            println!("GDI output written");
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    panic!("no PDF was produced");
}
