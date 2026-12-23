//! Son incelemede bulunan hataların tekrarı.
use super::regress::{Dir, dir};
use super::ui::{batch, key};
use super::{Env, start};
use crate::commands::Cmd;
use crate::lifecycle::Quit;
use egui::{Event, Key, Modifiers};
use rp_ops::Op;
use rp_text::Selection;
use std::fs;

const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::COMMAND;

fn text(s: &str) -> Event {
    Event::Text(s.into())
}

fn no_session(d: &Dir) {
    fs::create_dir_all(&d.data).unwrap();
    fs::write(
        d.data.join("settings.toml"),
        "language = \"english\"\nrestore_session = false\n",
    )
    .unwrap();
}

#[cfg(windows)]
#[test]
fn f1_locked_backup_survives_quit_without_session() {
    use std::os::windows::fs::OpenOptionsExt;
    let d = dir("");
    let mut e = start(&d.data, &[]);
    e.type_text("önemli");
    e.backup();
    let id = e.app().ws.active_id().unwrap();
    let name = e.app().ws.docs[&id].backup.clone().unwrap().file;
    drop(e);
    no_session(&d);
    let file = d.data.join("backup").join("slot-0").join(name);
    let lock = fs::File::options().read(true).share_mode(0).open(&file).unwrap();
    let mut e = start(&d.data, &[]);
    assert_eq!(e.text(), "");
    drop(lock);
    e.request_close();
    e.until("çıkış", |a| a.quit == Quit::Done);
    drop(e);
    assert!(file.exists());
    assert_eq!(start(&d.data, &[]).text(), "önemli");
}

#[test]
fn f2_file_sent_to_a_closing_window_is_refused() {
    use crate::instance::{Server, Start, start as launch};
    let d = dir("bir");
    no_session(&d);
    let server = Server::bind(&d.data).unwrap();
    let mut e = super::start_with(&d.data, &[], Some(server), false);
    let send = || {
        let (data, file) = (d.data.clone(), d.file.clone());
        std::thread::spawn(move || {
            let args = crate::cli::parse([file.into()], std::path::Path::new(""));
            matches!(launch(&data, &args.targets, false), Start::Forwarded)
        })
    };
    let wait = std::time::Duration::from_millis(300);
    // Çıkış sorusu açık.
    e.type_text("x");
    e.request_close();
    assert_eq!(e.app().quit, Quit::Pending);
    let second = send();
    std::thread::sleep(wait);
    e.h.run_steps(3);
    assert!(!second.join().unwrap());
    assert_eq!(e.app().ws.docs.len(), 1);
    e.click("Cancel");
    // İstek, kapatma ile aynı karede.
    e.keys(CTRL, Key::Z);
    let second = send();
    std::thread::sleep(wait);
    e.request_close();
    assert!(!second.join().unwrap());
    assert_eq!(e.app().quit, Quit::Done);
}

/// Konumdaki satırın içeriği.
fn line_at(e: &mut Env, p: usize) -> String {
    let s = e.app().ws.active_doc().unwrap().buffer.snapshot();
    let bytes = s.read(s.line_range(s.line_of(p)).unwrap());
    String::from_utf8(bytes).unwrap().trim_end().to_owned()
}

/// `line` satırındaki yer imi ile diğer bölmedeki imlecin (satırda 2. sütun) işlemden, geri almadan
/// ve yinelemeden sonraki satır içerikleri ve sütunları.
fn track(content: &str, op: Op, line: usize) -> Vec<(String, String, usize)> {
    let direct = track_with(content, op, line, usize::MAX);
    assert_eq!(track_with(content, op, line, 0), direct, "arka plan {op:?}");
    direct
}

fn track_with(content: &str, op: Op, line: usize, inline: usize) -> Vec<(String, String, usize)> {
    let d = dir(content);
    let mut e = start(&d.data, &[&d.file]);
    e.app().remap_inline = inline;
    e.app().queue.push(Cmd::Split);
    e.h.run_steps(3);
    let s = e.app().ws.active_doc().unwrap().buffer.snapshot();
    let at = s.line_start(line).unwrap();
    let col = 2.min(s.line_range(line).unwrap().len());
    let other = &mut e.app().ws.panes[0].tabs[0].view;
    other.set_bookmarks(vec![at]);
    other.set_selections(vec![Selection::caret(at + col)]);
    if op == Op::JoinLines {
        let (tab, _) = e.app().ws.active_mut().unwrap();
        tab.view.set_selections(vec![Selection {
            anchor: 0,
            head: s.len(),
        }]);
    }
    let ctx = e.h.ctx.clone();
    let frame = eframe::Frame::_new_kittest();
    let before = e.text();
    let mut out = vec![];
    for cmd in [
        Cmd::Op(op),
        Cmd::Edit(rp_editor::Command::Undo),
        Cmd::Edit(rp_editor::Command::Redo),
    ] {
        e.app().run(cmd, &ctx, &frame);
        e.until("işlem", |a| !a.op_running && a.relocations.is_empty());
        let view = &e.app().ws.panes[0].tabs[0].view;
        let (mark, caret) = (view.bookmarks()[0], view.primary().head);
        let s = e.app().ws.active_doc().unwrap().buffer.snapshot();
        let start = s.line_start(s.line_of(caret)).unwrap();
        // Birleştirilmiş tek satırda içerik imleçten başlar.
        let row = if op == Op::JoinLines {
            String::from_utf8(s.read(caret - 2..(caret + 6).min(s.len()))).unwrap()
        } else {
            line_at(&mut e, caret)
        };
        let marked = if op == Op::JoinLines {
            String::new()
        } else {
            line_at(&mut e, mark)
        };
        out.push((marked, row, if op == Op::JoinLines { 2 } else { caret - start }));
    }
    assert_ne!(e.text(), before);
    out
}

#[test]
fn f3_positions_follow_their_line_when_lines_move() {
    let same = |v: &str, col| (v.to_owned(), v.to_owned(), col);
    for n in [1_000, 25_000] {
        let numbered = |f: fn(usize) -> String| (0..n).map(f).collect::<String>();
        let mid = n * 3 / 5;
        let name = format!("s{mid:06}");
        let kept = vec![same(&name, 2); 3];
        // Silinen satırdaki konum sıradaki kalan satırın başına gider. Geri alınca yer imi o satırda,
        // imleç eklenen satırın başında kalır.
        let next = format!("s{:06}", mid + 1);
        let gone = |back: &str| vec![same(&next, 0), (next.clone(), back.to_owned(), 0), same(&next, 0)];

        let empty = numbered(|i| format!("s{i:06}\r\n\r\n"));
        assert_eq!(track(&empty, Op::RemoveEmptyLines, 2 * mid), kept, "{n}");
        assert_eq!(track(&empty, Op::RemoveEmptyLines, 2 * mid + 1), gone(""), "{n}");
        let twice = numbered(|i| format!("s{i:06}\ns{i:06}\n"));
        assert_eq!(track(&twice, Op::RemoveDuplicateLines, 2 * mid), kept, "{n}");
        assert_eq!(
            track(&twice, Op::RemoveDuplicateLines, 2 * mid + 1),
            gone(&name),
            "{n}"
        );
        // Tekrarlar uzakta: sondaki yarı silinir.
        let far = numbered(|i| format!("s{i:06}\n")) + &numbered(|i| format!("s{i:06}\nk{i:06}\n"));
        let k = format!("k{mid:06}");
        assert_eq!(
            track(&far, Op::RemoveDuplicateLines, n + 2 * mid + 1),
            vec![same(&k, 2); 3],
            "{n}"
        );

        let mixed = numbered(|i| format!("s{:06}\n", i * 7919 % 100_003));
        let name = format!("s{:06}", mid * 7919 % 100_003);
        for op in [Op::SortAscending, Op::SortDescending, Op::ReverseLines] {
            assert_eq!(track(&mixed, op, mid), vec![same(&name, 2); 3], "{n} {op:?}");
        }
        let joined = track(&numbered(|i| format!("  s{i:06}\n")), Op::JoinLines, mid);
        assert!(
            joined.iter().all(|j| j.1.contains(&format!("s{:05}", mid / 10))),
            "{n} {joined:?}"
        );
    }
}

fn typed(s: &str) -> Vec<Event> {
    let k = Key::from_name(&s.to_uppercase()).unwrap();
    vec![key(k, NONE), text(s)]
}

#[test]
fn f4_focus_keys_split_the_batch() {
    let d = dir("a\nb\nc\nd\ne\n");
    let mut e = start(&d.data, &[&d.file]);
    let original = e.text();
    e.keys(CTRL, Key::F);
    // Çubuktaki harf ve Esc; sonrası belgeye yazılır.
    let mut keys = typed("q");
    keys.push(key(Key::Escape, NONE));
    batch(&mut e, keys.clone());
    assert_eq!(e.text(), original);
    assert_eq!(e.app().find.query.pattern, "q");
    assert!(!e.app().find.open);
    e.keys(CTRL, Key::F);
    keys.extend(typed("z"));
    batch(&mut e, keys);
    assert_eq!(e.text(), format!("z{original}"));
    e.keys(CTRL, Key::Z);

    let (m, k) = super::goto_line();
    let mut keys = vec![key(k, m)];
    keys.extend(typed("4"));
    keys.push(key(Key::Enter, NONE));
    keys.extend(typed("x"));
    batch(&mut e, keys);
    assert!(e.app().goto_input.is_none());
    assert_eq!(e.text(), "a\nb\nc\nxd\ne\n");
    // Editörde Enter ve Sekme yazıdır.
    let mut keys = typed("m");
    keys.push(key(Key::Enter, NONE));
    keys.push(key(Key::Tab, NONE));
    keys.extend(typed("n"));
    batch(&mut e, keys);
    assert!(e.text().starts_with("a\nb\nc\nxm\n") && e.text().contains("nd\n"));
    // Değiştir alanına Sekme ile geçilir.
    let (m, k) = super::replace();
    e.keys(m, k);
    e.app().find.query.pattern.clear();
    let mut keys = typed("u");
    keys.push(key(Key::Tab, NONE));
    let before = e.text();
    batch(&mut e, keys);
    assert_eq!(e.app().find.query.pattern, "u");
    assert_eq!(e.text(), before);
}

#[cfg(not(target_os = "macos"))]
#[test]
fn f4_menu_letters_split_the_batch() {
    let d = dir("");
    let mut e = start(&d.data, &[&d.file]);
    let mut keys = vec![key(Key::F, Modifiers::ALT), text("f"), key(Key::Enter, NONE)];
    keys.extend(typed("x"));
    batch(&mut e, keys);
    assert_eq!(e.app().ws.docs.len(), 2, "Yeni");
    assert_eq!(e.text(), "x");
}

#[test]
fn f5_text_after_a_shortcut_survives_close() {
    let d = dir("");
    let mut e = start(&d.data, &[]);
    // Yazılacak yeni bir şey yokken çıkış aynı karede tamamlanabilir.
    e.type_text("so");
    e.backup();
    e.h.input_mut().events.extend([key(Key::Y, CTRL), text("n")]);
    e.request_close();
    e.until("çıkış", |a| a.quit == Quit::Done);
    drop(e);
    assert_eq!(start(&d.data, &[]).text(), "son");
}

/// Sıralanan belgede yer imi ve diğer bölmenin imleci "s0700" satırında, taşıma sürüyor.
fn sorting(d: &Dir) -> Env {
    let mut e = start(&d.data, &[&d.file]);
    e.app().remap_inline = 0;
    e.app().queue.push(Cmd::Split);
    e.h.run_steps(3);
    let s = e.app().ws.active_doc().unwrap().buffer.snapshot();
    let at = s.line_start(300).unwrap();
    let view = &mut e.app().ws.panes[0].tabs[0].view;
    view.set_bookmarks(vec![at]);
    view.set_selections(vec![Selection::caret(at + 2)]);
    run(&mut e, Cmd::Op(Op::ReverseLines));
    assert!(!e.app().relocations.is_empty());
    assert!(e.app().ws.panes[0].tabs[0].view.bookmarks().is_empty());
    e
}

fn run(e: &mut Env, cmd: Cmd) {
    let ctx = e.h.ctx.clone();
    e.app().run(cmd, &ctx, &eframe::Frame::_new_kittest());
}

fn reversible() -> Dir {
    // 0. satır "s1000", 300. satır "s0700".
    dir(&(1..=1000).rev().map(|i| format!("s{i:04}\n")).collect::<String>())
}

/// Taşıma bitince yer imlerinin ve diğer bölmedeki imlecin satırları.
fn landed(e: &mut Env) -> (Vec<String>, String) {
    e.until("taşıma", |a| a.relocations.is_empty());
    let view = &e.app().ws.panes[0].tabs[0].view;
    let (marks, caret) = (view.bookmarks().to_vec(), view.primary().head);
    (
        marks.into_iter().map(|p| line_at(e, p)).collect(),
        line_at(e, caret),
    )
}

#[test]
fn edits_during_relocation_are_followed() {
    let d = reversible();
    let here = || (vec!["s0700".to_owned()], "s0700".to_owned());
    // Belgenin başına yazmak konumları kaydırır.
    let mut e = sorting(&d);
    e.app()
        .ws
        .active_mut()
        .unwrap()
        .0
        .view
        .set_selections(vec![Selection::caret(0)]);
    e.app().paste_text("yeni\nsatırlar\n");
    assert!(!e.app().relocations.is_empty());
    assert_eq!(landed(&mut e), here());
    drop(e);
    // İş sürerken geri alma ve yineleme.
    let mut e = sorting(&d);
    run(&mut e, Cmd::Edit(rp_editor::Command::Undo));
    assert_eq!(landed(&mut e), here());
    drop(e);
    let mut e = sorting(&d);
    run(&mut e, Cmd::Edit(rp_editor::Command::Undo));
    run(&mut e, Cmd::Edit(rp_editor::Command::Redo));
    assert_eq!(landed(&mut e), here());
}

#[test]
fn relocation_respects_the_user() {
    let d = reversible();
    // Diğer bölmede imleci taşıyan ve yer imi koyan kullanıcının seçimi kalır.
    let mut e = sorting(&d);
    let s = e.app().ws.active_doc().unwrap().buffer.snapshot();
    let at = s.line_start(9).unwrap();
    let view = &mut e.app().ws.panes[0].tabs[0].view;
    view.set_selections(vec![Selection::caret(at)]);
    view.set_bookmarks(vec![at]);
    assert_eq!(
        landed(&mut e),
        (vec!["s0010".into(), "s0700".into()], "s0010".into())
    );
    drop(e);
    // Silinen yer imleri geri gelmez.
    let mut e = sorting(&d);
    e.app().ws.focused = 0;
    run(&mut e, Cmd::Edit(rp_editor::Command::ClearBookmarks));
    assert_eq!(landed(&mut e).0, Vec::<String>::new());
}

#[test]
fn closing_waits_for_relocation() {
    let d = reversible();
    let mut e = sorting(&d);
    assert!(!e.app().is_settled());
    landed(&mut e);
    assert!(e.app().is_settled());
    drop(e);
    let mut e = sorting(&d);
    e.request_close();
    e.until("çıkış", |a| a.quit == Quit::Done);
    drop(e);
    let mut e = start(&d.data, &[]);
    e.until("geri yükleme", |a| a.ws.docs.values().all(|d| !d.loading));
    e.h.run_steps(3);
    assert_eq!(landed(&mut e).0, ["s0700"]);
}

/// Yaklaşık 110 MB'ta sıralamanın arayüzü tuttuğu süreler: `--release -- --ignored --nocapture`.
#[test]
#[ignore = "ölçüm"]
fn sort_blocking_time() {
    let n = 2_000_000usize;
    let text: String = (0..n)
        .map(|i| format!("satır {:08} {}\n", i * 7919 % 100_000_007, "x".repeat(38)))
        .collect();
    println!("{} MB", text.len() / 1_000_000);
    for (name, inline) in [("önce", usize::MAX), ("sonra", 1024 * 1024)] {
        let d = dir(&text);
        let mut e = start(&d.data, &[&d.file]);
        e.until("indeks", |a| {
            a.ws.active_doc().unwrap().buffer.snapshot().index_ready()
        });
        e.app().remap_inline = inline;
        let s = e.app().ws.active_doc().unwrap().buffer.snapshot();
        let at = s.line_start(n / 2).unwrap();
        let name_at = line_at(&mut e, at);
        e.app().ws.active_mut().unwrap().0.view.set_bookmarks(vec![at]);
        for cmd in [
            Cmd::Op(Op::SortAscending),
            Cmd::Edit(rp_editor::Command::Undo),
            Cmd::Edit(rp_editor::Command::Redo),
        ] {
            let all = std::time::Instant::now();
            let mut worst = std::time::Duration::ZERO;
            let t = std::time::Instant::now();
            run(&mut e, cmd);
            worst = worst.max(t.elapsed());
            while e.app().op_running || !e.app().relocations.is_empty() {
                let t = std::time::Instant::now();
                e.h.step();
                worst = worst.max(t.elapsed());
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            println!(
                "{name} {cmd:?}: en uzun kare {worst:?}, toplam {:?}",
                all.elapsed()
            );
            let mark = e.app().ws.active_tab().unwrap().view.bookmarks()[0];
            assert_eq!(line_at(&mut e, mark), name_at);
        }
    }
}
