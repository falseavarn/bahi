//! Start-up splash: the window starts as a small borderless card with the logo and name while the
//! database opens on a worker thread. When the data is ready `Boot` turns the same window into the
//! app window and hands every frame to `App`.

use crate::{App, data::Data, theme};
use bahi_core::store::Store;
use eframe::egui::{
    self, Align2, Color32, FontFamily, FontId, Rect, Stroke, StrokeKind, ViewportCommand, vec2,
};
use std::{
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

// shortcut: fixed minimum so a fast load does not flash, drop it if start-up gets slow.
const MIN_SHOW: Duration = Duration::from_millis(2000);

enum State {
    Loading(Receiver<Result<(Store, Data), String>>),
    /// Data is loaded; the window is growing. `Instant` is when the grow was asked for.
    Ready(Box<App>, Instant),
    Failed(String),
}

pub struct Boot {
    state: State,
    db_path: String,
    since: Instant,
    logo: egui::TextureHandle,
}

impl Boot {
    pub fn start(ctx: &egui::Context, db_path: String) -> Boot {
        let (tx, rx) = channel();
        let (path, repaint) = (db_path.clone(), ctx.clone());
        std::thread::spawn(move || {
            let open = || {
                if let Some(dir) = std::path::Path::new(&path).parent() {
                    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                }
                let store = Store::open(&path).map_err(|e| e.to_string())?;
                let data = Data::load(&store)?;
                Ok((store, data))
            };
            let _ = tx.send(open());
            repaint.request_repaint();
        });
        let icon =
            eframe::icon_data::from_png_bytes(include_bytes!("../assets/icons/bahi-256.png"))
                .expect("bahi-256.png is valid");
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [icon.width as usize, icon.height as usize],
            &icon.rgba,
        );
        Boot {
            state: State::Loading(rx),
            db_path,
            since: Instant::now(),
            logo: ctx.load_texture("splash-logo", image, egui::TextureOptions::LINEAR),
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let State::Loading(rx) = &self.state else {
            return;
        };
        if self.since.elapsed() < MIN_SHOW {
            return;
        }
        match rx.try_recv() {
            Ok(Ok((store, data))) => {
                let app = App::new(self.db_path.clone(), store, data);
                self.state = State::Ready(Box::new(app), Instant::now());
                ctx.send_viewport_cmd(ViewportCommand::Decorations(true));
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(1280.0, 820.0)));
                ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(vec2(960.0, 600.0)));
                if let Some(c) = ViewportCommand::center_on_screen(ctx) {
                    ctx.send_viewport_cmd(c);
                }
            }
            Ok(Err(e)) => {
                // A borderless window cannot be closed, so bring the title bar back.
                ctx.send_viewport_cmd(ViewportCommand::Decorations(true));
                self.state = State::Failed(e);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(_) => {
                ctx.send_viewport_cmd(ViewportCommand::Decorations(true));
                self.state = State::Failed("Start-up stopped before the data loaded.".into());
            }
        }
    }

    fn card(&self, ui: &mut egui::Ui, status: &str, failed: bool) {
        let card = ui.max_rect();
        let p = ui.painter();
        p.rect_filled(card, 10.0, theme::RAISED);
        p.rect_stroke(
            card,
            10.0,
            Stroke::new(1.0, theme::ACTIVE),
            StrokeKind::Inside,
        );

        let logo = Rect::from_center_size(card.center_top() + vec2(0.0, 62.0), vec2(64.0, 64.0));
        p.image(
            self.logo.id(),
            logo,
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        p.text(
            card.center_top() + vec2(0.0, 122.0),
            Align2::CENTER_CENTER,
            "Bahi",
            FontId::new(30.0, FontFamily::Name("SpaceGrotesk".into())),
            theme::CANVAS,
        );
        let color = if failed { theme::WARN } else { theme::MUTED };
        p.text(
            card.center_top() + vec2(0.0, 156.0),
            Align2::CENTER_CENTER,
            status,
            FontId::proportional(13.0),
            color,
        );
        if !failed {
            // Indeterminate bar: an Ember segment sliding along a sunk track.
            let track =
                Rect::from_center_size(card.center_top() + vec2(0.0, 182.0), vec2(160.0, 3.0));
            p.rect_filled(track, 1.5, theme::SUNK);
            let t = (self.since.elapsed().as_secs_f32() * 0.9).fract();
            let w = 56.0;
            let x = track.left() + (track.width() + w) * t - w;
            let seg = Rect::from_min_max(
                egui::pos2(x.max(track.left()), track.top()),
                egui::pos2((x + w).min(track.right()), track.bottom()),
            );
            p.rect_filled(seg, 1.5, theme::EMBER);
        }
        p.text(
            card.right_bottom() - vec2(14.0, 12.0),
            Align2::RIGHT_BOTTOM,
            "by falseavarn",
            FontId::proportional(12.0),
            theme::MUTED,
        );
    }
}

impl eframe::App for Boot {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.poll(&ui.ctx().clone());
        match &mut self.state {
            // shortcut: wait for the window to reach app size, but not past 1 s if the system ignores it.
            State::Ready(app, at)
                if ui.max_rect().width() >= 960.0 || at.elapsed() > Duration::from_secs(1) =>
            {
                app.ui(ui, frame)
            }
            State::Ready(..) => {
                self.card(ui, "Loading your data…", false);
                ui.ctx().request_repaint();
            }
            State::Failed(e) => {
                let msg = format!("Could not open the data: {e}");
                self.card(ui, &msg, true);
            }
            State::Loading(_) => {
                self.card(ui, "Loading your data…", false);
                ui.ctx().request_repaint();
            }
        }
    }
}
