//! Canlı takip ve satır süzme.
use super::{Env, start};
use crate::commands::Cmd;
use crate::i18n::T;
use egui::{Key, Modifiers};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

fn setup(text: &str) -> (tempfile::TempDir, PathBuf, Env) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("app.log");
    fs::write(&file, text).unwrap();
    let mut e = start(&dir.path().join("data"), &[&file]);
    e.h.run_steps(3);
    (dir, file, e)
}

fn append(p: &Path, t: &str) {
    let mut f = File::options().append(true).open(p).unwrap();
    f.write_all(t.as_bytes()).unwrap();
}

fn run(e: &mut Env, c: Cmd) {
    e.app().queue.push(c);
    e.h.run_steps(3);
}

fn has(e: &mut Env, t: &str) {
    let t = t.to_owned();
    e.until("yeni içerik", |a| {
        let s = a.ws.active_doc().unwrap().buffer.snapshot();
        String::from_utf8(s.read(0..s.len())).unwrap() == t
    });
}

fn end_visible(e: &Env) -> bool {
    e.h.state().ws.active_tab().unwrap().view.at_end()
}

#[test]
fn new_lines_appear_and_the_view_stays_at_the_end() {
    let old = "satır\n".repeat(300);
    let (_d, file, mut e) = setup(&old);
    e.click("Follow file live");
    assert!(end_visible(&e) && !e.dirty());
    append(&file, "yeni\n");
    let mut now = old + "yeni\n";
    has(&mut e, &now);
    e.h.run_steps(2);
    assert!(end_visible(&e) && !e.dirty());
    assert!(e.h.state().prompts.is_empty());
    // Yukarı kaydırılmış görünüm yerinde kalır; belge salt okunurdur.
    e.app()
        .ws
        .active_mut()
        .unwrap()
        .0
        .view
        .set_selections(vec![rp_text::Selection::caret(0)]);
    e.h.run_steps(3);
    e.type_text("x");
    assert!(!end_visible(&e));
    append(&file, "son\n");
    now += "son\n";
    has(&mut e, &now);
    assert!(!end_visible(&e));
    run(&mut e, Cmd::Follow);
    e.type_text("x");
    assert!(e.dirty());
}

#[test]
fn a_replaced_log_is_read_from_the_start() {
    let (_d, file, mut e) = setup("eski bir\neski iki\n");
    run(&mut e, Cmd::Follow);
    fs::write(&file, "yeni\n").unwrap();
    has(&mut e, "yeni\n");
    fs::remove_file(&file).unwrap();
    e.until("silindi", |a| a.ws.active_doc().unwrap().alert.is_some());
    assert!(!e.dirty());
    fs::write(&file, "üçüncü\n").unwrap();
    has(&mut e, "üçüncü\n");
    assert!(e.h.state().ws.active_doc().unwrap().alert.is_none());
    // Takip bitince silinmiş dosyanın içeriği kaydedilmemiş sayılır.
    fs::remove_file(&file).unwrap();
    e.until("silindi", |a| a.ws.active_doc().unwrap().alert.is_some());
    run(&mut e, Cmd::Follow);
    assert!(e.dirty());
}

#[test]
fn filter_lists_matching_lines_and_grows_with_the_file() {
    let (_d, file, mut e) = setup("INFO a\nERROR b\nINFO c\nerror d\nINFO e");
    let count = |a: &crate::app::App| a.ws.active_tab().unwrap().filter.as_ref()?.count();
    run(&mut e, Cmd::Follow);
    e.keys(Modifiers::COMMAND | Modifiers::SHIFT, Key::L);
    e.type_text("error");
    e.until("süzüldü", |a| count(a) == Some(2));
    assert!(e.h.state().ws.active_tab().unwrap().view.is_filtered());
    // Yarım kalan son satır tamamlanınca o da sayılır.
    append(&file, " ERROR f\nINFO g\nError h\n");
    e.until("yeniler", |a| count(a) == Some(4));
    e.type_text("zzz");
    e.until("eşleşme yok", |a| count(a) == Some(0));
    e.keys(Modifiers::NONE, Key::Escape);
    let tab = e.h.state().ws.active_tab().unwrap();
    assert!(tab.filter.is_none() && !tab.view.is_filtered());
}

#[test]
fn a_filtered_document_refuses_edits() {
    let (_d, _file, mut e) = setup("a\nb\na\n");
    run(&mut e, Cmd::FilterLines);
    e.type_text("a");
    e.until("süzüldü", |a| a.ws.active_tab().unwrap().view.is_filtered());
    e.keys(Modifiers::NONE, Key::Enter);
    e.type_text("x");
    e.app().paste_text("y");
    run(&mut e, Cmd::Op(rp_ops::Op::DeleteLines));
    assert_eq!(e.text(), "a\nb\na\n");
    let said = e.app().t(T::ReadOnlyNow);
    assert!(!said.is_empty() && e.app().is_read_only());
}
