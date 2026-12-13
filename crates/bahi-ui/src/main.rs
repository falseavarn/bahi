// A release build on Windows is a window app, so no console opens behind it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

//! Bahi: a local-first expense tracker. All logic is in `bahi-core`; this crate draws it.

mod about;
mod accounts;
mod data;
mod export;
mod jobs;
mod outlook;
mod overview;
mod paths;
mod patterns;
mod recurring;
mod search;
mod splash;
mod theme;
mod transactions;

use bahi_core::{
    Statement,
    bank::{self, Bank},
    pdf::{self, PdfError},
    reports::Options,
    store::Store,
};
use data::Data;
use eframe::egui::{self, vec2};
use fastframe_ui::{Notification, NotificationPlacement, Notifications};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, Sender, channel},
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Overview,
    Transactions,
    Outlook,
    Recurring,
    Patterns,
    Accounts,
}

impl Screen {
    /// Screen, name, shortcut key, icon. The first four sit at the top of the rail, the last at the bottom.
    const ALL: [(Screen, &'static str, egui::Key, &'static str); 6] = [
        (
            Screen::Overview,
            "Overview",
            egui::Key::Num1,
            egui_phosphor::regular::SQUARES_FOUR,
        ),
        (
            Screen::Transactions,
            "Transactions",
            egui::Key::Num2,
            egui_phosphor::regular::LIST_BULLETS,
        ),
        (
            Screen::Outlook,
            "Outlook",
            egui::Key::Num3,
            egui_phosphor::regular::TREND_UP,
        ),
        (
            Screen::Recurring,
            "Recurring",
            egui::Key::Num4,
            egui_phosphor::regular::REPEAT,
        ),
        (
            Screen::Patterns,
            "Categories",
            egui::Key::Num5,
            egui_phosphor::regular::TAG,
        ),
        (
            Screen::Accounts,
            "Accounts",
            egui::Key::Num6,
            egui_phosphor::regular::WALLET,
        ),
    ];
}

/// Why a file could not be read.
pub enum Fail {
    NeedsPassword,
    WrongPassword,
    Other(String),
}

pub enum JobState {
    Reading,
    NeedsPassword,
    WrongPassword,
    Failed(String),
    Done {
        bank: Bank,
        rows: usize,
        added: usize,
        skipped: usize,
    },
}

pub struct Job {
    pub id: u64,
    pub path: PathBuf,
    /// Held only until the file is read. It is never stored.
    pub password: String,
    pub state: JobState,
}

struct Parsed {
    id: u64,
    result: Result<(Bank, Statement), Fail>,
}

pub struct App {
    pub store: Store,
    pub db_path: String,
    pub data: Data,
    pub screen: Screen,
    /// `None` means all accounts.
    pub account: Option<i64>,
    pub include_transfers: bool,
    /// Shown as a toast on the next frame.
    pub error: Option<String>,
    /// What just worked, shown as a toast on the next frame.
    pub done: Option<String>,
    /// The changes waiting for the worker thread.
    pub queue: jobs::Queue,
    pub jobs: Vec<Job>,
    next_job: u64,
    tx: Sender<Parsed>,
    rx: Receiver<Parsed>,
    /// A save of row edits is running on a worker thread. One at a time.
    pub saving: bool,
    /// Files chosen in the dialog, which runs on its own thread.
    picked: Arc<Mutex<Vec<PathBuf>>>,
    /// Dev only: `BAHI_SHOT=file.ppm` saves one frame and exits. `BAHI_SCREEN=1..5` picks the screen.
    shot: Option<(PathBuf, u32)>,
    /// The logo in the rail, loaded on the first frame that draws it.
    logo: Option<egui::TextureHandle>,
    pub overview: overview::State,
    pub transactions: transactions::State,
    pub outlook: outlook::State,
    pub patterns: patterns::State,
    pub recurring: recurring::State,
    pub export: export::State,
    /// The About dialog is open.
    pub about: bool,
}

impl App {
    fn new(db_path: String, store: Store, data: Data) -> App {
        let queue_path = db_path.clone();
        let (tx, rx) = channel();
        let mut screen = if data.accounts.is_empty() {
            Screen::Accounts
        } else {
            Screen::Overview
        };
        if let Some(n) = std::env::var("BAHI_SCREEN")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
        {
            screen = Screen::ALL[n.clamp(1, 6) - 1].0;
        }
        let first_ids: Vec<i64> = data.txs.iter().map(|t| t.id).collect();
        let mut app = App {
            store,
            db_path,
            data,
            screen,
            account: None,
            include_transfers: false,
            error: None,
            done: None,
            queue: jobs::Queue::new(queue_path),
            jobs: Vec::new(),
            next_job: 1,
            tx,
            rx,
            saving: false,
            picked: Default::default(),
            logo: None,
            shot: std::env::var_os("BAHI_SHOT").map(|p| (PathBuf::from(p), 0)),
            overview: Default::default(),
            outlook: Default::default(),
            recurring: Default::default(),
            patterns: {
                let mut p = patterns::State::default();
                p.dev_hooks();
                p
            },
            // Dev only: `BAHI_SELECT=n` selects row n on the Transactions screen.
            transactions: transactions::State::selected(
                std::env::var("BAHI_SELECT")
                    .ok()
                    .and_then(|s| s.parse().ok()),
            ),
            about: std::env::var_os("BAHI_ABOUT").is_some(),
            export: export::State::new(std::env::var_os("BAHI_EXPORT").is_some()),
        };
        app.transactions.dev_hooks(&first_ids);
        app
    }

    pub fn options(&self) -> Options {
        if self.include_transfers {
            Options { exclude: vec![] }
        } else {
            Options::default()
        }
    }

    /// Read the data again after a test changed the store itself.
    #[cfg(test)]
    pub fn reload(&mut self) {
        match Data::load(&self.store) {
            Ok(d) => self.set_data(d),
            Err(e) => self.error = Some(e),
        }
    }

    /// Show newly loaded data.
    pub fn set_data(&mut self, data: Data) {
        // The chosen row is an index, so it holds only while the rows are the same.
        if data.txs.len() != self.data.txs.len() {
            self.transactions.selected = None;
        }
        self.data = data;
        if self
            .account
            .is_some_and(|id| !self.data.accounts.iter().any(|a| a.account.id == id))
        {
            self.account = None;
        }
        self.patterns.unmatched = None;
        self.recurring.stale();
    }

    /// The files being read right now.
    pub fn reading_names(&self) -> Vec<String> {
        self.jobs
            .iter()
            .filter(|j| matches!(j.state, JobState::Reading))
            .filter_map(|j| j.path.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .collect()
    }

    /// Save row edits. Does nothing while a save of row edits waits.
    pub fn save_edits(&mut self, edits: Vec<bahi_core::store::Edit>, said: &'static str) {
        if edits.is_empty() || self.saving {
            return;
        }
        self.saving = true;
        let label = match edits.len() {
            1 => "Saving 1 row change".to_string(),
            n => format!("Saving {n} row changes"),
        };
        self.run(
            &label,
            move |s| s.apply_edits(&edits).map(|()| said.to_string()),
            |app, ok| {
                app.saving = false;
                app.transactions.saved(ok);
            },
        );
    }

    /// Read a statement on a worker thread, so a large PDF does not freeze the window.
    pub fn start_job(&mut self, ctx: &egui::Context, path: PathBuf) {
        let id = self.next_job;
        self.next_job += 1;
        self.jobs.insert(
            0,
            Job {
                id,
                path: path.clone(),
                password: String::new(),
                state: JobState::Reading,
            },
        );
        self.spawn(ctx, id, path, None);
    }

    pub fn retry_job(&mut self, ctx: &egui::Context, id: u64) {
        if let Some(job) = self.jobs.iter_mut().find(|j| j.id == id) {
            let (path, pw) = (job.path.clone(), std::mem::take(&mut job.password));
            job.state = JobState::Reading;
            self.spawn(ctx, id, path, Some(pw));
        }
    }

    fn spawn(&self, ctx: &egui::Context, id: u64, path: PathBuf, password: Option<String>) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Parsed {
                id,
                result: read_statement(&path, password.as_deref()),
            });
            ctx.request_repaint();
        });
    }

    fn finish_jobs(&mut self) {
        while let Ok(Parsed { id, result }) = self.rx.try_recv() {
            let Some(pos) = self.jobs.iter().position(|j| j.id == id) else {
                continue;
            };
            let name = self.jobs[pos]
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.jobs[pos].state = match result {
                Ok((bank, s)) => {
                    self.import(id, bank, s, name);
                    // Still busy until the rows are in.
                    JobState::Reading
                }
                Err(Fail::NeedsPassword) => JobState::NeedsPassword,
                Err(Fail::WrongPassword) => JobState::WrongPassword,
                Err(Fail::Other(e)) => {
                    self.error = Some(format!("{name}: {e}"));
                    JobState::Failed(e)
                }
            };
        }
    }

    fn import(&mut self, id: u64, bank: Bank, st: Statement, name: String) {
        let counts = std::sync::Arc::new(std::sync::Mutex::new(Err(String::new())));
        let out = counts.clone();
        let rows = st.txns.len();
        self.run(
            &format!("Importing {name}"),
            move |s| {
                let result = s.import(bank, &st, &name).map_err(|e| e.to_string());
                let said = result
                    .as_ref()
                    .map(|i| format!("{name}: {} new rows, {} already here", i.added, i.skipped));
                let said = said.map_err(|e| format!("{name}: {e}"));
                *out.lock().unwrap() = result;
                said
            },
            move |app, _| {
                let Some(job) = app.jobs.iter_mut().find(|j| j.id == id) else {
                    return;
                };
                job.state = match &*counts.lock().unwrap() {
                    Ok(i) => JobState::Done {
                        bank,
                        rows,
                        added: i.added,
                        skipped: i.skipped,
                    },
                    Err(e) => JobState::Failed(e.clone()),
                };
            },
        );
    }

    pub fn pick_files(&self, ctx: &egui::Context) {
        let (queue, ctx) = (self.picked.clone(), ctx.clone());
        std::thread::spawn(move || {
            if let Some(files) = rfd::FileDialog::new()
                .add_filter("Bank statements", &["pdf", "txt"])
                .pick_files()
            {
                queue.lock().unwrap().extend(files);
                ctx.request_repaint();
            }
        });
    }

    fn take_picked(&mut self, ctx: &egui::Context) {
        let files: Vec<PathBuf> = std::mem::take(&mut *self.picked.lock().unwrap());
        for f in files {
            self.start_job(ctx, f);
        }
    }
}

fn read_statement(
    path: &std::path::Path,
    password: Option<&str>,
) -> Result<(Bank, Statement), Fail> {
    let text = if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("txt"))
    {
        std::fs::read_to_string(path).map_err(|e| Fail::Other(e.to_string()))?
    } else {
        pdf::to_text(&path.to_string_lossy(), password).map_err(|e| match e {
            PdfError::NeedsPassword => Fail::NeedsPassword,
            PdfError::WrongPassword => Fail::WrongPassword,
            PdfError::Other(m) => Fail::Other(m),
        })?
    };
    bank::parse_any(&text).map_err(Fail::Other)
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }
}

impl App {
    /// One frame of the whole app. The UI tests call it without a window.
    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.queue.ctx = ctx.clone();
        self.finish_jobs();
        self.finish_queue();
        transactions::tick(self, &ctx);
        self.take_picked(&ctx);
        self.dev_screenshot(&ctx);
        self.take_restore();
        for f in ctx.input(|i| i.raw.dropped_files.clone()) {
            let path = f.path().to_path_buf();
            if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("toml"))
            {
                self.restore_file(&path);
                continue;
            }
            self.screen = Screen::Accounts;
            self.start_job(&ctx, path);
        }
        ctx.input_mut(|i| {
            for (screen, _, key, _) in Screen::ALL {
                if i.consume_key(egui::Modifiers::COMMAND, key) {
                    self.screen = screen;
                }
            }
        });
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F1)) {
            self.about = !self.about;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::O)) {
            self.screen = Screen::Accounts;
            self.pick_files(&ctx);
        }

        egui::Panel::left("nav")
            .resizable(false)
            .exact_size(RAIL)
            .frame(egui::Frame::NONE.fill(theme::SUNK))
            .show(ui, |ui| self.nav(ui));
        egui::Panel::top("bar").show(ui, |ui| self.top_bar(ui));
        self.export_window(&ctx);
        self.about_window(&ctx);
        egui::CentralPanel::default().show(ui, |ui| match self.screen {
            Screen::Overview => overview::show(self, ui),
            Screen::Transactions => transactions::show(self, ui),
            Screen::Outlook => outlook::show(self, ui),
            Screen::Recurring => recurring::show(self, ui),
            Screen::Patterns => patterns::show(self, ui),
            Screen::Accounts => accounts::show(self, ui),
        });
        patterns::popups(self, &ctx);
        self.progress_card(&ctx);
        self.toasts(&ctx);
        keep_lists_above_dialogs(&ctx);
    }
}

/// A press on a dialog raises it above its own open lists. A dialog covers the whole window, so
/// every smaller layer of the same order is a list or a picker and goes back above the dialog.
fn keep_lists_above_dialogs(ctx: &egui::Context) {
    let screen = ctx.content_rect();
    let (dialog, lists) = ctx.memory(|m| {
        let lists: Vec<egui::LayerId> = m
            .layer_ids()
            .filter(|l| l.order == egui::Order::Foreground)
            .filter(|l| m.area_rect(l.id).is_some_and(|r| !r.contains_rect(screen)))
            .collect();
        (m.top_modal_layer(), lists)
    });
    if let Some(dialog) = dialog {
        for list in lists {
            ctx.set_sublayer(dialog, list);
        }
    }
}

impl App {
    fn toasts(&mut self, ctx: &egui::Context) {
        let at = NotificationPlacement::BottomRight;
        if let Some(m) = self.done.take() {
            Notifications::push(ctx, Notification::success(m).placement(at));
        }
        if let Some(e) = self.error.take() {
            Notifications::push(ctx, Notification::error(e).placement(at));
        }
        Notifications::show(ctx);
    }

    fn dev_screenshot(&mut self, ctx: &egui::Context) {
        let Some((path, frames)) = &mut self.shot else {
            return;
        };
        *frames += 1;
        // Dev only: `BAHI_SIZE=960x600` sets the window size before the frame is saved.
        if *frames == 2
            && let Ok(size) = std::env::var("BAHI_SIZE")
            && let Some((w, h)) = size.split_once('x')
            && let (Ok(w), Ok(h)) = (w.parse(), h.parse())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, h)));
        }
        // Late enough for a dialog to finish fading in.
        if *frames == 45 {
            let path = path.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                egui::ScreenshotCallback::new(move |image| {
                    let mut out =
                        format!("P6\n{} {}\n255\n", image.width(), image.height()).into_bytes();
                    out.extend(image.pixels().iter().flat_map(|p| [p.r(), p.g(), p.b()]));
                    let _ = std::fs::write(&path, out);
                    std::process::exit(0);
                }),
            ));
        }
        ctx.request_repaint();
    }

    /// An icon rail like the VS Code activity bar: screens at the top, Accounts at the bottom.
    /// A tooltip gives the name and the shortcut. The chosen screen has an Ember bar.
    fn nav(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.add_space(12.0);
        let logo = self.logo.get_or_insert_with(|| {
            let icon =
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icons/bahi-128.png"))
                    .expect("bahi-128.png is valid");
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            );
            ui.ctx()
                .load_texture("rail-logo", image, egui::TextureOptions::LINEAR)
        });
        let size = 32.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(RAIL, size), egui::Sense::click());
        ui.painter().image(
            logo.id(),
            egui::Rect::from_center_size(rect.center(), vec2(size, size)),
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        if resp.on_hover_text("Bahi. Go to Overview.").clicked() {
            self.screen = Screen::Overview;
        }
        ui.add_space(12.0);
        let last = Screen::ALL.len() - 1;
        for (i, (screen, name, _, icon)) in Screen::ALL.into_iter().enumerate().take(last) {
            self.rail_button(ui, screen, name, icon, i + 1);
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
            ui.add_space(8.0);
            // Lowest in the rail, like the settings icon in VS Code.
            if rail_icon(
                ui,
                egui_phosphor::regular::QUESTION,
                "About Bahi",
                "About Bahi  (F1)",
                self.about,
            ) {
                self.about = !self.about;
            }
            let (screen, name, _, icon) = Screen::ALL[last];
            self.rail_button(ui, screen, name, icon, last + 1);
        });
    }

    fn rail_button(&mut self, ui: &mut egui::Ui, screen: Screen, name: &str, icon: &str, n: usize) {
        let selected = self.screen == screen;
        if rail_icon(ui, icon, name, &format!("{name}  (Ctrl+{n})"), selected) {
            self.screen = screen;
        }
    }

    /// The bar follows the screen: filters where they apply, Export and backup at the right on Accounts. Actions of a tab live inside the tab.
    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let title = Screen::ALL.iter().find(|s| s.0 == self.screen).map_or("", |s| s.1);
            ui.heading(title);
            ui.add_space(12.0);
            if matches!(self.screen, Screen::Overview | Screen::Transactions | Screen::Outlook | Screen::Recurring) {
                let items: Vec<_> = self.data.accounts.iter().map(|a| (a.account.id, data::account_name(&a.account))).collect();
                theme::dropdown(ui, "account_filter", &mut self.account, "All accounts", 240.0, items);
            }
            // Recurring lists transfers too (an SIP, money to family), so it has no such box.
            if matches!(self.screen, Screen::Overview | Screen::Transactions | Screen::Outlook) {
                ui.add(fastframe_ui::Toggle::new(&mut self.include_transfers, "Count transfers").style(&fastframe_ui::toggle_styles::Checkbox))
                    .on_hover_text(format!("Transfers are payments between people and moves between your own accounts ({} rows matched across your accounts). They are left out of spending and income by default.", self.data.own_moves));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.screen == Screen::Accounts && ui.add(fastframe_ui::Button::new("Export and backup")).clicked() {
                    self.export.open = true;
                }
            });
        });
        ui.add_space(4.0);
    }
}

/// One icon in the rail. True when clicked. The chosen one has an Ember icon and bar.
fn rail_icon(ui: &mut egui::Ui, icon: &str, name: &str, tip: &str, selected: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(RAIL, 48.0), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let color = if selected {
        theme::EMBER
    } else if resp.hovered() {
        egui::Color32::WHITE
    } else {
        theme::MUTED
    };
    if selected {
        let bar = egui::Rect::from_min_size(rect.min + vec2(0.0, 8.0), vec2(2.0, 32.0));
        ui.painter().rect_filled(bar, 1.0, theme::EMBER);
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        icon,
        egui::FontId::proportional(24.0),
        color,
    );
    resp.on_hover_text(tip).clicked()
}

/// Width of the icon rail.
const RAIL: f32 = 52.0;

fn db_path() -> String {
    if let Ok(p) = std::env::var("BAHI_DB") {
        return p;
    }
    paths::migrate();
    paths::db_path().to_string_lossy().into_owned()
}

fn main() -> eframe::Result {
    eframe::run_native(
        "Bahi",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                // The splash is a card in the middle of this transparent window, so the window
                // never resizes and stays centered by the system.
                .with_inner_size([1280.0, 820.0])
                .with_decorations(false)
                .with_transparent(true)
                .with_title("Bahi")
                .with_app_id("com.falseavarn.bahi")
                .with_icon(
                    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icons/icon.png"))
                        .expect("icon.png is valid"),
                ),
            ..Default::default()
        },
        Box::new(|cc| {
            theme::fonts(&cc.egui_ctx);
            theme::look(&cc.egui_ctx);
            theme::style(&cc.egui_ctx);
            Ok(Box::new(splash::Boot::start(&cc.egui_ctx, db_path())))
        }),
    )
}
