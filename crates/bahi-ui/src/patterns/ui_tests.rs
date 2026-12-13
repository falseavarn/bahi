//! Screens driven without a window: each test draws real frames and sends clicks and keys.

use super::{Pending, Tab};
use crate::data::Data;
use crate::{App, Screen, theme};
use bahi_core::rules::{Step, gives};
use bahi_core::{Statement, Txn, bank::Bank, store::Store};
use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Rect, Shape, pos2, vec2};

struct Win {
    app: App,
    ctx: egui::Context,
    size: egui::Vec2,
    time: f64,
    /// Every text of the last frame, with its place.
    texts: Vec<(String, Rect)>,
}

fn texts(shape: &Shape, out: &mut Vec<(String, Rect)>) {
    match shape {
        Shape::Text(t) => out.push((t.galley.text().to_string(), t.visual_bounding_rect())),
        Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
        _ => {}
    }
}

impl Win {
    /// The smallest window the app allows, with three made-up debits no pattern matches.
    fn new() -> Win {
        // A file, because the worker thread opens its own connection.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("bahi-ui-{}-{n}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let path = path.to_string_lossy().into_owned();
        let mut store = Store::open(&path).unwrap();
        let txns = (1..=3)
            .map(|d| Txn {
                date: chrono::NaiveDate::from_ymd_opt(2026, 3, d).unwrap(),
                narration: "UPI-CAFE BLUE-CAFEBLUE@PAYTM".into(),
                reference: String::new(),
                amount: -35000,
                balance: 100_000 - 35000 * d as i64,
            })
            .collect();
        let st = Statement {
            customer_id: "c".into(),
            account_no: "000011112222".into(),
            opening: 100_000,
            closing: 100_000 - 105_000,
            txns,
        };
        store.import(Bank::Axis, &st, "made-up").unwrap();
        let data = Data::load(&store).unwrap();
        let app = App::new(path.clone(), store, data);
        let ctx = egui::Context::default();
        theme::fonts(&ctx);
        theme::look(&ctx);
        Win {
            app,
            ctx,
            size: vec2(960.0, 600.0),
            time: 0.0,
            texts: vec![],
        }
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(input, |ui| app.draw(ui));
        // There is no GPU here to take the font images.
        out.textures_delta.clear();
        self.texts.clear();
        for s in &out.shapes {
            texts(&s.shape, &mut self.texts);
        }
    }

    /// A few frames, so dialogs finish opening and queued changes come back.
    fn settle(&mut self) {
        for _ in 0..6 {
            self.frame(vec![]);
        }
        for _ in 0..1000 {
            if !self.app.queue.busy() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
            self.frame(vec![]);
        }
        for _ in 0..6 {
            self.frame(vec![]);
        }
    }

    /// The place of a text that is fully inside the window.
    fn find(&self, text: &str) -> Pos2 {
        let window = Rect::from_min_size(Pos2::ZERO, self.size);
        let hit = self.texts.iter().find(|(t, _)| t == text);
        let Some((_, r)) = hit else {
            panic!("\"{text}\" is not on screen: {:?}", self.texts);
        };
        assert!(window.contains_rect(*r), "\"{text}\" is cut off at {r:?}");
        r.center()
    }

    fn click(&mut self, text: &str) {
        self.settle();
        let pos = self.find(text);
        self.click_at(pos);
    }

    fn click_at(&mut self, pos: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
        self.frame(vec![Event::PointerMoved(pos2(1.0, self.size.y - 1.0))]);
        self.settle();
    }

    fn key(&mut self, key: Key) {
        let event = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![event(true)]);
        self.frame(vec![event(false)]);
        self.settle();
    }

    fn my_rules(&self) -> Vec<bahi_core::rules::Rule> {
        self.app
            .data
            .rules
            .iter()
            .filter(|r| !r.builtin)
            .cloned()
            .collect()
    }
}

#[test]
fn a_rule_made_from_ticked_rows_is_saved() {
    let mut w = Win::new();
    let ids: Vec<i64> = w.app.data.txs.iter().map(|t| t.id).collect();
    for id in &ids {
        w.app.store.set_txn_category(*id, Some("Treats")).unwrap();
    }
    w.app.reload();
    w.app.screen = Screen::Transactions;
    w.app.transactions.tick_for_test(&ids);
    w.click("Make a rule from these");
    // A popup over the Transactions screen.
    assert!(w.app.screen == Screen::Transactions && w.app.patterns.rule_form.open);
    assert!(w.app.patterns.rule_form.new_pattern);
    // The editor is part of the page. A tall window shows its last button.
    w.size.y = 900.0;
    w.click("Save flow");
    assert!(!w.app.patterns.rule_form.open, "{:?}", w.app.error);
    let mine = w.my_rules();
    assert_eq!(mine.len(), 1);
    assert_eq!(gives(&mine[0].steps).categories, ["Treats"]);
    assert!(w.app.data.txs.iter().all(|t| t.merchant.is_some()));
}

#[test]
fn the_row_inspector_opens_a_rule() {
    let mut w = Win::new();
    w.app.screen = Screen::Transactions;
    w.app.transactions.selected = Some(0);
    w.click("Make a rule from this");
    assert!(w.app.screen == Screen::Transactions && w.app.patterns.rule_form.open);
}

#[test]
fn the_keyboard_edits_and_deletes_rows_of_each_list() {
    let mut w = Win::new();
    w.app.screen = Screen::Patterns;

    w.app.patterns.tab = Tab::Rules;
    w.settle();
    w.key(Key::ArrowDown);
    w.key(Key::E);
    let first = w.app.data.rules[0].id;
    assert_eq!(w.app.patterns.rule_form.editing, Some(first));
    w.app.patterns.rule_form = Default::default();
    w.settle();
    // Delete turns a system flow off, and on again. It is not deleted.
    w.key(Key::Delete);
    assert!(w.app.data.rules[0].off && w.app.patterns.confirm.is_none());
    w.key(Key::Delete);
    assert!(!w.app.data.rules[0].off);
    let cafe = w
        .app
        .store
        .add_pattern("Cafe Blue", &["CAFEBLUE".into()])
        .unwrap();
    w.app
        .store
        .add_rule(&[cafe], &Step::simple("", "Mine", &[]))
        .unwrap();
    w.app.reload();
    w.settle();
    w.key(Key::Delete);
    assert!(matches!(w.app.patterns.confirm, Some(Pending::Rule { .. })));
    w.app.patterns.confirm = None;

    w.app.patterns.tab = Tab::Patterns;
    w.settle();
    w.key(Key::ArrowDown);
    w.key(Key::E);
    assert!(w.app.patterns.pat_form.open && w.app.patterns.pat_form.editing.is_some());
}

#[test]
fn every_dialog_fits_the_smallest_window() {
    let mut w = Win::new();
    w.app.screen = Screen::Patterns;
    for (tab, open, buttons) in [
        (Tab::Patterns, "New pattern", &["Add pattern"][..]),
        (Tab::Tags, "New tag", &["Add tag"][..]),
        (Tab::Categories, "New category", &["Add category"][..]),
    ] {
        w.app.patterns.tab = tab;
        w.click(open);
        // "New pattern", "New rule" and so on are also the dialog titles.
        for b in buttons {
            w.find(b);
        }
        w.app.patterns.pat_form = Default::default();
        w.app.patterns.rule_form = Default::default();
        w.app.patterns.tag_form = Default::default();
        w.app.patterns.cat_form = Default::default();
        w.settle();
    }
}

#[test]
fn a_dropdown_list_stays_above_its_dialog() {
    let mut w = Win::new();
    let cafe = w
        .app
        .store
        .add_pattern("Cafe Blue", &["CAFEBLUE".into()])
        .unwrap();
    w.app
        .store
        .add_rule(&[cafe], &Step::simple("", "Treats", &[]))
        .unwrap();
    w.app.reload();
    w.app.screen = Screen::Patterns;
    w.app.patterns.tab = Tab::Tags;
    w.click("New tag");
    w.click("Search rules (optional, for auto-tagging)");
    w.frame(vec![Event::Text("Trea".into())]);
    // The second press lands on the dialog again while the list is open.
    w.click("Trea");
    w.click("Cafe Blue \u{2192} Treats");
    assert_eq!(w.app.patterns.tag_form.rules.len(), 1);
}

#[test]
fn a_new_pattern_shows_the_rows_it_matches() {
    let mut w = Win::new();
    w.app.screen = Screen::Patterns;
    w.app.patterns.tab = Tab::Patterns;
    w.click("New pattern");
    w.app.patterns.pat_form.label = "Cafe Blue".into();
    w.app.patterns.pat_form.regexes = "CAFEBLUE".into();
    w.settle();
    w.find("Matches 3 rows.");
    w.find("01 Mar 26");
    // The button is still inside the smallest window.
    w.click("Add pattern");
    assert!(!w.app.patterns.pat_form.open, "{:?}", w.app.error);
}

#[test]
fn a_typed_category_and_tag_are_made_only_with_the_rule() {
    let mut w = Win::new();
    w.app.screen = Screen::Patterns;
    w.app.patterns.tab = Tab::Rules;
    w.size.y = 900.0;
    w.click("New flow");
    w.click("Search categories, or type a new one");
    w.frame(vec![Event::Text("Gifts".into())]);
    w.click("Create \"Gifts\"");
    w.click("Search tags, or type a new one");
    w.frame(vec![Event::Text("party".into())]);
    w.click("Create \"party\"");
    w.key(Key::Escape);
    let made = |w: &Win| {
        (
            w.app
                .store
                .categories()
                .unwrap()
                .iter()
                .any(|c| c.0 == "Gifts"),
            w.app.store.tag_colors().unwrap().contains_key("party"),
        )
    };
    let g = gives(&w.app.patterns.rule_form.steps);
    assert_eq!(
        (g.categories, g.tags),
        (vec!["Gifts".to_string()], vec!["party".to_string()])
    );
    assert_eq!(made(&w), (false, false));
    let cafe = w
        .app
        .store
        .add_pattern("Cafe Blue", &["CAFEBLUE".into()])
        .unwrap();
    let swiggy = w.app.store.find_pattern("Swiggy").unwrap().unwrap();
    w.app.reload();
    w.app.patterns.rule_form.patterns = vec![cafe, swiggy];
    w.click("Save flow");
    assert!(!w.app.patterns.rule_form.open, "{:?}", w.app.error);
    assert_eq!(made(&w), (true, true));
    assert_eq!(w.my_rules()[0].patterns, [cafe, swiggy]);
}

#[test]
fn two_ticked_patterns_are_combined() {
    let mut w = Win::new();
    w.app.store.add_pattern("Aaa one", &["ONE".into()]).unwrap();
    w.app.store.add_pattern("Aaa two", &["TWO".into()]).unwrap();
    w.app.reload();
    w.app.screen = Screen::Patterns;
    w.app.patterns.tab = Tab::Patterns;
    w.click("Edit");
    w.click("Aaa one");
    w.click("Aaa two");
    w.find("2 ticked");
    w.click("Combine");
    // The question first. Its button has the same word as the one behind it.
    w.settle();
    let pos = w
        .texts
        .iter()
        .rfind(|(t, _)| t == "Combine")
        .map(|(_, r)| r.center())
        .unwrap();
    let press = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    w.frame(vec![Event::PointerMoved(pos)]);
    w.frame(vec![press(true)]);
    w.frame(vec![press(false)]);
    w.settle();
    let joined = w
        .app
        .data
        .patterns
        .iter()
        .find(|p| p.label == "Aaa one")
        .unwrap();
    assert_eq!(joined.regexes, ["ONE", "TWO"]);
    assert!(w.app.patterns.combine.is_none());
}

#[test]
fn a_flow_with_a_branch_is_built_and_saved() {
    let mut w = Win::new();
    // Tall enough to show both branches.
    w.size.y = 1000.0;
    w.app.screen = Screen::Patterns;
    w.app.patterns.tab = Tab::Rules;
    w.click("New flow");
    let cafe = w
        .app
        .store
        .add_pattern("Cafe Blue", &["CAFEBLUE".into()])
        .unwrap();
    w.app.reload();
    w.app.patterns.rule_form.patterns = vec![cafe];
    w.click("Only if");
    w.find("Give each If node a pattern or a param.");
    // The params list opens and writes into the If node, the second "Add" on the page.
    let ifs = w
        .texts
        .iter()
        .filter(|(t, _)| t == "Add")
        .map(|(_, r)| r.center())
        .nth(1)
        .expect("the params list of the If node");
    w.click_at(ifs);
    let amt = w
        .texts
        .iter()
        .find(|(t, _)| t.starts_with("-amt:  "))
        .map(|(t, _)| t.clone())
        .expect("the param list");
    w.click(&amt);
    w.click("-amt:");
    w.key(Key::End);
    w.frame(vec![Event::Text(">100".into())]);
    w.settle();
    // All three made-up debits are over the amount.
    w.find("3 rows go into the flow.");
    w.find("Yes  3");
    w.find("No  0");
    w.click("Search tags, or type a new one");
    w.frame(vec![Event::Text("big".into())]);
    w.click("Create \"big\"");
    w.key(Key::Escape);
    w.click("Save flow");
    assert!(!w.app.patterns.rule_form.open, "{:?}", w.app.error);
    assert_eq!(
        w.my_rules()[0].steps,
        Step::simple("-amt:>100", "", &["big".into()])
    );
    assert!(w.app.data.txs.iter().all(|t| t.tags == ["big"]));
}

#[test]
fn one_flow_gives_a_category_to_all_and_a_tag_to_each_pattern() {
    let mut w = Win::new();
    w.size.y = 1000.0;
    w.app.screen = Screen::Patterns;
    w.app.patterns.tab = Tab::Rules;
    let ids: Vec<i64> = [("Rent", "CAFE"), ("Cook", "COOK"), ("Internet", "NET")]
        .iter()
        .map(|(l, r)| w.app.store.add_pattern(l, &[r.to_string()]).unwrap())
        .collect();
    w.app.reload();
    w.click("New flow");
    w.click("Optional, like Home costs");
    w.frame(vec![Event::Text("Home costs".into())]);
    w.app.patterns.rule_form.patterns = ids.clone();
    w.app.patterns.rule_form.steps = Step::simple("", "Rent + Amenities", &[]);
    for (id, tag) in ids.iter().zip(["rent", "cook", "internet"]) {
        w.app.patterns.rule_form.steps.push(Step::If {
            patterns: vec![*id],
            when: String::new(),
            yes: Step::simple("", "", &[tag.to_string()]),
            no: vec![],
        });
    }
    w.settle();
    w.app.patterns.rule_form.reveal = true;
    w.settle();
    // Only the Rent pattern matches the made-up rows.
    w.find("Yes  3");
    w.app.patterns.rule_form.steps.truncate(2);
    w.settle();
    w.click("Save flow");
    assert!(!w.app.patterns.rule_form.open, "{:?}", w.app.error);
    assert!(
        w.app
            .data
            .txs
            .iter()
            .all(|t| { t.category.as_deref() == Some("Rent + Amenities") && t.tags == ["rent"] })
    );
    assert_eq!(w.app.data.rules[0].name, "Home costs");
    w.find("Home costs");
}

#[test]
fn a_flow_is_saved_with_params_and_no_pattern() {
    let mut w = Win::new();
    w.app.screen = Screen::Patterns;
    w.app.patterns.tab = Tab::Rules;
    w.click("New flow");
    w.app.patterns.rule_form.steps = Step::simple("", "", &["spent".into()]);
    w.settle();
    w.find("Pick a pattern or give a param.");
    w.app.patterns.rule_form.when = "-type:debit".into();
    w.settle();
    w.find("3 rows go into the flow.");
    w.click("Save flow");
    assert!(!w.app.patterns.rule_form.open, "{:?}", w.app.error);
    assert!(w.app.data.txs.iter().all(|t| t.tags == ["spent"]));
    w.find("Any pattern");
}

#[test]
fn run_rules_puts_only_your_rules_on_edited_rows_after_a_second_press() {
    let mut w = Win::new();
    let ids: Vec<i64> = w.app.data.txs.iter().map(|t| t.id).collect();
    w.app.store.set_txn_category(ids[0], Some("Mine")).unwrap();
    let cafe = w
        .app
        .store
        .add_pattern("Cafe", &["CAFEBLUE".into()])
        .unwrap();
    w.app
        .store
        .add_rule(&[cafe], &Step::simple("", "Yours", &[]))
        .unwrap();
    w.app.reload();
    w.app.screen = Screen::Transactions;
    w.app.transactions.tick_for_test(&ids);
    let edited = |w: &Win| {
        w.app
            .data
            .txs
            .iter()
            .find(|t| t.id == ids[0])
            .unwrap()
            .clone()
    };
    w.click("Run rules on 3 rows");
    assert_eq!(edited(&w).category.as_deref(), Some("Mine"));
    w.click("Run your rules on 1 edited row?");
    let row = edited(&w);
    assert_eq!(
        (row.category.as_deref(), row.edited),
        (Some("Yours"), true),
        "{:?}",
        w.app.error
    );
    w.find("Rules ran on 3 rows");
    // The card names the job and its steps.
    w.find("Running the rules on 3 rows");
    w.find("Ran only your rules on 1 rows you edited");
    w.find("Reloading the screens");
}

#[test]
fn a_system_flow_is_edited_restored_and_disabled() {
    let mut w = Win::new();
    w.size.y = 900.0;
    w.app.screen = Screen::Patterns;
    w.app.patterns.tab = Tab::Rules;
    w.settle();
    let first = w.app.data.rules[0].clone();
    w.app
        .store
        .update_rule(first.id, &first.patterns, &Step::simple("", "Mine", &[]))
        .unwrap();
    w.app.reload();
    w.key(Key::ArrowDown);
    w.click("Restore");
    assert_eq!(w.app.data.rules[0], first);
    w.key(Key::ArrowUp);
    w.click("Disable");
    assert!(w.app.data.rules[0].off);
    w.find("system, off");
}

#[test]
fn the_bulk_card_makes_a_category_only_on_apply_and_a_pattern_from_rows() {
    let mut w = Win::new();
    let ids: Vec<i64> = w.app.data.txs.iter().map(|t| t.id).collect();
    w.app.screen = Screen::Transactions;
    w.app.transactions.tick_for_test(&ids);
    w.click("Leave as it is");
    w.frame(vec![Event::Text("Gifts".into())]);
    w.click("Create \"Gifts\"");
    w.find("Gifts (new)");
    let has = |w: &Win| {
        w.app
            .store
            .categories()
            .unwrap()
            .iter()
            .any(|c| c.0 == "Gifts")
    };
    assert!(!has(&w));
    w.click("Apply to 3 rows");
    assert!(has(&w), "{:?}", w.app.error);

    w.app.screen = Screen::Transactions;
    w.app.transactions.tick_for_test(&ids);
    w.click("Make a pattern");
    assert!(w.app.screen == Screen::Transactions && w.app.patterns.pat_form.open);
    w.find("Matches 3 rows.");

    let cafe = w
        .app
        .store
        .add_pattern("Aaa Test", &["NOMATCH".into()])
        .unwrap();
    w.app.reload();
    w.app.patterns.pat_form = Default::default();
    w.app.screen = Screen::Transactions;
    w.app.transactions.tick_for_test(&ids);
    w.click("Add to pattern");
    w.click("Aaa Test");
    w.click("Add to Aaa Test");
    assert!(w.app.screen == Screen::Transactions);
    w.find("Added to Aaa Test");
    assert!(!w.app.patterns.pat_form.open, "{:?}", w.app.error);
    let regexes = &w
        .app
        .data
        .patterns
        .iter()
        .find(|p| p.id == cafe)
        .unwrap()
        .regexes;
    assert!(regexes.len() > 1 && regexes.contains(&"NOMATCH".to_string()));
}

impl Drop for Win {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.app.db_path);
    }
}
