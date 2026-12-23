//! A splash screen shown while the fonts load, so the window never looks frozen.

use super::App;
use eframe::egui::{self, Color32};
use oxidentity_core::{art, render::Renderer};
use oxidentity_lang::l;
use std::path::PathBuf;
use std::time::Instant;

/// Wraps the real app: shows a splash and builds the app once its renderer
/// (slow because of system fonts) is ready on a background thread.
pub struct Boot {
    open: Option<PathBuf>,
    started: Instant,
    themed: bool,
    loading: Option<std::thread::JoinHandle<Renderer>>,
    app: Option<App>,
    logo: Option<egui::TextureHandle>,
}

impl Boot {
    pub fn new(open: Option<PathBuf>) -> Self {
        Boot { open, started: Instant::now(), themed: false, loading: None, app: None, logo: None }
    }
}

/// Keep the splash up at least this long, so a fast machine does not just flash.
const MIN_SPLASH: f32 = 1.1;

impl eframe::App for Boot {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.themed {
            super::theme(&ctx);
            self.themed = true;
            self.loading = Some(std::thread::spawn(Renderer::new));
        }
        if self.app.is_none() {
            let ready = self.loading.as_ref().is_some_and(|h| h.is_finished());
            if ready && self.started.elapsed().as_secs_f32() >= MIN_SPLASH {
                let renderer = self.loading.take().unwrap().join().unwrap_or_else(|_| Renderer::new());
                self.app = Some(App::with_renderer(&ctx, self.open.take(), renderer));
            }
        }
        if let Some(app) = &mut self.app {
            app.ui(ui, frame);
            return;
        }
        self.splash(ui);
        ctx.request_repaint();
    }
}

impl Boot {
    fn splash(&mut self, ui: &mut egui::Ui) {
        let t = self.started.elapsed().as_secs_f32();
        let rect = ui.max_rect();
        let p = ui.painter();
        p.rect_filled(rect, 0.0, Color32::from_rgb(0x0B, 0x3F, 0x39));
        let mid = rect.center();

        // The logo, bobbing gently.
        let bob = (t * 2.2).sin() * 4.0;
        let tex = self.logo.get_or_insert_with(|| {
            let pm = art::logo(256);
            let rgba = pm.data();
            let img = egui::ColorImage::from_rgba_premultiplied([256, 256], rgba);
            ui.ctx().load_texture("logo", img, egui::TextureOptions::LINEAR)
        });
        let s = 132.0;
        let r = egui::Rect::from_center_size(egui::pos2(mid.x, mid.y - 70.0 + bob), egui::vec2(s, s));
        p.image(tex.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);

        // Wordmark and tagline.
        p.text(
            egui::pos2(mid.x, mid.y + 36.0),
            egui::Align2::CENTER_CENTER,
            "OxIDentity",
            egui::FontId::new(40.0, egui::FontFamily::Name("bold".into())),
            Color32::WHITE,
        );
        p.text(
            egui::pos2(mid.x, mid.y + 70.0),
            egui::Align2::CENTER_CENTER,
            l("Kaarten ontwerpen, printen en coderen", "Design, print and encode cards"),
            egui::FontId::proportional(15.0),
            Color32::from_rgb(0xBF, 0xDF, 0xD9),
        );

        // A slim bar sweeping back and forth.
        let bar = egui::Rect::from_center_size(egui::pos2(mid.x, mid.y + 110.0), egui::vec2(220.0, 5.0));
        p.rect_filled(bar, 2.5, Color32::from_rgb(0x0A, 0x2E, 0x2A));
        let w = 70.0;
        let x = bar.left() + (bar.width() - w) * (0.5 - 0.5 * (t * 2.2).cos());
        p.rect_filled(
            egui::Rect::from_min_size(egui::pos2(x, bar.top()), egui::vec2(w, bar.height())),
            2.5,
            Color32::from_rgb(0x7F, 0xD8, 0xC9),
        );
        p.text(
            egui::pos2(mid.x, mid.y + 134.0),
            egui::Align2::CENTER_CENTER,
            l("Lettertypen laden…", "Loading fonts…"),
            egui::FontId::proportional(12.0),
            Color32::from_rgb(0x8F, 0xB8, 0xB1),
        );
    }
}
