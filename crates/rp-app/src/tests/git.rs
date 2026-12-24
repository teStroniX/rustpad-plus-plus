//! Git işaretleri; gerçek `git` ile.
use super::{Env, start};
use crate::commands::Cmd;
use rp_editor::DiffKind::{self, *};
use std::fs;
use std::ops::Range;
use std::path::Path;
use std::process::Command;

pub fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=Deneme", "-c", "user.email=deneme@example.com"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(args)
        .output()
        .expect("git kurulu olmalı");
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn marks(e: &Env) -> Vec<(Range<usize>, DiffKind)> {
    let a = e.h.state();
    let l = a.git.layer(a.ws.active_id().unwrap());
    l.map_or(vec![], |l| l.marks().cloned().collect())
}

fn wait(e: &mut Env, want: &[(Range<usize>, DiffKind)]) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while marks(e) != want {
        assert!(
            std::time::Instant::now() < end,
            "{:?} yerine {:?}",
            want,
            marks(e)
        );
        e.h.step();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn changed_lines_are_marked_until_they_are_committed() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("depo").join("alt klasör");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("ş a.txt");
    fs::write(&file, "bir\niki\nüç\ndört\n").unwrap();
    git(&dir, &["init", "-q"]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "ilk"]);
    fs::write(&file, "bir\r\nİKİ\r\nüç\r\ndört\r\n").unwrap();
    let mut e = start(&d.path().join("data"), &[&file]);
    // Satır sonu farkı işaretlenmez.
    wait(&mut e, &[(1..2, Changed)]);
    e.type_text("yeni\n");
    wait(&mut e, &[(0..1, Added), (2..3, Changed)]);
    // F7 değişiklikler arasında gezer.
    assert!(e.app().enabled(Cmd::NextDiff));
    for line in [2, 0] {
        e.app().queue.push(Cmd::NextDiff);
        e.h.run_steps(3);
        let (t, d) = e.app().ws.active_mut().unwrap();
        assert_eq!(d.buffer.snapshot().line_of(t.view.primary().head), line);
    }
    e.app().queue.push(Cmd::Save);
    e.until("kaydet", |a| a.ws.docs.values().all(|d| !d.is_dirty()));
    // Dışarıda yapılan commit kendiliğinden görülür.
    git(&dir, &["commit", "-qam", "ikinci"]);
    wait(&mut e, &[]);
    e.app().settings.git_marks = false;
    e.type_text("x");
    e.h.run_steps(5);
    assert_eq!(marks(&e), []);
    assert!(!e.app().enabled(Cmd::NextDiff));
}

#[test]
fn files_outside_a_commit_have_no_marks() {
    let d = tempfile::tempdir().unwrap();
    git(d.path(), &["init", "-q"]);
    let file = d.path().join("a.txt");
    fs::write(&file, "bir\n").unwrap();
    let mut e = start(&d.path().join("data"), &[&file]);
    e.type_text("x");
    e.until("okundu", |a| a.git.is_loaded(a.ws.active_id().unwrap()));
    e.h.run_steps(5);
    assert_eq!(marks(&e), []);
}

#[test]
fn changes_are_shown_reverted_and_compared() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("a.txt");
    fs::write(&file, "bir\r\niki\r\nüç\r\ndört\r\nbeş\r\n").unwrap();
    git(d.path(), &["init", "-q"]);
    git(d.path(), &["add", "."]);
    git(d.path(), &["commit", "-qm", "ilk"]);
    fs::write(&file, "yeni\r\nbir\r\nİKİ\r\ndört\r\nbeş\r\n").unwrap();
    let mut e = start(&d.path().join("data"), &[&file]);
    wait(&mut e, &[(0..1, Added), (2..3, Changed)]);
    // İşarete tıklayınca eski metin açılır.
    let at = |e: &mut Env, line: usize| {
        let v = &e.app().ws.active_tab().unwrap().view;
        v.below_lines(line..line + 1).unwrap() - egui::vec2(3.0, 5.0)
    };
    let p = at(&mut e, 2);
    e.press_at(p);
    assert_eq!(e.app().peek.as_ref().map(|p| p.at), Some(1));
    assert!(e.sees("iki") && e.sees("üç"));
    e.click("Previous change");
    assert_eq!(e.app().peek.as_ref().map(|p| p.at), Some(0));
    e.click("Next change");
    e.click("Revert");
    assert!(e.app().peek.is_none());
    assert_eq!(e.text(), "yeni\r\nbir\r\niki\r\nüç\r\ndört\r\nbeş\r\n");
    wait(&mut e, &[(0..1, Added)]);
    // Geri alma tek adımdır.
    e.keys(egui::Modifiers::COMMAND, egui::Key::Z);
    wait(&mut e, &[(0..1, Added), (2..3, Changed)]);
    // Seçimin değdiği bütün değişiklikler birlikte döner.
    e.keys(egui::Modifiers::COMMAND, egui::Key::A);
    e.app().queue.push(Cmd::RevertChange);
    e.h.run_steps(3);
    assert_eq!(e.text(), "bir\r\niki\r\nüç\r\ndört\r\nbeş\r\n");
    e.keys(egui::Modifiers::COMMAND, egui::Key::Z);
    wait(&mut e, &[(0..1, Added), (2..3, Changed)]);

    // Bütün dosya son commit'teki haliyle karşılaştırılır; eski hal değiştirilemez.
    e.app().queue.push(Cmd::CompareCommit);
    e.until("karşılaştırma", |a| a.compare_is_current());
    assert_eq!((e.app().ws.docs.len(), e.app().ws.focused), (2, 1));
    e.app().copy_diff(false, true);
    let base = |a: &crate::app::App| {
        a.ws.docs
            .values()
            .find(|d| d.base_of.is_some())
            .map(|d| d.is_dirty())
    };
    assert_eq!(base(e.app()), Some(false));
    e.app().end_compare();
    e.h.run_steps(3);
    assert_eq!((base(e.app()), e.app().ws.panes.len()), (None, 1));
    assert_eq!(e.app().ws.docs.len(), 1);
}

#[test]
fn typing_while_a_commit_is_read_does_not_freeze_the_marks() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("depo");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.txt");
    fs::write(&file, "bir\niki\n").unwrap();
    git(&dir, &["init", "-q"]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "ilk"]);
    fs::write(&file, "bir\nİKİ\n").unwrap();
    let mut e = start(&d.path().join("data"), &[&file]);
    wait(&mut e, &[(1..2, Changed)]);
    git(&dir, &["commit", "-qam", "ikinci"]);
    // Commit fark edilip okunurken belge de değişir.
    let repo = crate::git::find_repo(&file).unwrap().git_dir;
    e.app().on_git(crate::git::GitMsg::Moved(vec![repo]));
    e.type_text("x");
    wait(&mut e, &[(0..1, Changed)]);
}
