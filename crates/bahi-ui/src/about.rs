//! The About dialog: name, version, build, the data folder and the FalseAvarn website.

use crate::{App, paths, theme};
use eframe::egui::{self, RichText, vec2};
use fastframe_ui::Dialog;

pub const WEBSITE: &str = "https://falseavarn.com";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BUILD: &str = env!("BAHI_GIT");
pub const TARGET: &str = env!("BAHI_TARGET");

/// One line for a bug report: "Bahi 0.1.0 (abc12345, x86_64-unknown-linux-gnu)".
pub fn summary() -> String {
    format!("Bahi {VERSION} ({BUILD}, {TARGET})")
}

impl App {
    pub fn about_window(&mut self, ctx: &egui::Context) {
        if !self.about {
            return;
        }
        let dir = paths::app_dir().display().to_string();
        let logo = self.logo.as_ref().map(|l| l.id());
        let mut open = true;
        Dialog::new("about")
            .title("About Bahi")
            .width(420.0)
            .centered()
            .show(ctx, &mut open, |ui| {
                ui.horizontal(|ui| {
                    if let Some(id) = logo {
                        let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), egui::Sense::hover());
                        ui.painter().image(
                            id,
                            r,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            egui::Color32::WHITE,
                        );
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Bahi").size(24.0).color(theme::EMBER).strong());
                        ui.label(theme::muted(format!("Version {VERSION}")));
                        ui.label(theme::muted(format!("Build {BUILD}, {TARGET}")).size(12.0));
                    });
                });
                ui.add_space(8.0);
                ui.label("A private expense tracker. It reads your bank statements on this computer and sends nothing out.");
                ui.add_space(8.0);
                ui.label(theme::muted("Your data folder").size(12.0));
                ui.label(RichText::new(&dir).monospace().size(12.0));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(fastframe_ui::Button::new("Copy build info").small()).clicked() {
                        ui.ctx().copy_text(summary());
                    }
                    if ui.add(fastframe_ui::Button::new("Copy data folder").small()).clicked() {
                        ui.ctx().copy_text(dir.clone());
                    }
                });
                ui.add_space(10.0);
                ui.hyperlink_to("falseavarn.com", WEBSITE);
                ui.label(
                    theme::muted("Made by FalseAvarn. MIT licence. Fonts: Inter, Space Grotesk and JetBrains Mono (SIL OFL). Icons: Phosphor (MIT).")
                        .size(12.0),
                );
            });
        self.about = open;
    }
}
