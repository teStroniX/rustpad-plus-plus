//! Git işaretleri; gerçek `git` ile.
use super::{Env, start};
use crate::commands::Cmd;
use rp_editor::DiffKind::{self, *};
use std::fs;
use std::ops::Range;
use std::path::Path;
use std::process::Command;

fn git(dir: &Path, args: &[&str]) {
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
