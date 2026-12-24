//! Git paneli; gerçek `git` ve diskteki bir "uzak" depo ile.
use super::git::git;
use super::{Env, start};
use crate::commands::Cmd;
use crate::prompts::Answer;
use crate::scm::{Act, Area, Fail, Ongoing};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn read(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// Kendi kimliği olan depo; makinenin ayarına bağlı kalınmaz.
fn configure(dir: &Path) {
    for (k, v) in [
        ("user.name", "Deneme"),
        ("user.email", "deneme@example.com"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
        ("core.hooksPath", "yok"),
        ("pull.rebase", "false"),
    ] {
        git(dir, &["config", k, v]);
    }
}

/// Uzak depo ve onun iki kopyası; ilkinde tek commit vardır.
pub fn world(root: &Path) -> [PathBuf; 3] {
    let at = ["uzak.git", "bir depo", "iki"].map(|n| root.join(n));
    fs::create_dir_all(&at[1]).unwrap();
    git(root, &["init", "-q", "--bare", "uzak.git"]);
    git(&at[0], &["symbolic-ref", "HEAD", "refs/heads/ana"]);
    git(&at[1], &["init", "-q"]);
    git(&at[1], &["symbolic-ref", "HEAD", "refs/heads/ana"]);
    configure(&at[1]);
    fs::write(at[1].join("a.txt"), "bir\niki\nüç\n").unwrap();
    git(&at[1], &["add", "."]);
    git(&at[1], &["commit", "-qm", "ilk"]);
    git(&at[1], &["remote", "add", "origin", at[0].to_str().unwrap()]);
    at
}

fn clone(root: &Path, at: &[PathBuf; 3]) {
    git(root, &["clone", "-q", at[0].to_str().unwrap(), "iki"]);
    configure(&at[2]);
}

pub fn open(root: &Path, file: &Path) -> Env {
    let mut e = start(&root.join("data"), &[file]);
    e.app().queue.push(Cmd::GitPanel);
    settle(&mut e);
    e
}

/// Sıradaki işlemler ve ardından gelen durum okuması bitene dek bekler.
fn settle(e: &mut Env) {
    e.h.run_steps(2);
    e.app().scm.refresh();
    e.until("git", |a| a.scm.is_idle());
}

fn act(e: &mut Env, a: Act) {
    e.app().git_act(a);
    settle(e);
}

fn paths(e: &Env, area: Area) -> Vec<String> {
    e.h.state().scm.ready().unwrap().paths(area)
}

fn commit(e: &mut Env, message: &str) {
    *e.app().scm.draft().unwrap() = message.into();
    e.h.run_steps(2);
    e.app().commit(false);
    settle(e);
    assert_eq!(e.app().scm.error, None);
}

#[test]
fn changes_are_staged_committed_and_pushed() {
    let d = tempfile::tempdir().unwrap();
    let at = world(d.path());
    let file = at[1].join("a.txt");
    let mut e = open(d.path(), &file);
    assert_eq!(e.app().scm.head.as_deref(), Some("ana"));
    assert!(e.sees("No changes") && e.sees("Publish branch"));
    e.click("Publish branch");
    settle(&mut e);
    let head = |dir: &Path| read(dir, &["rev-parse", "ana"]);
    assert_eq!(head(&at[0]), head(&at[1]));

    e.type_text("yeni\n");
    assert!(e.sees("1 unsaved documents are not included"));
    e.app().queue.push(Cmd::Save);
    e.until("kaydet", |a| a.ws.docs.values().all(|d| !d.is_dirty()));
    fs::write(at[1].join("ş [b].txt"), "b").unwrap();
    fs::write(at[1].join("ş b.txt"), "c").unwrap();
    settle(&mut e);
    assert_eq!(paths(&e, Area::Changed), ["a.txt", "ş [b].txt", "ş b.txt"]);
    // Addaki imler kalıp sayılmaz; yalnızca o dosya eklenir.
    act(&mut e, Act::Stage(vec!["ş [b].txt".into(), "a.txt".into()]));
    assert_eq!(paths(&e, Area::Staged), ["a.txt", "ş [b].txt"]);
    act(&mut e, Act::Unstage(vec!["a.txt".into()]));
    assert_eq!(paths(&e, Area::Changed), ["a.txt", "ş b.txt"]);
    // İleti yokken commit yapılamaz.
    assert!(!e.app().can_commit());
    // `#` ile başlayan satır iletinin parçasıdır.
    commit(&mut e, "başlık\n\n#12 düzeldi");
    assert_eq!(
        read(&at[1], &["log", "-1", "--format=%B"]),
        "başlık\n\n#12 düzeldi"
    );
    assert_eq!(paths(&e, Area::Changed), ["a.txt", "ş b.txt"]);
    assert_eq!(e.app().scm.draft().unwrap(), "");
    // Hazırlanan yoksa hepsi girer.
    *e.app().scm.draft().unwrap() = "hepsi".into();
    e.h.run_steps(2);
    e.click("Commit all");
    settle(&mut e);
    assert!(e.sees("No changes") && e.sees("Push  ↑2") && e.sees("ana ↑2"));
    e.click("Push  ↑2");
    settle(&mut e);
    assert_eq!(head(&at[0]), head(&at[1]));
    // Gönderilmiş commit geri alınmaz.
    assert!(!e.app().can_undo_commit());
}

#[test]
fn pulling_refreshes_open_documents_and_explains_a_rejected_push() {
    let d = tempfile::tempdir().unwrap();
    let at = world(d.path());
    let file = at[1].join("a.txt");
    git(&at[1], &["push", "-qu", "origin", "HEAD"]);
    clone(d.path(), &at);
    fs::write(at[2].join("a.txt"), "bir\nİKİ\nüç\n").unwrap();
    git(&at[2], &["commit", "-qam", "öteki"]);
    git(&at[2], &["push", "-q"]);

    let mut e = open(d.path(), &file);
    fs::write(at[1].join("b.txt"), "b").unwrap();
    settle(&mut e);
    commit(&mut e, "benimki");
    act(&mut e, Act::Push);
    assert_eq!(e.app().scm.error, Some(Fail::Rejected));
    act(&mut e, Act::Pull);
    assert_eq!(e.app().scm.error, None);
    // Belge sorulmadan yenilenir.
    e.until("yenile", |a| a.ws.docs.values().all(|d| !d.loading));
    assert_eq!(e.text(), "bir\nİKİ\nüç\n");
    assert!(e.app().prompts.is_empty() && !e.dirty());
    act(&mut e, Act::Push);
    assert_eq!(e.app().scm.error, None);
    assert_eq!(
        read(&at[0], &["rev-parse", "ana"]),
        read(&at[1], &["rev-parse", "ana"])
    );
    act(&mut e, Act::Pull);
    assert!(e.app().toasts.0.iter().any(|t| t.text == "Already up to date"));
}

#[test]
fn a_file_rewritten_by_git_is_not_taken_for_deleted() {
    let d = tempfile::tempdir().unwrap();
    let at = world(d.path());
    let file = at[1].join("a.txt");
    git(&at[1], &["switch", "-qc", "dal"]);
    fs::write(at[1].join("b.txt"), "b").unwrap();
    git(&at[1], &["rm", "-q", "a.txt"]);
    git(&at[1], &["add", "."]);
    git(&at[1], &["commit", "-qm", "sil"]);
    git(&at[1], &["switch", "-q", "ana"]);
    let mut e = open(d.path(), &file);
    // Denetleyici dosyaya, yeniden yazılırken olmadığı anda bakmış olsun.
    let (id, stamp) = {
        let d = e.app().ws.active_doc().unwrap();
        (d.id, d.stamp.unwrap())
    };
    let gone = crate::jobs::Msg::Disk(vec![(id, file.clone(), stamp, None)]);
    e.app().jobs.send(gone);
    e.h.run_steps(3);
    assert!(!e.dirty() && e.app().ws.active_doc().unwrap().alert.is_none());
    // Dalda gerçekten olmayan dosya ise bildirilir ve metni korunur.
    act(&mut e, Act::Switch("dal".into()));
    e.until("silindi", |a| a.ws.active_doc().unwrap().alert.is_some());
    assert!(e.dirty() && e.text().starts_with("bir"));
}

#[test]
fn conflicts_are_resolved_in_the_editor_or_aborted() {
    let d = tempfile::tempdir().unwrap();
    let at = world(d.path());
    let file = at[1].join("a.txt");
    git(&at[1], &["push", "-qu", "origin", "HEAD"]);
    clone(d.path(), &at);
    for (dir, text) in [(&at[1], "bir\nBENİM\nüç\n"), (&at[2], "bir\nONUN\nüç\n")] {
        fs::write(dir.join("a.txt"), text).unwrap();
        git(dir, &["commit", "-qam", "değişti"]);
    }
    git(&at[2], &["push", "-q"]);
    let mut e = open(d.path(), &file);
    act(&mut e, Act::Pull);
    assert_eq!(e.app().scm.error, Some(Fail::Conflicts));
    assert_eq!(paths(&e, Area::Conflict), ["a.txt"]);
    assert_eq!(e.app().scm.ready().unwrap().ongoing, Some(Ongoing::Merge));
    e.until("yenile", |a| a.ws.docs.values().all(|d| !d.loading));
    assert!(e.text().contains("<<<<<<< "));
    // Birleştirme iletisi hazır gelir ama çakışma dururken commit yapılamaz.
    assert!(e.app().scm.draft().unwrap().starts_with("Merge "));
    assert!(!e.app().can_commit());
    act(&mut e, Act::Resolve(vec!["a.txt".into()]));
    assert_eq!(e.app().scm.error, Some(Fail::Markers("a.txt".into())));
    // Vazgeçmek için onay istenir.
    e.click("Abort");
    let p = e.app().prompts.pop_front().unwrap();
    e.app().answers.push((p, Answer::Primary));
    e.h.run_steps(3);
    settle(&mut e);
    e.until("yenile", |a| a.ws.docs.values().all(|d| !d.loading));
    assert_eq!(e.text(), "bir\nBENİM\nüç\n");
    assert_eq!(e.app().scm.ready().unwrap().ongoing, None);

    act(&mut e, Act::Pull);
    let theirs = Act::Take {
        path: "a.txt".into(),
        theirs: true,
    };
    act(&mut e, theirs);
    assert_eq!(paths(&e, Area::Conflict), [""; 0]);
    assert!(e.app().can_commit());
    e.app().commit(false);
    settle(&mut e);
    assert_eq!(fs::read_to_string(&file).unwrap(), "bir\nONUN\nüç\n");
    let parents = read(&at[1], &["log", "-1", "--format=%P"]);
    assert_eq!(parents.split(' ').count(), 2);
}

#[test]
fn branches_stash_undo_and_discard() {
    let d = tempfile::tempdir().unwrap();
    let at = world(d.path());
    let file = at[1].join("a.txt");
    git(&at[1], &["push", "-qu", "origin", "HEAD"]);
    git(&at[1], &["push", "-q", "origin", "HEAD:refs/heads/uzaktaki"]);
    git(&at[1], &["fetch", "-q"]);
    let mut e = open(d.path(), &file);
    // Yazılan ad yoksa yeni dal önerilir.
    e.app().queue.push(Cmd::GitBranch);
    e.until("dallar", |a| a.pick.is_some());
    assert!(e.sees("origin/uzaktaki"));
    e.type_text("yeni dal");
    e.keys(egui::Modifiers::NONE, egui::Key::Enter);
    settle(&mut e);
    assert_eq!(e.app().scm.head.as_deref(), Some("yeni-dal"));
    act(&mut e, Act::Track("origin/uzaktaki".into()));
    assert_eq!(e.app().scm.head.as_deref(), Some("uzaktaki"));
    act(&mut e, Act::Switch("ana".into()));

    fs::write(&file, "başka\n").unwrap();
    fs::write(at[1].join("yeni.txt"), "y").unwrap();
    act(&mut e, Act::Stash);
    assert_eq!(fs::read_to_string(&file).unwrap(), "bir\niki\nüç\n");
    assert!(!at[1].join("yeni.txt").exists());
    act(&mut e, Act::StashPop);
    assert_eq!(paths(&e, Area::Changed), ["a.txt", "yeni.txt"]);

    commit(&mut e, "geri alınacak");
    assert!(e.app().can_undo_commit());
    act(&mut e, Act::Undo);
    assert_eq!(e.app().scm.draft().unwrap(), "geri alınacak");
    assert_eq!(paths(&e, Area::Staged), ["a.txt", "yeni.txt"]);
    act(&mut e, Act::Unstage(vec!["a.txt".into(), "yeni.txt".into()]));
    act(
        &mut e,
        Act::Discard {
            tracked: vec!["a.txt".into()],
            untracked: vec![],
        },
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "bir\niki\nüç\n");
    assert_eq!(paths(&e, Area::Changed), ["yeni.txt"]);
    // Git'in reddettiği işlem kendi iletisiyle panelde görünür.
    act(&mut e, Act::Switch("olmayan".into()));
    assert!(matches!(&e.app().scm.error, Some(Fail::Git(t)) if t.contains("olmayan")));
}

#[test]
fn opening_a_file_does_not_run_programs_named_by_the_repository() {
    let d = tempfile::tempdir().unwrap();
    let at = world(d.path());
    let file = at[1].join("a.txt");
    let proof = d.path().join("calisti");
    let run = format!("touch '{}'; cat", proof.to_string_lossy().replace('\\', "/"));
    git(&at[1], &["config", "filter.kotu.clean", &run]);
    git(&at[1], &["config", "filter.kotu.required", "true"]);
    fs::write(at[1].join(".gitattributes"), "*.txt filter=kotu\n").unwrap();
    fs::write(&file, "bir\niki\nÜÇ\n").unwrap();
    let mut e = open(d.path(), &file);
    assert_eq!(paths(&e, Area::Changed), [".gitattributes", "a.txt"]);
    assert!(!proof.exists());
    // Kullanıcı işlem yapınca deponun ayarı geçerlidir.
    act(&mut e, Act::Stage(vec!["a.txt".into()]));
    assert!(proof.exists());
}

#[test]
fn a_folder_becomes_a_repository() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("boş");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("a.txt"), "a").unwrap();
    let mut e = start(&d.path().join("data"), &[&dir]);
    e.app().queue.push(Cmd::GitPanel);
    settle(&mut e);
    e.click("Create a repository here");
    settle(&mut e);
    configure(&dir);
    act(&mut e, Act::Stage(vec!["a.txt".into()]));
    act(&mut e, Act::Unstage(vec!["a.txt".into()]));
    assert_eq!(paths(&e, Area::Changed), ["a.txt"]);
    commit(&mut e, "ilk");
    act(&mut e, Act::Push);
    assert_eq!(e.app().scm.error, Some(Fail::NoRemote));
}
