//! Git geçmişi ve satırın sahibi; gerçek `git` ile.
use super::Env;
use super::git::git;
use super::scm::{open, world};
use crate::commands::Cmd;
use std::fs;
use std::path::Path;

fn commit(dir: &Path, who: &str, message: &str) {
    git(dir, &["add", "-A"]);
    let author = format!("{who} <x@example.com>");
    git(dir, &["commit", "-qm", message, "--author", &author]);
}

/// Bölmelerdeki belgelerin adı ve metni.
fn sides(e: &Env) -> Vec<(String, String)> {
    let a = e.h.state();
    let one = |p: &crate::documents::Pane| {
        let d = &a.ws.docs[&p.tabs[p.active].doc];
        let s = d.buffer.snapshot();
        let text = String::from_utf8(s.read(0..s.len())).unwrap();
        (a.doc_name(d), text)
    };
    a.ws.panes.iter().map(one).collect()
}

fn compared(e: &mut Env) -> Vec<(String, String)> {
    e.until("karşılaştırma", |a| {
        a.is_comparing() && a.compare_is_current()
    });
    sides(e)
}

#[test]
fn old_versions_are_listed_and_compared() {
    let d = tempfile::tempdir().unwrap();
    let at = world(d.path());
    let dir = &at[1];
    git(dir, &["mv", "a.txt", "yeni ad.txt"]);
    commit(dir, "Ada", "ad değişti");
    let file = dir.join("yeni ad.txt");
    fs::write(&file, "bir\nİKİ\nüç\n").unwrap();
    fs::write(dir.join("b.txt"), "b\n").unwrap();
    commit(dir, "Cem", "iki büyüdü\n\nayrıntı");
    fs::write(&file, "bir\nİKİ\nüç\ndört\n").unwrap();
    let mut e = open(d.path(), &file);
    let titles = |e: &Env| {
        let c = e.h.state().history.commits.clone();
        c.iter().map(|c| c.title().to_owned()).collect::<Vec<_>>()
    };
    e.click("History");
    e.until("geçmiş", |a| a.history.commits.len() == 3);
    assert_eq!(titles(&e), ["iki büyüdü", "ad değişti", "ilk"]);

    // Commit'in dosyaları ve orada yaptığı.
    e.click("iki büyüdü");
    e.until("dosyalar", |a| {
        a.history.expanded.as_ref().is_some_and(|x| x.1.is_some())
    });
    assert!(e.sees("b.txt"));
    // Eklenen dosyanın önceki hali yoktur.
    e.click("b.txt");
    let got = compared(&mut e);
    assert_eq!(got[0], ("b.txt (none)".into(), String::new()));
    assert_eq!(got[1].1, "b\n");
    // Eski sürüm açıkken panel aynı depoda kalır ve sürüm değiştirilemez.
    assert!(e.app().ws.active_doc().unwrap().read_only());
    e.h.run_steps(5);
    assert_eq!(titles(&e).len(), 3);
    {
        use egui_kittest::kittest::Queryable;
        let row =
            e.h.get_by_role_and_label(egui::accesskit::Role::ListItem, "yeni ad.txt");
        row.click();
    }
    e.until("öteki", |a| {
        let name = |d: &crate::documents::Document| d.base_of.as_ref().map(|o| o.name.clone());
        a.ws.active_doc().and_then(name).as_deref() == Some("yeni ad.txt")
    });
    let got = compared(&mut e);
    assert_eq!(got[0].1, "bir\niki\nüç\n");
    assert_eq!(got[1].1, "bir\nİKİ\nüç\n");
    e.app().end_compare();
    e.h.run_steps(3);
    // Yalnızca karşılaştırma için açılanlar kapanır.
    assert_eq!(e.app().ws.docs.len(), 1);
    assert_eq!(e.text(), "bir\nİKİ\nüç\ndört\n");

    // Dosyanın geçmişi eski adını da izler; tıklanan sürüm bugünküyle karşılaştırılır.
    e.app().queue.push(Cmd::FileHistory);
    e.until("dosya", |a| {
        // Eski liste, yenisi istenene dek bir kare daha durur.
        a.history.commits.first().is_some_and(|c| c.file.is_some())
    });
    assert_eq!(titles(&e), ["iki büyüdü", "ad değişti", "ilk"]);
    e.click("ilk");
    let got = compared(&mut e);
    assert!(got[0].0.starts_with("a.txt ("), "{}", got[0].0);
    assert_eq!(got[0].1, "bir\niki\nüç\n");
    assert_eq!(got[1], ("yeni ad.txt".into(), "bir\nİKİ\nüç\ndört\n".into()));
    assert!(!e.app().ws.active_doc().unwrap().read_only());
    // Yeni commit listeye kendiliğinden girer.
    e.app().end_compare();
    commit(dir, "Ada", "dört");
    e.until("yeni commit", |a| a.history.commits.len() == 4);
}

#[test]
fn the_author_of_a_line_follows_the_edits() {
    let d = tempfile::tempdir().unwrap();
    let at = world(d.path());
    let file = at[1].join("a.txt");
    fs::write(&file, "bir\niki\nüç\ndört\n").unwrap();
    commit(&at[1], "Ada", "dördü ekle");
    let mut e = open(d.path(), &file);
    let id = e.app().ws.active_id().unwrap();
    let who = |a: &crate::app::App, line| {
        let w = a.line_author(id, line)?;
        Some((w.0.author.clone(), w.1))
    };
    e.until("sahip", |a| who(a, 0).is_some());
    assert_eq!(who(e.app(), 3), Some(("Ada".into(), 3)));
    // Yeni satırın sahibi yoktur, sonrakiler kayar.
    e.app().focus_editor = true;
    e.h.run_steps(2);
    e.type_text("yeni\n");
    e.until("kayma", |a| who(a, 4).is_some());
    assert_eq!(who(e.app(), 0), None);
    assert_eq!(who(e.app(), 1), Some(("Deneme".into(), 0)));
    assert_eq!(who(e.app(), 4), Some(("Ada".into(), 3)));
    // Satırı değiştiren commit, o satırda açılır.
    let (tab, doc) = e.app().ws.active_mut().unwrap();
    tab.view.go_to_line(&doc.buffer, 4);
    e.h.run_steps(2);
    e.app().queue.push(Cmd::LineCommit);
    let got = compared(&mut e);
    assert_eq!(got[0].1, "bir\niki\nüç\n");
    assert_eq!(got[1].1, "bir\niki\nüç\ndört\n");
    assert_eq!((e.app().ws.focused, e.app().caret_line()), (1, 3));
    e.app().end_compare();
    e.app().settings.git_blame = false;
    e.h.run_steps(3);
    assert_eq!(who(e.app(), 4), None);
}
