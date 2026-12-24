//! Kod parçacıkları.
use super::{Env, start};
use crate::commands::Cmd;
use crate::ui::settings_page::Page;
use egui::{Key, Modifiers};
use std::fs;

const NONE: Modifiers = Modifiers::NONE;

fn setup(name: &str, text: &str) -> (tempfile::TempDir, Env) {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join(name);
    fs::write(&p, text).unwrap();
    let mut e = start(&dir.path().join("data"), &[&p]);
    e.h.run_steps(3);
    (dir, e)
}

fn filling(e: &mut Env) -> bool {
    e.app().is_filling_snippet()
}

/// Yazar; açıldıysa öneri listesini kapatır.
fn fill(e: &mut Env, text: &str) {
    e.type_text(text);
    if e.app().completion.is_shown() {
        e.keys(NONE, Key::Escape);
    }
}

/// Yeni dosyanın satır sonu sisteme göre değişir.
fn text(e: &Env) -> String {
    e.text().replace("\r\n", "\n")
}

#[test]
fn a_name_and_tab_open_a_template() {
    let (_d, mut e) = setup("a.sql", "");
    e.type_text("sel");
    e.keys(NONE, Key::Tab);
    assert_eq!(text(&e), "SELECT *\nFROM table\nWHERE condition;");
    // İlk yer seçilidir; yazılan onun yerine geçer, sonrakiler kayar.
    fill(&mut e, "ad, soyad");
    assert!(filling(&mut e));
    e.keys(NONE, Key::Tab);
    fill(&mut e, "kisi");
    e.keys(NONE, Key::Tab);
    fill(&mut e, "yas > 5");
    // Geri dönülebilir.
    e.keys(Modifiers::SHIFT, Key::Tab);
    fill(&mut e, "uye");
    e.keys(NONE, Key::Tab);
    e.keys(NONE, Key::Tab);
    assert!(!filling(&mut e));
    e.type_text("!");
    assert_eq!(text(&e), "SELECT ad, soyad\nFROM uye\nWHERE yas > 5;!");
}

#[test]
fn same_numbers_are_typed_together_with_the_indent_of_the_line() {
    let (_d, mut e) = setup("a.js", "\r\n  ");
    e.keys(Modifiers::COMMAND, Key::End);
    if super::MAC {
        e.keys(Modifiers::COMMAND, Key::ArrowDown);
    }
    e.type_text("for");
    e.keys(NONE, Key::Tab);
    fill(&mut e, "k");
    let want = "\n  for (let k = 0; k < count; k++) {\n      \n  }";
    assert_eq!(text(&e), want);
    // Esc bitirir, geri alma kalıbı da kaldırır.
    e.keys(NONE, Key::Escape);
    assert!(!filling(&mut e));
    e.keys(Modifiers::COMMAND, Key::Z);
    e.keys(Modifiers::COMMAND, Key::Z);
    assert_eq!(text(&e), "\n  for");
}

#[test]
fn tab_stays_an_indent_elsewhere() {
    let (_d, mut e) = setup("a.txt", "");
    e.type_text("sel");
    e.keys(NONE, Key::Tab);
    assert_eq!(e.text().trim_end(), "sel");
    assert!(e.text().len() > 3);
    // Hazır kalıplar kapatılabilir.
    let (_d, mut e) = setup("a.sql", "");
    e.app().settings.ready_snippets = false;
    e.app().settings.completion = false;
    e.type_text("sel");
    e.keys(NONE, Key::Tab);
    assert_eq!(e.text().trim_end(), "sel");
}

#[test]
fn own_snippets_are_kept_and_win() {
    let (d, mut e) = setup("a.sql", "bir $x\n");
    e.keys(Modifiers::COMMAND, Key::A);
    e.app().queue.push(Cmd::EditSnippets);
    e.h.run_steps(3);
    assert!(e.app().settings_open);
    let own = &mut e.app().snippets.own.snippet;
    assert_eq!(
        (own[0].language.as_str(), own[0].text.as_str()),
        ("SQL", "bir \\$x\n")
    );
    own[0].name = "sel".into();
    e.h.run_steps(3);
    let file = d.path().join("data/snippets.toml");
    assert!(fs::read_to_string(&file).unwrap().contains("name = \"sel\""));
    drop(e);
    let p = d.path().join("b.sql");
    fs::write(&p, "").unwrap();
    let mut e = start(&d.path().join("data"), &[&p]);
    e.h.run_steps(3);
    e.type_text("sel");
    e.keys(NONE, Key::Tab);
    assert_eq!(text(&e), "bir $x\n");
    // Listeden de seçilir; hazır olanın kopyası düzenlenir.
    e.app().queue.push(Cmd::Snippets);
    e.h.run_steps(3);
    assert!(e.sees("upd"));
    e.app().pick = None;
    e.app().open_settings(Page::Snippets);
    e.h.run_steps(3);
    e.click("Edit a copy: sel");
    assert_eq!(e.app().snippets.own.snippet.len(), 2);
}
