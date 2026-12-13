//! Every change to the database runs here, on one worker thread, in the order it was asked for,
//! so the window never waits. A progress bar shows the job that runs.

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use bahi_core::store::Store;
use eframe::egui::{self, vec2};

use crate::data::Data;
use crate::{App, theme};

/// A change. The text it returns is shown as a toast, unless it is empty.
type Work = Box<dyn FnOnce(&mut Store) -> Result<String, String> + Send>;
/// What the screen does when the change is back. `true` when it worked.
type After = Box<dyn FnOnce(&mut App, bool)>;

/// A job that takes less than this shows no bar, so quick saves do not flash.
const SHOW_AFTER: Duration = Duration::from_millis(150);

enum Msg {
    Step(usize, usize),
    Done(Result<(String, Box<Data>), String>),
}

pub struct Queue {
    tx: Sender<(egui::Context, Work)>,
    rx: Receiver<Msg>,
    /// The label and follow-up of each job not back yet. The first one runs now.
    waiting: VecDeque<(String, After)>,
    /// How far the running job is, when it can tell.
    part: Option<f32>,
    since: Option<Instant>,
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
            part: None,
            since: None,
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
        let result = (|| {
            if store.is_none() {
                store = Some(Store::open(path).map_err(|e| e.to_string())?);
            }
            let s = store.as_mut().ok_or("The database did not open.")?;
            let (tx, repaint, last) = (done.clone(), ctx.clone(), Cell::new(usize::MAX));
            s.on_progress(move |n, of| {
                // One message for each percent is enough.
                let percent = n * 100 / of.max(1);
                if last.replace(percent) != percent {
                    let _ = tx.send(Msg::Step(n, of));
                    repaint.request_repaint();
                }
            });
            let said = work(s)?;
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
        self.queue.since.get_or_insert_with(Instant::now);
    }

    /// A change with nothing to do after it.
    pub fn change(
        &mut self,
        label: &str,
        work: impl FnOnce(&mut Store) -> Result<String, String> + Send + 'static,
    ) {
        self.run(label, work, |_, _| {});
    }

    /// Take in what the worker finished. Called every frame.
    pub fn finish_queue(&mut self) {
        while let Ok(msg) = self.queue.rx.try_recv() {
            let result = match msg {
                Msg::Step(n, of) => {
                    self.queue.part = Some(n as f32 / of.max(1) as f32);
                    continue;
                }
                Msg::Done(result) => result,
            };
            self.queue.part = None;
            let Some((_, after)) = self.queue.waiting.pop_front() else {
                continue;
            };
            let ok = result.is_ok();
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
        if !self.queue.busy() {
            self.queue.since = None;
        }
    }

    /// A card at the bottom of the window. It floats, so nothing on the screen moves.
    pub fn progress_bar(&self, ctx: &egui::Context) {
        let reading = self.reading();
        let (label, part) = match self.queue.waiting.front() {
            Some((label, _)) => {
                let shown = self.queue.since.is_some_and(|t| t.elapsed() >= SHOW_AFTER);
                if !shown {
                    ctx.request_repaint_after(SHOW_AFTER);
                    return;
                }
                let more = self.queue.waiting.len() - 1;
                let label = match more {
                    0 => label.clone(),
                    n => format!("{label}, {n} more waiting"),
                };
                (label, self.queue.part)
            }
            None if reading => ("Reading the statement".to_string(), None),
            None => return,
        };
        egui::Area::new(egui::Id::unique("progress"))
            .order(egui::Order::Tooltip)
            .anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -16.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(theme::RAISED)
                    .show(ui, |ui| {
                        ui.set_width(280.0);
                        ui.label(label);
                        let bar = egui::ProgressBar::new(part.unwrap_or(1.0))
                            .desired_height(6.0)
                            .fill(theme::ACTIVE);
                        // With no measure of the work, the bar only moves to show life.
                        ui.add(match part {
                            Some(_) => bar.fill(theme::EMBER),
                            None => bar.animate(true),
                        });
                    });
            });
    }
}
