//! İkinci incelemede bulunan arayüz hatalarının tekrarı.
use super::regress::dir;
use super::{Env, start};
use crate::app::App;
use crate::commands::Cmd;
use egui::{Event, Key, Modifiers};
use rp_ops::Op;
use rp_text::Selection;
use std::ops::Range;

const CTRL: Modifiers = Modifiers::COMMAND;

pub fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn text(s: &str) -> Event {
    Event::Text(s.into())
}

/// Olayları tek karede verir.
pub fn batch(e: &mut Env, events: Vec<Event>) {
    e.h.input_mut().events.extend(events);
    e.h.run_steps(8);
}

fn sel(a: &App) -> Range<usize> {
    a.ws.active_tab().unwrap().view.primary().range()
}

fn select(e: &mut Env, r: Range<usize>) {
    let (tab, _) = e.app().ws.active_mut().unwrap();
    tab.view.set_selections(vec![Selection {
        anchor: r.start,
        head: r.end,
    }]);
    e.h.run_steps(1);
}

#[test]
fn u2_selection_scope_does_not_leak() {
    let d = dir("aa aa");
    let mut e = start(&d.data, &[&d.file]);
    e.app().find.open = true;
    e.app().find.query.pattern = "a".into();
    select(&mut e, 0..2);
    e.app().toggle_find_in_selection();
    e.h.run_steps(2);
    let scoped = |e: &mut Env| {
        let k = e.app().ws.active_doc().unwrap().key();
        (e.app().find.bounds.clone(), e.app().find.bounds_for(k))
    };
    assert_eq!(scoped(&mut e), (Some(0..2), Some(0..2)));
    // Diskten yeniden yüklenen içerikte eski aralığın anlamı yoktur.
    std::fs::write(&d.file, "bambaşka a").unwrap();
    let id = e.app().ws.active_id().unwrap();
    e.app().reload(id, None);
    e.until("yükleme", |a| !a.ws.active_doc().unwrap().loading);
    assert_eq!(scoped(&mut e), (None, None));

    select(&mut e, 0..2);
    e.app().toggle_find_in_selection();
    e.app().queue.push(Cmd::New);
    e.h.run_steps(4);
    assert_eq!(scoped(&mut e), (None, None));
}

#[test]
fn u3_events_around_shortcuts_keep_their_order() {
    let d = dir("");
    let mut e = start(&d.data, &[&d.file]);
    batch(&mut e, vec![text("one"), key(Key::N, CTRL), text("two")]);
    assert_eq!(e.text(), "two");
    e.keys(CTRL, Key::Tab);
    assert_eq!(e.text(), "one");
    // Kaydetme, kendinden önce yazılanı içerir; sonrakini içermez.
    batch(
        &mut e,
        vec![text("A"), text("B"), key(Key::S, CTRL), text("C"), text("D")],
    );
    e.until("kayıt", |a| a.ws.active_doc().unwrap().saving.is_none());
    assert_eq!(std::fs::read_to_string(&d.file).unwrap(), "oneAB");
    assert_eq!(e.text(), "oneABCD");
    // Yapıştırma ve art arda kısayollar.
    batch(
        &mut e,
        vec![
            Event::Paste("P".into()),
            key(Key::D, CTRL),
            key(Key::D, CTRL),
            text("!"),
            key(Key::Z, CTRL),
            key(Key::Z, CTRL),
        ],
    );
    assert_eq!(e.text(), "oneABCDP\r\noneABCDP");
}

#[test]
fn u3_text_before_close_is_backed_up() {
    let d = dir("");
    let mut e = start(&d.data, &[]);
    e.h.input_mut().events.push(text("son"));
    e.request_close();
    e.until("çıkış", |a| a.quit == crate::lifecycle::Quit::Done);
    drop(e);
    assert_eq!(start(&d.data, &[]).text(), "son");
}

#[test]
fn u4_go_to_uses_visual_columns() {
    // Sekme 4 sütun, ş 2 bayt.
    let d = dir("ilk\n\tşş x\n");
    let mut e = start(&d.data, &[&d.file]);
    for col in [1, 5, 6, 7, 8, 9] {
        assert!(e.app().go_to_line(&format!("2:{col}")));
        e.h.run_steps(2);
        let (tab, doc) = e.app().ws.active_mut().unwrap();
        let at = tab.view.caret_position(&doc.buffer, 4);
        assert_eq!(at, (1, col - 1));
    }
    // Satırdan uzun sütun satır sonunda kalır; sekmenin ortası sekmenin başıdır.
    for (input, caret) in [("2:99", 4 + 1 + 4 + 2), ("2:3", 4)] {
        assert!(e.app().go_to_line(input));
        e.h.run_steps(2);
        assert_eq!(sel(e.app()), caret..caret);
    }
    let goto = crate::app::target_goto(Some(2), Some(6));
    let file = d.file.clone();
    e.app().open_target(file, goto);
    e.h.run_steps(2);
    assert_eq!(sel(e.app()), 7..7);
}

#[test]
fn u5_long_line_operations_run_in_background() {
    let d = dir(&"x".repeat(3 * 1024 * 1024));
    let mut e = start(&d.data, &[&d.file]);
    let ctx = e.h.ctx.clone();
    let frame = eframe::Frame::_new_kittest();
    for op in [Op::DuplicateLines, Op::JoinLines, Op::DeleteLines] {
        e.app().run(Cmd::Op(op), &ctx, &frame);
        assert!(e.app().op_running, "{op:?}");
        e.until("iş", |a| !a.op_running);
    }
}

/// Bölünmüş görünümde, iki eşleşme arasındaki satıra yer imi ve diğer bölmeye imleç koyar.
fn marked(e: &mut Env, line: usize) -> usize {
    e.app().queue.push(Cmd::Split);
    e.h.run_steps(3);
    let s = e.app().ws.active_doc().unwrap().buffer.snapshot();
    let at = s.line_start(line).unwrap();
    for p in 0..2 {
        e.app().ws.panes[p].tabs[0].view.set_bookmarks(vec![at]);
    }
    e.app().ws.panes[0].tabs[0]
        .view
        .set_selections(vec![Selection::caret(at + 1)]);
    select(e, at + 2..at + 2);
    at
}

/// Yer imlerinin ve diğer bölmedeki imlecin satırları.
fn lines(e: &mut Env) -> Vec<usize> {
    let a = e.app();
    let s = a.ws.active_doc().unwrap().buffer.snapshot();
    let views = a.ws.panes.iter().map(|p| &p.tabs[0].view);
    let mut out: Vec<usize> = views
        .flat_map(|v| {
            assert_eq!(v.bookmarks().len(), 1);
            assert_eq!(s.line_start(s.line_of(v.bookmarks()[0])), Some(v.bookmarks()[0]));
            v.bookmarks().to_vec()
        })
        .collect();
    out.push(a.ws.panes[0].tabs[0].view.primary().head);
    out.into_iter().map(|p| s.line_of(p)).collect()
}

#[test]
fn huge_replace_keeps_count_caret_and_bookmarks() {
    const N: usize = 25_000;
    let d = dir(&"xx foo\nara\n".repeat(N));
    let mut e = start(&d.data, &[&d.file]);
    // (değiştirme, satır başına eklenen satır sayısı)
    for (with, extra) in [("ba", 0), (r"b\na", 1)] {
        let line = N + 1;
        marked(&mut e, line);
        let a = e.app();
        a.toasts.0.clear();
        a.find.query.pattern = "foo".into();
        a.find.query.regex = true;
        a.find.replacement = with.into();
        a.replace_all();
        e.until("değiştirme", |a| !a.toasts.0.is_empty());
        assert_eq!(e.app().toasts.0[0].text.replace([',', '.', ' '], "").len(), {
            "25000 replaced".replace(' ', "").len()
        });
        assert!(e.app().toasts.0[0].text.contains("25"));
        let moved = line + extra * (line / 2 + 1);
        assert_eq!(lines(&mut e), [moved; 3]);
        let s = e.app().ws.active_doc().unwrap().buffer.snapshot();
        let caret = sel(e.app()).start;
        assert_eq!(caret, s.line_start(moved).unwrap() + 2);
        e.keys(CTRL, Key::Z);
        assert_eq!(lines(&mut e), [line; 3]);
        e.keys(CTRL, Key::Y);
        assert_eq!(lines(&mut e), [moved; 3]);
        e.keys(CTRL, Key::Z);
        // İki yer imi listesi yeniden kurulmadan önce bölme kapatılır.
        e.app().queue.push(Cmd::Split);
        e.h.run_steps(3);
    }
}

#[test]
fn huge_operations_keep_bookmarks() {
    let d = dir(&"\tab  \r\n".repeat(25_000));
    let mut e = start(&d.data, &[&d.file]);
    marked(&mut e, 12_345);
    let ctx = e.h.ctx.clone();
    let frame = eframe::Frame::_new_kittest();
    for cmd in [
        Cmd::Op(Op::Indent),
        Cmd::Op(Op::Outdent),
        Cmd::Op(Op::TrimTrailing),
        Cmd::Op(Op::Upper),
        Cmd::Eol(rp_text::Eol::Lf),
    ] {
        let before = lines(&mut e);
        if matches!(cmd, Cmd::Op(Op::Indent | Op::Outdent | Op::Upper)) {
            let len = e.app().ws.active_doc().unwrap().buffer.snapshot().len();
            select(&mut e, 0..len);
        }
        let text = e.text();
        e.app().run(cmd, &ctx, &frame);
        e.until("işlem", |a| !a.op_running);
        assert_ne!(e.text(), text, "{cmd:?}");
        assert_eq!(lines(&mut e), before, "{cmd:?}");
        e.keys(CTRL, Key::Z);
        assert_eq!(e.text(), text);
        assert_eq!(lines(&mut e), before, "geri al {cmd:?}");
        e.keys(CTRL, Key::Y);
        assert_eq!(lines(&mut e), before, "yinele {cmd:?}");
    }
}

#[test]
fn u7_incremental_search_starts_at_the_caret() {
    let d = dir("ab ab ab ab");
    let mut e = start(&d.data, &[&d.file]);
    e.keys(CTRL, Key::F);
    e.type_text("a");
    e.until("ilk", |a| sel(a) == (0..1));
    e.type_text("b");
    e.until("aynı yerden", |a| sel(a) == (0..2));
    // İmleç taşındı: arama artık oradan başlar.
    select(&mut e, 4..4);
    e.app().jump_incremental();
    e.until("yeni yerden", |a| sel(a) == (6..8));
    // Başka sekmede o sekmenin imlecinden.
    e.app().queue.push(Cmd::New);
    e.h.run_steps(3);
    e.type_text("ab ab ab");
    select(&mut e, 0..0);
    e.app().jump_incremental();
    e.until("diğer sekme", |a| sel(a) == (0..2));
}

#[test]
fn u8_about_blocks_shortcuts() {
    let d = dir("");
    let mut e = start(&d.data, &[]);
    e.app().queue.push(Cmd::About);
    e.h.run_steps(3);
    assert!(e.app().has_modal());
    e.keys(CTRL, Key::N);
    assert_eq!(e.app().ws.docs.len(), 1);
    e.keys(Modifiers::NONE, Key::Escape);
    assert!(!e.app().has_modal());
}

#[test]
fn u9_errors_follow_the_language() {
    use crate::i18n::Lang;
    use crate::jobs::Fault;
    let e = || Fault::File(rp_text::FileError::Changed);
    assert_ne!(e().text(Lang::Tr), e().text(Lang::En));
    assert_ne!(Fault::Panic.text(Lang::Tr), Fault::Panic.text(Lang::En));
    let d = dir("{");
    let mut env = start(&d.data, &[&d.file]);
    env.app().queue.push(Cmd::Op(Op::JsonFormat));
    env.until("hata", |a| !a.toasts.0.is_empty());
    let t = env.app().toasts.0[0].text.clone();
    assert!(t.to_lowercase().starts_with("invalid json"), "{t}");
}
