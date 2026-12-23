#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! OxIDentity desktop program.

mod ui;

use eframe::egui;
use oxidentity_core::art;

fn main() -> eframe::Result {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    // For the installers.
    if first.as_ref().is_some_and(|a| a == "--write-icon") {
        let ok = args.next().is_some_and(|p| write_icon(p.as_ref()).is_ok());
        std::process::exit(!ok as i32);
    }
    let icon = art::logo(256);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("OxIDentity")
            .with_app_id("oxidentity")
            .with_icon(egui::IconData { width: icon.width(), height: icon.height(), rgba: icon.take_demultiplied() })
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };
    let open = first.map(std::path::PathBuf::from);
    eframe::run_native("OxIDentity", options, Box::new(move |_cc| Ok(Box::new(ui::Boot::new(open)))))
}

/// PNG, or ICO when the name asks for it.
fn write_icon(path: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    let png = art::logo(256).encode_png()?;
    let mut out = vec![];
    if path.extension().is_some_and(|e| e == "ico") {
        // One picture of 256 by 256 pixels (written as 0), stored as PNG.
        out.extend([0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 0, 32, 0]);
        out.extend((png.len() as u32).to_le_bytes());
        out.extend(22u32.to_le_bytes());
    }
    out.extend(png);
    Ok(std::fs::write(path, out)?)
}
