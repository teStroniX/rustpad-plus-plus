//! Karşılaştırma: gerçek uygulama, penceresiz egui.
use super::{Env, start};
use crate::app::App;
use crate::commands::Cmd;
use crate::compare::Status;
use crate::documents::DocId;
use egui::{Key, Modifiers};
use std::path::PathBuf;

struct Files {
    _dir: tempfile::TempDir,
    data: PathBuf,
    a: PathBuf,
    b: PathBuf,
}

fn files(a: &str, b: &str) -> Files {
    let dir = tempfile::tempdir().unwrap();
    let p = |n: &str| dir.path().join(n);
    std::fs::write(p("a.txt"), a).unwrap();
    std::fs::write(p("b.txt"), b).unwrap();
    Files {
        data: p("data"),
        a: p("a.txt"),
        b: p("b.txt"),
        _dir: dir,
    }
}

fn id(a: &App, name: &str) -> DocId {
    let d =
        a.ws.docs
            .values()
            .find(|d| d.file_name().as_deref() == Some(name));
    d.unwrap().id
}

fn compared(e: &mut Env) -> Status {
    e.until("karşılaştırma", |a| a.compare_status() != Status::Working);
    e.app().compare_status()
}

/// a.txt solda, b.txt sağda.
fn begin(f: &Files) -> Env {
    let mut e = start(&f.data, &[&f.a, &f.b]);
    let (a, b) = (id(e.app(), "a.txt"), id(e.app(), "b.txt"));
    e.app().start_compare(a, b);
    e
}

fn line(e: &mut Env) -> usize {
    let a = e.app();
    let head = a.ws.active_tab().unwrap().view.primary().head;
    a.ws.active_doc().unwrap().buffer.snapshot().line_of(head)
}

const F7: (Modifiers, Key) = (Modifiers::NONE, Key::F7);

#[test]
fn picks_another_tab_and_walks_the_differences() {
    let f = files("1\n2\n3\n4\n5\n6\n", "1\n2x\n3\n4\nyeni\n5\n6\n");
    let mut e = start(&f.data, &[&f.b, &f.a]);
    e.keys(Modifiers::COMMAND, Key::F7);
    assert_eq!(e.app().pick.as_ref().unwrap().items.len(), 2);
    e.type_text("b.txt");
    e.keys(Modifiers::NONE, Key::Enter);
    assert_eq!(compared(&mut e), Status::Differs(Some(0), 2));
    assert_eq!(line(&mut e), 1);
    e.keys(F7.0, F7.1);
    assert_eq!(
        (line(&mut e), e.app().compare_status()),
        (4, Status::Differs(Some(1), 2))
    );
    e.keys(F7.0, F7.1);
    assert_eq!(line(&mut e), 1);
    e.keys(Modifiers::SHIFT, Key::F7);
    assert_eq!(line(&mut e), 4);
    // Karşılaştırma için açılan bölme, bitince kapanır.
    assert_eq!(e.app().ws.panes.len(), 2);
    e.keys(Modifiers::COMMAND, Key::F7);
    assert!(!e.app().is_comparing());
    assert_eq!(e.app().ws.panes.len(), 1);
    assert_eq!(e.app().ws.docs.len(), 2);
}

#[test]
fn follows_edits_and_options() {
    let f = files("bir\niki\nüç", "bir\niki\nüç");
    let mut e = begin(&f);
    assert_eq!(compared(&mut e), Status::Same);
    e.type_text("x");
    e.until("fark", |a| matches!(a.compare_status(), Status::Differs(_, 1)));
    e.keys(Modifiers::COMMAND, Key::Z);
    e.until("aynı", |a| a.compare_status() == Status::Same);
    e.type_text("  ");
    e.until("boşluk farkı", |a| {
        matches!(a.compare_status(), Status::Differs(..))
    });
    e.click("Do not show differences in spaces and tabs");
    e.until("boşluk sayılmaz", |a| a.compare_status() == Status::Same);
    // Yazı hâlâ editöre gider.
    e.type_text("y");
    assert!(e.text().contains('y'));
}

#[test]
fn line_endings_are_reported_separately() {
    let f = files("bir\r\niki\r\n", "bir\niki\n");
    assert_eq!(compared(&mut begin(&f)), Status::OnlyEol);
}

#[test]
fn compares_with_a_chosen_file() {
    let f = files("1\n2", "1\n3");
    let mut e = start(&f.data, &[&f.a]);
    e.dialogs.push(Some(f.a.clone()));
    e.keys(Modifiers::COMMAND, Key::F7);
    e.h.run_steps(4);
    assert!(!e.app().is_comparing());
    e.dialogs.push(Some(f.b.clone()));
    e.keys(Modifiers::COMMAND, Key::F7);
    e.until("açılış", App::is_comparing);
    assert_eq!(compared(&mut e), Status::Differs(Some(0), 1));
    let docs = e
        .app()
        .ws
        .panes
        .iter()
        .map(|p| p.tabs[p.active].doc)
        .collect::<Vec<_>>();
    assert_eq!(docs, [id(e.app(), "a.txt"), id(e.app(), "b.txt")]);
}

#[test]
fn closing_a_side_ends_it() {
    let f = files("1\n2", "1\n3");
    let mut e = begin(&f);
    compared(&mut e);
    e.app().queue.push(Cmd::CloseTab);
    e.h.run_steps(6);
    assert!(e.app().compare.is_none());
    assert_eq!(e.app().ws.docs.len(), 1);
    let tab = e.app().ws.active_tab().unwrap().doc;
    assert_eq!(tab, id(e.app(), "b.txt"));
}

#[test]
fn switching_tabs_hides_and_restores_it() {
    let f = files("1\n2", "1\n3");
    let mut e = begin(&f);
    compared(&mut e);
    e.app().settings.word_wrap = true;
    e.app().queue.push(Cmd::New);
    e.h.run_steps(4);
    assert!(!e.app().is_comparing() && e.app().compare.is_some());
    e.app().queue.push(Cmd::CloseTab);
    e.h.run_steps(6);
    assert!(e.app().is_comparing());
    assert_eq!(compared(&mut e), Status::Differs(Some(0), 1));
}

#[test]
fn two_open_views_are_compared_directly() {
    let f = files("1\n2", "1\n3");
    let mut e = begin(&f);
    compared(&mut e);
    e.app().compare = None;
    e.keys(Modifiers::COMMAND, Key::F7);
    assert!(e.app().pick.is_none());
    compared(&mut e);
    // Bölme zaten açıktı; bitince de açık kalır.
    e.click("End comparison");
    assert_eq!(e.app().ws.panes.len(), 2);
}

#[test]
fn deleting_everything_stays_fast() {
    let many: String = (0..20_000).map(|i| format!("sol {i}\n")).collect();
    let f = files(&many, "tek satır");
    let mut e = begin(&f);
    compared(&mut e);
    e.keys(Modifiers::COMMAND, Key::A);
    let t = std::time::Instant::now();
    e.keys(Modifiers::NONE, Key::Delete);
    assert!(t.elapsed().as_millis() < 400, "{:?}", t.elapsed());
    e.until("yeni sonuç", App::compare_is_current);
}

#[test]
fn first_result_does_not_steal_the_caret() {
    let f = files("1\n2\n3", "x\n2\n3");
    let mut e = begin(&f);
    // Sonuç gelmeden önce kullanıcı imleci taşır.
    e.app().compare = None;
    e.h.step();
    let (a, b) = (id(e.app(), "a.txt"), id(e.app(), "b.txt"));
    let ctx = e.h.ctx.clone();
    e.app().start_compare(a, b);
    e.app().refresh_compare(&ctx);
    e.app()
        .ws
        .active_mut()
        .unwrap()
        .0
        .view
        .set_selections(vec![rp_text::Selection::caret(5)]);
    compared(&mut e);
    e.h.run_steps(3);
    assert_eq!(line(&mut e), 2);
}

#[test]
fn long_insertion_is_shown_from_its_start() {
    let body = |r: std::ops::Range<usize>| r.map(|i| format!("{i}\n")).collect::<String>();
    let new: String = (0..500).map(|i| format!("yeni {i}\n")).collect();
    let f = files(&body(0..100), &format!("{}{new}{}", body(0..50), body(50..100)));
    let mut e = begin(&f);
    compared(&mut e);
    e.h.run_steps(4);
    let a = e.app();
    let p = &a.ws.panes[1];
    let t = &p.tabs[p.active];
    let first = a.ws.docs[&t.doc]
        .buffer
        .snapshot()
        .line_of(t.view.visible_range().start);
    assert!((45..=50).contains(&first), "{first}");
}

#[test]
fn differences_on_the_same_caret_line_are_both_reached() {
    let f = files("a\nz", "a\nb\nz\nc");
    let mut e = begin(&f);
    assert_eq!(compared(&mut e), Status::Differs(Some(0), 2));
    for want in [1, 0, 1] {
        e.keys(F7.0, F7.1);
        assert_eq!(e.app().compare_status(), Status::Differs(Some(want), 2));
    }
    e.keys(Modifiers::SHIFT, Key::F7);
    assert_eq!(e.app().compare_status(), Status::Differs(Some(0), 2));
}

#[test]
fn ignored_spaces_are_not_called_line_endings() {
    let f = files("a b\r\n", "a   b\n");
    let mut e = begin(&f);
    e.app().compare_ignore_space = true;
    assert_eq!(compared(&mut e), Status::Same);
    let f = files("a\nb\nc\r\n", "a\nb\nc\n");
    assert_eq!(compared(&mut begin(&f)), Status::OnlyEol);
}

#[test]
fn an_untouched_empty_tab_is_not_compared() {
    let f = files("1", "2");
    let mut e = start(&f.data, &[]);
    e.keys(Modifiers::COMMAND, Key::F7);
    assert!(e.app().compare.is_none() && e.app().pick.is_none());
    assert_eq!(e.app().ws.docs.len(), 1);
}

#[test]
fn a_hidden_comparison_leaves_the_split_alone() {
    let f = files("1\n2", "1\n3");
    let mut e = begin(&f);
    compared(&mut e);
    for pane in [0, 1] {
        e.app().ws.focused = pane;
        e.app().ws.new_untitled();
        e.type_text("iş");
    }
    let b = id(e.app(), "b.txt");
    e.app().ws.remove_doc(b);
    e.h.run_steps(4);
    assert!(e.app().compare.is_none());
    assert_eq!(e.app().ws.panes.len(), 2);
}

/// Aynı dosya bağlantı klasöründen seçilirse zaten açık olan belgeyle sürer.
#[test]
fn a_file_open_under_another_path_is_still_compared() {
    let f = files("1\n2", "1\n3");
    let link = f.data.with_file_name("link");
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&link, f.a.parent().unwrap()])
            .output()
            .unwrap();
        assert!(made.status.success());
    }
    #[cfg(not(windows))]
    std::os::unix::fs::symlink(f.a.parent().unwrap(), &link).unwrap();
    let mut e = start(&f.data, &[&f.a, &f.b]);
    let a = id(e.app(), "a.txt");
    e.app().compare_with_file(a, link.join("b.txt"));
    e.until("yükleme", |x| {
        x.ws.docs.len() == 2 && x.ws.docs.values().all(|d| !d.loading)
    });
    assert_eq!(compared(&mut e), Status::Differs(Some(0), 1));
    // Dosyanın kendisi seçilirse karşılaştırma başlamaz.
    e.app().end_compare();
    e.app().compare_with_file(a, link.join("a.txt"));
    e.until("yükleme", |x| {
        x.ws.docs.len() == 2 && x.ws.docs.values().all(|d| !d.loading)
    });
    e.h.run_steps(3);
    assert!(e.app().compare.is_none());
    #[cfg(windows)]
    std::fs::remove_dir(&link).unwrap();
    #[cfg(not(windows))]
    std::fs::remove_file(&link).unwrap();
}

fn texts(e: &mut Env) -> [String; 2] {
    let a = e.app();
    ["a.txt", "b.txt"].map(|n| {
        let s = a.ws.docs[&id(a, n)].buffer.snapshot();
        String::from_utf8(s.read(0..s.len())).unwrap()
    })
}

const F9: Key = Key::F9;

#[test]
fn copies_the_difference_under_the_caret() {
    let (a, b) = ("1\n2\n3\n4\n5\n", "1\r\n2x\r\n3\r\nyeni\r\n4\r\n");
    let f = files(a, b);
    let mut e = begin(&f);
    assert_eq!(compared(&mut e), Status::Differs(Some(0), 3));
    // Hedefin satır sonları kullanılır; odak değişen tarafa geçer.
    e.keys(Modifiers::NONE, F9);
    assert_eq!(texts(&mut e)[1], "1\r\n2\r\n3\r\nyeni\r\n4\r\n");
    assert_eq!((e.app().ws.focused, line(&mut e)), (1, 1));
    assert_eq!(e.app().compare_status(), Status::Differs(None, 2));
    // İmleç farkta değilken bir şey değişmez.
    let before = texts(&mut e);
    e.keys(Modifiers::NONE, F9);
    assert_eq!(texts(&mut e), before);
    // Beklemeden sonraki fark: olmayan satırları aktarmak siler.
    e.keys(F7.0, F7.1);
    e.keys(Modifiers::NONE, F9);
    assert_eq!(texts(&mut e)[1], "1\r\n2\r\n3\r\n4\r\n");
    // Ters yön: sağda olmayan satır soldan da silinir.
    e.keys(F7.0, F7.1);
    e.keys(Modifiers::SHIFT, F9);
    assert_eq!(texts(&mut e)[0], "1\n2\n3\n4\n");
    assert_eq!(e.app().ws.focused, 0);
    e.until("güncel", App::compare_is_current);
    assert_eq!(e.app().compare_status(), Status::OnlyEol);
    // Geri alma aktarılan tarafta çalışır.
    e.keys(Modifiers::COMMAND, Key::Z);
    assert_eq!(texts(&mut e)[0], a);
    e.until("güncel", App::compare_is_current);
    assert!(matches!(e.app().compare_status(), Status::Differs(_, 1)));
}

#[test]
fn copies_selected_or_all_differences_in_one_step() {
    let (a, b) = ("1\n2\n3\n4\n5\n6\n7", "1x\n2\n3x\n4\n5x\n6\n7x");
    let f = files(a, b);
    let mut e = begin(&f);
    assert_eq!(compared(&mut e), Status::Differs(Some(0), 4));
    let sel = rp_text::Selection { anchor: 5, head: 9 };
    e.app().ws.active_mut().unwrap().0.view.set_selections(vec![sel]);
    e.keys(Modifiers::NONE, F9);
    assert_eq!(texts(&mut e)[1], "1x\n2\n3\n4\n5\n6\n7x");
    e.app().copy_diff(false, true);
    e.h.run_steps(2);
    assert_eq!(texts(&mut e)[0], "1x\n2\n3\n4\n5\n6\n7x");
    e.until("aynı", |x| {
        x.compare_status() == Status::Same && x.compare_is_current()
    });
    e.keys(Modifiers::COMMAND, Key::Z);
    assert_eq!(texts(&mut e)[0], a);
}

#[test]
fn the_bar_copies_the_difference() {
    let f = files("1\n2", "1\n3");
    let mut e = begin(&f);
    compared(&mut e);
    e.click("Right →");
    assert_eq!(texts(&mut e), ["1\n2", "1\n2"]);
}

/// Metin değişmiş, sonuç henüz gelmemişse eski satır numaralarıyla aktarılmaz.
#[test]
fn a_stale_result_is_not_copied() {
    let f = files("1\n2\n3", "1\nx\n3");
    let mut e = begin(&f);
    compared(&mut e);
    let (tab, doc) = e.app().ws.active_mut().unwrap();
    let new = rp_text::Edit {
        range: 0..0,
        insert: b"0\n".to_vec(),
    };
    tab.view
        .apply(&mut doc.buffer, &mut doc.hl, &[new], vec![], false)
        .unwrap();
    e.app().copy_diff(true, true);
    assert_eq!(texts(&mut e)[1], "1\nx\n3");
}

/// Silinen satır, altındaki satırın benzerini karşısından itmez.
#[test]
fn similar_lines_share_a_row() {
    let sql = "DECLARE @SQL NVARCHAR(4000), @IMLEC CURSOR";
    let f = files(
        &format!("BAS\nDECLARE @TARIH DATETIME\n{sql}\nSON"),
        &format!("BAS\n{sql};\nSON"),
    );
    let mut e = begin(&f);
    assert_eq!(compared(&mut e), Status::Differs(Some(0), 1));
    e.h.run_steps(3);
    let mut want = [rp_editor::DiffLayer::default(), rp_editor::DiffLayer::default()];
    want[0].mark(1..2, rp_editor::DiffKind::Removed);
    want[0].mark(2..3, rp_editor::DiffKind::Changed);
    want[1].gap(1, 1);
    want[1].mark(1..2, rp_editor::DiffKind::Changed);
    want[1].set_inner(vec![(1, sql.len()..sql.len() + 1)]);
    let shown = e.app().compare.as_ref().unwrap().shown.as_ref().unwrap();
    assert_eq!(shown.layers.each_ref().map(|l| &**l), want.each_ref());
}

/// Ölçüm: `cargo test --release -p rp-app large_compare -- --ignored --nocapture`
#[test]
#[ignore]
fn large_compare_blocking_time() {
    use std::time::{Duration, Instant};
    let line = |i: usize| {
        format!(
            "2026-12-22 10:00:00 INFO istek {i} kullanıcı={} süre=12ms\n",
            i % 977
        )
    };
    let a: String = (0..1_800_000).map(line).collect();
    // Her 20 satırda bir fark: 90 bin fark, yarısı değişen yarısı silinen satır.
    let b: String = (0..1_800_000)
        .filter(|i| i % 40 != 7)
        .map(|i| {
            if i % 40 == 27 {
                line(i).replace("12ms", "13ms")
            } else {
                line(i)
            }
        })
        .collect();
    let f = files(&a, &b);
    println!("{} MB", a.len() >> 20);
    let mut e = begin(&f);
    let run = |e: &mut Env, what: &str, ok: &mut dyn FnMut(&App) -> bool| {
        let (start, mut worst) = (Instant::now(), Duration::ZERO);
        loop {
            let t = Instant::now();
            e.h.step();
            worst = worst.max(t.elapsed());
            if ok(e.h.state()) {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(40), "{what}");
        }
        println!("{what}: en uzun kare {worst:?}, toplam {:?}", start.elapsed());
    };
    run(&mut e, "ilk karşılaştırma", &mut |a| {
        a.compare_status() != Status::Working
    });
    println!("{:?}", e.app().compare_status());
    let mut n = 0;
    run(&mut e, "30 kare", &mut |_| {
        n += 1;
        n > 30
    });
    let s = Instant::now();
    e.keys(Modifiers::NONE, F9);
    println!("tek fark aktarma: {:?}", s.elapsed());
    let s = Instant::now();
    e.app().copy_diff(true, true);
    println!("tüm farkları aktarma: {:?}", s.elapsed());
    run(&mut e, "aktarma sonrası", &mut |a| {
        a.compare_status() == Status::Same && a.compare_is_current()
    });
    e.h.event(egui::Event::Text("x".into()));
    e.h.step();
    run(
        &mut e,
        "yazma ve yeniden karşılaştırma",
        &mut App::compare_is_current,
    );
    e.h.key_press_modifiers(Modifiers::NONE, Key::Enter);
    let mut n = 0;
    run(&mut e, "yeni satır, 30 kare", &mut |_| {
        n += 1;
        n > 30
    });
}
