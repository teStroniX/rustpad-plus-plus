//! CSV tablo görünümü.
use super::{Env, start};
use crate::commands::Cmd;
use crate::ui::preview::Mode;
use egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use std::fs;

fn open(text: &str) -> (tempfile::TempDir, Env) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.csv");
    fs::write(&file, text).unwrap();
    let mut e = start(&dir.path().join("data"), &[&file]);
    e.app().queue.push(Cmd::Preview);
    ready(&mut e);
    (dir, e)
}

fn ready(e: &mut Env) {
    e.h.run_steps(3);
    e.until("tablo", |a| a.ws.active_tab().unwrap().preview.table.is_ready());
    e.h.run_steps(2);
}

/// Bir sütunun listedeki sırayla değerleri.
fn column(e: &Env, c: usize) -> Vec<String> {
    let t = &e.h.state().ws.active_tab().unwrap().preview.table;
    (0..t.len()).map(|r| t.text_of(r, Some(c)).unwrap().0).collect()
}

const DATA: &str = "ad;tutar;not\nçilek;1.250,50;\"iki\nsatır\"\nelma;90;x\nceviz;1.000;y\n";

#[test]
fn headers_sort_and_the_box_filters() {
    let (_d, mut e) = open(DATA);
    assert_eq!(column(&e, 0), ["çilek", "elma", "ceviz"]);
    e.h.get_by_label("tutar").click();
    ready(&mut e);
    assert_eq!(column(&e, 1), ["1.000", "90", "1.250,50"]);
    e.h.get_by_label("ad").click();
    ready(&mut e);
    assert_eq!(column(&e, 0), ["ceviz", "çilek", "elma"]);
    e.h.get_by_label("ad").click();
    ready(&mut e);
    assert_eq!(column(&e, 0), ["elma", "çilek", "ceviz"]);
    // Ctrl+F tablonun kutusuna gider.
    e.keys(Modifiers::COMMAND, Key::F);
    e.type_text("EL");
    ready(&mut e);
    assert_eq!(column(&e, 0), ["elma"]);
    assert_eq!(e.app().preview_mode(), Mode::Preview);
    assert_eq!(e.text(), DATA);
}

#[test]
fn cells_are_reached_with_keys_copied_and_shown_in_the_text() {
    let (_d, mut e) = open(DATA);
    e.keys(Modifiers::NONE, Key::ArrowRight);
    e.keys(Modifiers::NONE, Key::ArrowDown);
    e.h.event(egui::Event::Copy);
    e.h.step();
    let copied =
        e.h.output()
            .platform_output
            .commands
            .iter()
            .find_map(|c| match c {
                egui::OutputCommand::CopyText(t) => Some(t.clone()),
                _ => None,
            });
    assert_eq!(copied.as_deref(), Some("90"));
    e.keys(Modifiers::NONE, Key::Enter);
    e.h.run_steps(3);
    assert_eq!(e.app().preview_mode(), Mode::Edit);
    let at = DATA.find("90").unwrap();
    let sel = e.h.state().ws.active_tab().unwrap().view.primary().range();
    assert_eq!(sel, at..at + 2);
}

#[test]
fn edits_beside_the_table_reach_it() {
    let (_d, mut e) = open("a,b\n1,2\n");
    e.app().queue.push(Cmd::PreviewSide);
    ready(&mut e);
    e.keys(Modifiers::COMMAND, Key::End);
    e.type_text("3,4,5");
    ready(&mut e);
    assert_eq!(column(&e, 0), ["1", "3"]);
    // Yandaki hücreye tıklamak metinde onu seçer.
    e.h.get_by_label("4").click();
    e.h.run_steps(4);
    let sel = e.h.state().ws.active_tab().unwrap().view.primary().range();
    assert_eq!(e.text()[sel].to_owned(), "4");
}

#[test]
fn a_large_table_is_drawn_in_part() {
    let mut text = String::from("no,ad,tutar\n");
    for i in 0..400_000_u32 {
        text.push_str(&format!(
            "{i},ad {},{}\n",
            i % 977,
            (u64::from(i) * 7919) % 100_003
        ));
    }
    let (_d, mut e) = open(&text);
    let started = std::time::Instant::now();
    e.h.run_steps(20);
    let frame = started.elapsed() / 20;
    assert!(frame.as_millis() < 60, "{frame:?}");
    e.keys(Modifiers::COMMAND, Key::End);
    e.h.run_steps(2);
    assert!(e.h.query_by_label("399999").is_some());
    e.h.get_by_label("tutar").click();
    ready(&mut e);
    let t = &e.h.state().ws.active_tab().unwrap().preview.table;
    let at = |r| t.text_of(r, Some(2)).unwrap().0.parse::<u32>().unwrap();
    assert!((1..t.len()).step_by(997).all(|r| at(r - 1) <= at(r)));
}
