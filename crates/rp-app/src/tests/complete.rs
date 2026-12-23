//! Sözcük tamamlama.
use super::{Env, start};
use crate::commands::Cmd;
use egui::{Key, Modifiers};
use std::fs;

fn setup(files: &[(&str, &str)]) -> (tempfile::TempDir, Env) {
    let dir = tempfile::tempdir().unwrap();
    let paths: Vec<_> = files
        .iter()
        .map(|(n, t)| {
            let p = dir.path().join(n);
            fs::write(&p, t).unwrap();
            p
        })
        .collect();
    let refs: Vec<_> = paths.iter().map(|p| p.as_path()).collect();
    let mut e = start(&dir.path().join("data"), &refs);
    e.h.run_steps(3);
    (dir, e)
}

fn items(e: &Env) -> Vec<String> {
    let p = e.h.state().completion.popup.as_ref();
    p.map_or(vec![], |p| p.items.iter().map(|i| i.text.clone()).collect())
}

fn end(e: &mut Env) {
    e.keys(Modifiers::COMMAND, Key::End);
    if super::MAC {
        e.keys(Modifiers::COMMAND, Key::ArrowDown);
    }
}

#[test]
fn typing_code_offers_words_and_tab_accepts() {
    let (_d, mut e) = setup(&[("a.rs", "fn hesapla_toplam() {}\nfn hesap() {}\n")]);
    end(&mut e);
    e.type_text("h");
    assert!(items(&e).is_empty());
    e.type_text("es");
    assert_eq!(items(&e)[..2], ["hesap", "hesapla_toplam"]);
    e.keys(Modifiers::NONE, Key::ArrowDown);
    e.keys(Modifiers::NONE, Key::Tab);
    assert!(e.text().ends_with("\nhesapla_toplam"), "{}", e.text());
    assert!(items(&e).is_empty());
    // Tek adımda geri alınır, liste kapalıyken Tab girintidir.
    e.keys(Modifiers::COMMAND, Key::Z);
    assert!(e.text().ends_with("\nhes"), "{}", e.text());
}

#[test]
fn enter_only_accepts_a_chosen_word() {
    let (_d, mut e) = setup(&[("a.rs", "let sonuc = 1;\n")]);
    end(&mut e);
    e.type_text("son");
    assert_eq!(items(&e)[0], "sonuc");
    e.keys(Modifiers::NONE, Key::Enter);
    assert!(e.text().trim_end().ends_with("son") && items(&e).is_empty());
    e.type_text("son");
    e.keys(Modifiers::NONE, Key::Escape);
    assert!(items(&e).is_empty());
    e.app().open_completion();
    e.h.run_steps(3);
    // Tek öneri hemen yazılır.
    assert!(e.text().ends_with("sonuc"), "{}", e.text());
}

#[test]
fn words_of_other_documents_and_keywords_are_offered() {
    let (_d, mut e) = setup(&[("b.txt", "kargo_takip"), ("a.py", "")]);
    e.type_text("ka");
    e.until("öteki belge", |a| {
        a.completion.popup.as_ref().is_some_and(|p| !p.items.is_empty())
    });
    assert_eq!(items(&e), ["kargo_takip"]);
    e.keys(Modifiers::NONE, Key::Escape);
    e.type_text(" cont");
    assert_eq!(items(&e), ["continue"]);
    // Kapatılınca kendiliğinden açılmaz.
    e.keys(Modifiers::NONE, Key::Escape);
    e.app().settings.completion = false;
    e.type_text("i");
    assert!(items(&e).is_empty());
}

#[test]
fn plain_text_opens_the_list_only_when_asked() {
    let (_d, mut e) = setup(&[("a.txt", "defter defterdar\n")]);
    end(&mut e);
    e.type_text("def");
    assert!(items(&e).is_empty());
    e.app().queue.push(Cmd::Complete);
    e.h.run_steps(3);
    assert_eq!(items(&e), ["defterdar", "defter"]);
    e.click("defter");
    assert!(e.text().ends_with("\ndefter"), "{}", e.text());
}
