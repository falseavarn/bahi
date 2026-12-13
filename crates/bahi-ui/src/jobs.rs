//! Every change to the database runs here, on one worker thread, in the order it was asked for,
//! so the window never waits. A card lists the steps of the job that runs, with their results.

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, channel};

use bahi_core::store::{Progress, Store};
use eframe::egui::{self, RichText, vec2};
use egui_phosphor::regular as icon;

use crate::data::Data;
use crate::{App, theme};

/// A change. The text it returns is shown as a toast, unless it is empty.
type Work = Box<dyn FnOnce(&mut Store) -> Result<String, String> + Send>;
/// What the screen does when the change is back. `true` when it worked.
type After = Box<dyn FnOnce(&mut App, bool)>;

/// How long the card of a finished job stays, in seconds.
const STAYS: f64 = 4.0;
/// A long job (a restore) has many steps. The card shows the last ones.
const SHOWN: usize = 7;

enum Msg {
    /// The job at the front of the queue starts.
    Start,
    Progress(Progress),
    Done(Result<(String, Box<Data>), String>),
}

struct Step {
    text: String,
    count: Option<(usize, usize)>,
}

/// What the running job, or the last one, has done.
struct Card {
    title: String,
    steps: Vec<Step>,
    /// Set when the job is back: did it work, and the error if not.
    end: Option<Result<(), String>>,
    /// The frame time when the card first showed the end.
    ended_at: Option<f64>,
}

pub struct Queue {
    tx: Sender<(egui::Context, Work)>,
    rx: Receiver<Msg>,
    /// The label and follow-up of each job not back yet. The first one runs now.
    waiting: VecDeque<(String, After)>,
    card: Option<Card>,
    /// Set on the first frame, so the worker can ask for a repaint.
    pub ctx: egui::Context,
}

impl Queue {
    pub fn new(path: String) -> Queue {
        let (tx, work) = channel();
        let (done, rx) = channel();
        std::thread::spawn(move || worker(&path, work, done));
        Queue {
            tx,
            rx,
            waiting: VecDeque::new(),
            card: None,
            ctx: egui::Context::default(),
        }
    }

    /// A change is waiting or running.
    pub fn busy(&self) -> bool {
        !self.waiting.is_empty()
    }
}

/// The worker has its own connection to the database.
fn worker(path: &str, work: Receiver<(egui::Context, Work)>, done: Sender<Msg>) {
    let mut store: Option<Store> = None;
    for (ctx, work) in work {
        let _ = done.send(Msg::Start);
        ctx.request_repaint();
        let result = (|| {
            if store.is_none() {
                store = Some(Store::open(path).map_err(|e| e.to_string())?);
            }
            let s = store.as_mut().ok_or("The database did not open.")?;
            let (tx, repaint, last) = (done.clone(), ctx.clone(), Cell::new(usize::MAX));
            s.on_progress(move |p| {
                // For a count, one message for each percent is enough.
                if let Progress::Count(n, of) = p {
                    let percent = n * 100 / of.max(1);
                    if last.replace(percent) == percent && n != of {
                        return;
                    }
                } else {
                    last.set(usize::MAX);
                }
                let _ = tx.send(Msg::Progress(p));
                repaint.request_repaint();
            });
            let said = work(s)?;
            s.say("Reloading the screens");
            Ok((said, Box::new(Data::load(s)?)))
        })();
        let _ = done.send(Msg::Done(result));
        ctx.request_repaint();
    }
}

impl App {
    /// Put a change in the queue.
    pub fn run(
        &mut self,
        label: &str,
        work: impl FnOnce(&mut Store) -> Result<String, String> + Send + 'static,
        after: impl FnOnce(&mut App, bool) + 'static,
    ) {
        if self
            .queue
            .tx
            .send((self.queue.ctx.clone(), Box::new(work)))
            .is_err()
        {
            self.error = Some("The save thread stopped. Restart Bahi.".into());
            after(self, false);
            return;
        }
        self.queue
            .waiting
            .push_back((label.into(), Box::new(after)));
    }

    /// A change with nothing to do after it.
    pub fn change(
        &mut self,
        label: &str,
        work: impl FnOnce(&mut Store) -> Result<String, String> + Send + 'static,
    ) {
        self.run(label, work, |_, _| {});
    }

    /// Take in what the worker reported. Called every frame.
    pub fn finish_queue(&mut self) {
        while let Ok(msg) = self.queue.rx.try_recv() {
            let result = match msg {
                Msg::Start => {
                    self.queue.card = self.queue.waiting.front().map(|(label, _)| Card {
                        title: label.clone(),
                        steps: Vec::new(),
                        end: None,
                        ended_at: None,
                    });
                    continue;
                }
                Msg::Progress(p) => {
                    let Some(card) = &mut self.queue.card else {
                        continue;
                    };
                    match p {
                        Progress::Task(text) => card.steps.push(Step { text, count: None }),
                        Progress::Count(n, of) => {
                            if let Some(step) = card.steps.last_mut() {
                                step.count = Some((n, of));
                            }
                        }
                    }
                    continue;
                }
                Msg::Done(result) => result,
            };
            let Some((_, after)) = self.queue.waiting.pop_front() else {
                continue;
            };
            let ok = result.is_ok();
            if let Some(card) = &mut self.queue.card {
                card.end = Some(result.as_ref().map(|_| ()).map_err(Clone::clone));
            }
            match result {
                Ok((said, data)) => {
                    self.set_data(*data);
                    if !said.is_empty() {
                        self.done = Some(said);
                    }
                }
                Err(e) => self.error = Some(e),
            }
            after(self, ok);
        }
    }

    /// A card at the bottom left. It floats and takes no clicks, so nothing on the screen moves
    /// or gets blocked.
    pub fn progress_card(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if let Some(card) = &mut self.queue.card
            && card.end.is_some()
        {
            let since = *card.ended_at.get_or_insert(now);
            if now - since > STAYS {
                self.queue.card = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                    STAYS - (now - since) + 0.05,
                ));
            }
        }
        // A statement is read before its job starts, and cannot say how far it is.
        let reading = self.reading_names();
        if self.queue.card.is_none() && reading.is_empty() {
            return;
        }
        egui::Area::new(egui::Id::unique("progress"))
            .order(egui::Order::Tooltip)
            .interactable(false)
            .anchor(egui::Align2::LEFT_BOTTOM, vec2(64.0, -16.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(theme::RAISED)
                    .show(ui, |ui| {
                        ui.set_width(320.0);
                        match &self.queue.card {
                            Some(card) => show_card(ui, card, self.queue.waiting.len()),
                            None => {
                                ui.label(RichText::new("Importing").strong());
                                for name in &reading {
                                    line(
                                        ui,
                                        icon::ARROW_RIGHT,
                                        theme::EMBER,
                                        &format!("Reading {name}"),
                                    );
                                }
                            }
                        }
                    });
            });
    }
}

fn line(ui: &mut egui::Ui, mark: &str, color: egui::Color32, text: &str) {
    ui.horizontal_top(|ui| {
        ui.label(RichText::new(mark).color(color).size(13.0));
        ui.add(egui::Label::new(RichText::new(text).size(13.0)).wrap());
    });
}

fn show_card(ui: &mut egui::Ui, card: &Card, waiting: usize) {
    ui.label(RichText::new(&card.title).strong());
    let skip = card.steps.len().saturating_sub(SHOWN);
    if skip > 0 {
        ui.label(theme::muted(format!("{skip} earlier steps done")).size(12.0));
    }
    for (i, step) in card.steps.iter().enumerate().skip(skip) {
        let current = i + 1 == card.steps.len();
        let (mark, color) = match &card.end {
            None if current => (icon::ARROW_RIGHT, theme::EMBER),
            Some(Err(_)) if current => (icon::X, theme::WARN),
            _ => (icon::CHECK, theme::CREDIT),
        };
        line(ui, mark, color, &step.text);
        // A bar only where there is a real count, and only while it runs.
        if let Some((n, of)) = step.count
            && current
            && card.end.is_none()
        {
            ui.add(
                egui::ProgressBar::new(n as f32 / of.max(1) as f32)
                    .desired_height(6.0)
                    .fill(theme::EMBER),
            );
            ui.label(theme::muted(format!("{n} of {of}")).size(12.0));
        }
    }
    match &card.end {
        Some(Err(e)) => line(ui, icon::X, theme::WARN, e),
        Some(Ok(())) => line(ui, icon::CHECK, theme::CREDIT, "Done"),
        // `waiting` counts the running job too.
        None if waiting > 1 => {
            ui.label(theme::muted(format!("{} more waiting", waiting - 1)).size(12.0));
        }
        None => {}
    }
}
