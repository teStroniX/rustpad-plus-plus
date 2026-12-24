//! Dosyaya hızlı geçiş ve ana hat.
use super::start;
use crate::commands::Cmd;
use crate::outline::Status;
use crate::pick::PickKind;
use egui::{Key, Modifiers};
use std::fs;

const CTRL: Modifiers = Modifiers::COMMAND;
const CODE: &str = "struct A;\nimpl A {\n    fn bir() {}\n    fn iki() {}\n}\n";

fn caret(e: &mut super::Env) -> (String, usize) {
    e.until("açılış", |a| !a.ws.active_doc().unwrap().loading);
    e.h.run_steps(3);
    let a = e.app();
    let (tab, d) = a.ws.active().unwrap();
    let line = d.buffer.snapshot().line_of(tab.view.primary().head);
    (d.file_name().unwrap_or_default(), line)
}

#[test]
fn files_open_by_name_line_and_symbol() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("proje");
    fs::create_dir_all(root.join("alt")).unwrap();
    fs::write(root.join("alt/kod.rs"), CODE).unwrap();
    fs::write(root.join("not.md"), "# Bir\n\n## İki\n").unwrap();
    let mut e = start(&d.path().join("data"), &[&root.join("not.md")]);
    e.app().set_folder(root);
    e.keys(CTRL, Key::P);
    e.until("liste", |a| !a.files.loading);
    e.type_text("kdrs:4");
    e.keys(Modifiers::NONE, Key::Enter);
    assert_eq!(caret(&mut e), ("kod.rs".into(), 3));
    let path = e.app().active_path().unwrap();
    assert!(
        path.to_string_lossy()
            .ends_with(&["alt", "kod.rs"].join(std::path::MAIN_SEPARATOR_STR))
    );
    // Boş sorguda Enter önceki dosyaya döner.
    e.keys(CTRL, Key::P);
    e.keys(Modifiers::NONE, Key::Enter);
    assert_eq!(caret(&mut e).0, "not.md");
    e.keys(CTRL, Key::P);
    e.type_text("@iki");
    assert_eq!(e.app().pick.as_ref().unwrap().kind, PickKind::Symbols);
    e.until("ana hat", |a| a.pick.as_ref().is_some_and(|p| p.shown.len() == 1));
    e.keys(Modifiers::NONE, Key::Enter);
    assert_eq!(caret(&mut e), ("not.md".into(), 2));
}

#[test]
fn the_outline_follows_the_document() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("kod.rs");
    fs::write(&file, CODE).unwrap();
    let mut e = start(&d.path().join("data"), &[&file]);
    e.app().queue.push(Cmd::Outline);
    let names = |a: &crate::app::App| match a.outline_of(a.ws.active_doc().unwrap()) {
        Status::Ready(s) => s
            .iter()
            .map(|s| format!("{}{}", "-".repeat(s.depth), s.name))
            .collect(),
        _ => vec![],
    };
    e.until("ana hat", |a| names(a) == ["A", "A", "-bir", "-iki"]);
    e.h.run_steps(2);
    e.click("iki");
    assert_eq!(caret(&mut e).1, 3);
    e.app().queue.push(Cmd::GoToLine);
    e.h.run_steps(2);
    e.type_text("1");
    e.keys(Modifiers::NONE, Key::Enter);
    e.type_text("enum Yeni {}\n");
    e.until("güncel ana hat", |a| {
        names(a).first().is_some_and(|n| n == "Yeni")
    });
}
