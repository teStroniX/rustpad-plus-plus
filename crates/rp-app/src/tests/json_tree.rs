//! JSON ağaç görünümü.
use super::{Env, start};
use crate::commands::Cmd;
use crate::ui::preview::Mode;
use egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use std::fs;

const NONE: Modifiers = Modifiers::NONE;
const DATA: &str = r#"{
  "ad": "deneme",
  "liste": [1, {"iç alan": true}],
  "nesne": {"x": null}
}"#;

fn open(text: &str, cmd: Cmd) -> (tempfile::TempDir, Env) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.json");
    fs::write(&file, text).unwrap();
    let mut e = start(&dir.path().join("data"), &[&file]);
    e.app().queue.push(cmd);
    ready(&mut e);
    (dir, e)
}

fn ready(e: &mut Env) {
    e.h.run_steps(3);
    e.until("ağaç", |a| a.ws.active_tab().unwrap().preview.tree.is_ready());
    e.h.run_steps(2);
}

fn path(e: &Env) -> String {
    let t = &e.h.state().ws.active_tab().unwrap().preview.tree;
    t.selected_path().unwrap_or_default().to_owned()
}

fn copied(e: &mut Env) -> Option<String> {
    e.h.output()
        .platform_output
        .commands
        .iter()
        .find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
}

#[test]
fn branches_open_with_keys_and_the_path_is_copied() {
    let (_d, mut e) = open(DATA, Cmd::Preview);
    assert!(e.h.query_by_label("ad: \"deneme\"").is_some());
    e.keys(NONE, Key::End);
    e.keys(NONE, Key::ArrowUp);
    e.keys(NONE, Key::ArrowUp);
    assert_eq!(path(&e), "$.liste[1][\"iç alan\"]");
    // Sol ok kapsayana çıkar, sonra onu kapatır.
    e.keys(NONE, Key::ArrowLeft);
    e.keys(NONE, Key::ArrowLeft);
    assert_eq!(path(&e), "$.liste[1]");
    assert!(e.h.query_by_label("iç alan: true").is_none());
    e.h.get_by_label("Copy field path").click();
    e.h.step();
    assert_eq!(copied(&mut e).as_deref(), Some("$.liste[1]"));
    e.keys(NONE, Key::Home);
    e.keys(NONE, Key::ArrowDown);
    e.h.event(egui::Event::Copy);
    e.h.step();
    assert_eq!(copied(&mut e).as_deref(), Some("deneme"));
    e.keys(NONE, Key::Enter);
    e.h.run_steps(3);
    assert_eq!(e.app().preview_mode(), Mode::Edit);
    let sel = e.h.state().ws.active_tab().unwrap().view.primary().range();
    assert_eq!(&DATA[sel], "\"deneme\"");
}

#[test]
fn search_opens_the_branch_and_wraps() {
    let (_d, mut e) = open(DATA, Cmd::Preview);
    e.keys(NONE, Key::Home);
    e.keys(NONE, Key::ArrowLeft);
    assert!(e.h.query_by_label("ad: \"deneme\"").is_none());
    e.keys(Modifiers::COMMAND, Key::F);
    e.type_text("NE");
    ready(&mut e);
    assert_eq!(path(&e), "$.ad");
    e.keys(NONE, Key::Enter);
    e.h.run_steps(2);
    assert_eq!(path(&e), "$.nesne");
    e.keys(NONE, Key::Enter);
    e.h.run_steps(2);
    assert_eq!(path(&e), "$.ad");
}

#[test]
fn edits_beside_the_tree_keep_open_branches() {
    let (_d, mut e) = open(DATA, Cmd::PreviewSide);
    e.h.get_by_label("x: null").click();
    e.h.run_steps(4);
    let sel = e.h.state().ws.active_tab().unwrap().view.primary().range();
    assert_eq!(&DATA[sel], "null");
    assert_eq!(path(&e), "$.nesne.x");
    // Metinde yazılan ağaca yansır, seçili alan yolundan bulunur.
    e.type_text("[7]");
    ready(&mut e);
    assert_eq!(path(&e), "$.nesne.x");
    assert!(e.h.query_by_label("x: [1]").is_some());
    e.type_text("}");
    ready(&mut e);
    assert!(e.h.query_by_label_contains("JSON error on line").is_some());
}

#[test]
fn a_large_tree_is_drawn_in_part() {
    let rows: Vec<_> = (0..300_000)
        .map(|i| format!("{{\"no\":{i},\"ad\":\"kişi {i}\"}}"))
        .collect();
    let (_d, mut e) = open(&format!("[{}]", rows.join(",\n")), Cmd::Preview);
    let lines = |e: &Env| e.h.state().ws.active_tab().unwrap().preview.tree.len();
    assert_eq!(lines(&e), 300_001);
    let started = std::time::Instant::now();
    e.h.run_steps(20);
    let frame = started.elapsed() / 20;
    assert!(frame.as_millis() < 60, "{frame:?}");
    e.keys(Modifiers::COMMAND, Key::F);
    e.type_text("kişi 299998");
    ready(&mut e);
    assert_eq!(path(&e), "$[299998].ad");
    assert_eq!(lines(&e), 300_003);
}
