use super::start;
use crate::commands::Cmd;
use egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use rp_editor::Command;
use rp_ops::Op;

const CTRL: Modifiers = Modifiers::COMMAND;
const CTRL_SHIFT: Modifiers = Modifiers {
    shift: true,
    ..Modifiers::COMMAND
};

#[test]
fn renders_and_typing_reaches_editor() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = start(dir.path(), &[]);
    for label in [
        "File", "Edit", "Search", "View", "Format", "Tools", "New 1", "CRLF", "UTF-8",
    ] {
        assert!(e.h.query_by_label(label).is_some(), "{label}");
    }
    e.type_text("şğıİ");
    assert_eq!(e.text(), "şğıİ");
    assert!(e.dirty());
    e.keys(CTRL, Key::N);
    assert_eq!(e.app().ws.docs.len(), 2);
    e.keys(CTRL, Key::Tab);
    assert_eq!(e.text(), "şğıİ");
    e.keys(CTRL, Key::Tab);
    assert_eq!(e.text(), "");
}

#[test]
fn undo_runs_once_and_line_shortcuts_work() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = start(dir.path(), &[]);
    e.type_text("a");
    e.keys(CTRL, Key::D);
    assert_eq!(e.text(), "a\r\na");
    e.keys(CTRL, Key::D);
    assert_eq!(e.text(), "a\r\na\r\na");
    e.keys(CTRL, Key::Z);
    assert_eq!(e.text(), "a\r\na");
    e.keys(CTRL, Key::Y);
    assert_eq!(e.text(), "a\r\na\r\na");
    e.keys(CTRL, Key::Z);
    e.keys(CTRL_SHIFT, Key::Z);
    assert_eq!(e.text(), "a\r\na\r\na");
    e.keys(CTRL, Key::L);
    assert_eq!(e.text(), "a\r\na");
    e.keys(CTRL, Key::A);
    e.keys(CTRL_SHIFT, Key::U);
    assert_eq!(e.text(), "A\r\nA");
}

#[test]
fn text_field_keeps_editing_keys() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = start(dir.path(), &[]);
    e.type_text("x");
    e.keys(CTRL, Key::F);
    e.type_text("abc");
    assert_eq!(e.app().find.query.pattern, "abc");
    e.keys(CTRL, Key::D);
    e.keys(CTRL, Key::Z);
    assert_eq!(e.text(), "x");
    e.keys(Modifiers::NONE, Key::Escape);
    assert!(!e.app().find.open);
    e.type_text("y");
    assert_eq!(e.text(), "xy");
}

#[test]
fn find_next_wraps_and_replace_all() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = start(dir.path(), &[]);
    e.type_text("foo bar foo");
    e.keys(CTRL, Key::F);
    e.type_text("foo");
    e.until("tarama", |a| {
        a.find.results.as_ref().is_some_and(|r| r.done && r.total == 2)
    });
    let sel = |a: &crate::app::App| a.ws.active_tab().unwrap().view.primary().range();
    e.until("yazarken arama", |a| sel(a) == (0..3));
    for expected in [8..11, 0..3, 8..11] {
        e.keys(Modifiers::NONE, Key::F3);
        e.until("atlama", |a| sel(a) == expected);
    }
    assert_eq!(e.app().ws.active_tab().unwrap().view.matches.len(), 2);
    e.keys(Modifiers::SHIFT, Key::F3);
    e.until("geri", |a| sel(a) == (0..3));
    e.app().find.replacement = "é".into();
    e.app().replace_all();
    e.until("değiştirme", |a| {
        a.ws.active_doc().unwrap().buffer.can_undo() && !a.toasts.0.is_empty()
    });
    assert_eq!(e.text(), "é bar é");
}

#[test]
fn empty_match_steps_forward() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = start(dir.path(), &[]);
    e.type_text("a\nb\nc");
    let a = e.app();
    a.find.query.pattern = "^".into();
    a.find.query.regex = true;
    let text = e.text();
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    for forward in [true, false] {
        let mut seen = vec![];
        for _ in 0..starts.len() {
            let before = e.app().ws.active_tab().unwrap().view.primary();
            e.app().jump(forward);
            e.until("satır başı", |a| {
                a.ws.active_tab().unwrap().view.primary() != before
            });
            seen.push(e.app().ws.active_tab().unwrap().view.primary().head);
        }
        seen.sort();
        assert_eq!(seen, starts);
    }
}

#[test]
fn palette_runs_command() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = start(dir.path(), &[]);
    e.keys(CTRL_SHIFT, Key::P);
    e.type_text("word wrap");
    e.keys(Modifiers::NONE, Key::Enter);
    assert!(e.app().pick.is_none());
    assert!(e.app().settings.word_wrap);
    // Türkçe adıyla da bulunur; ayar diske yazılmıştır.
    e.keys(CTRL_SHIFT, Key::P);
    e.type_text("sozcuk kaydirma");
    e.keys(Modifiers::NONE, Key::Enter);
    assert!(!e.app().settings.word_wrap);
    let saved = std::fs::read_to_string(dir.path().join("settings.toml")).unwrap();
    assert!(saved.contains("word_wrap = false"));
}

#[test]
fn every_picker_and_window_opens() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = start(dir.path(), &[]);
    let ctx = e.h.ctx.clone();
    for cmd in [
        Cmd::PickLanguage,
        Cmd::ConvertEncoding,
        Cmd::GoToLine,
        Cmd::Settings,
        Cmd::About,
        Cmd::FindInFolder,
        Cmd::Replace,
        Cmd::Sidebar,
        Cmd::Minimap,
        Cmd::Whitespace,
    ] {
        e.app().queue.push(cmd);
        e.h.run_steps(4);
        e.keys(Modifiers::NONE, Key::Escape);
        assert!(!e.app().has_modal(), "{cmd:?}");
    }
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        ctx.set_theme(theme);
        e.h.run_steps(2);
    }
}

#[test]
fn split_view_shares_edits_and_undo() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = start(dir.path(), &[]);
    e.type_text("one two");
    e.app().queue.push(Cmd::Split);
    e.h.run_steps(4);
    assert_eq!(e.app().ws.focused, 1);
    e.keys(CTRL, Key::Home);
    e.type_text("XY");
    assert_eq!(e.text(), "XYone two");
    let head = |e: &mut super::Env, p: usize| e.app().ws.panes[p].tabs[0].view.primary().head;
    assert_eq!((head(&mut e, 0), head(&mut e, 1)), (9, 2));
    e.keys(CTRL, Key::Z);
    assert_eq!((head(&mut e, 0), e.text().as_str()), (7, "one two"));
    e.keys(CTRL, Key::W);
    // Diğer görünüm açık kaldığından soru sorulmaz.
    assert!(e.app().prompts.is_empty());
    assert_eq!((e.app().ws.panes.len(), e.text().as_str()), (1, "one two"));
}

#[test]
fn tab_mouse_actions() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = start(dir.path(), &[]);
    e.keys(CTRL, Key::N);
    e.keys(CTRL, Key::N);
    let from = e.h.get_by_label("New 3").rect().center();
    let to = e.h.get_by_label("New 1").rect().left_center() + egui::vec2(8.0, 0.0);
    e.h.drag_at(from);
    e.h.run_steps(1);
    for i in 1..=8 {
        e.h.hover_at(from.lerp(to, i as f32 / 8.0));
        e.h.run_steps(1);
    }
    e.h.drop_at(to);
    e.h.run_steps(3);
    let names = |e: &mut super::Env| -> Vec<u32> {
        let ws = &e.app().ws;
        ws.panes[0]
            .tabs
            .iter()
            .map(|t| ws.docs[&t.doc].untitled)
            .collect()
    };
    assert_eq!(names(&mut e), [3, 1, 2]);
    e.h.get_by_label("New 1")
        .click_button(egui::PointerButton::Middle);
    e.h.run_steps(3);
    assert_eq!(names(&mut e), [3, 2]);
}

#[test]
fn eol_change_without_edits_is_dirty() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = start(dir.path(), &[]);
    assert!(!e.dirty());
    e.app().queue.push(Cmd::Eol(rp_text::Eol::Cr));
    e.h.run_steps(3);
    assert!(e.dirty());
}

#[test]
fn bookmarks_and_goto_line() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = start(dir.path(), &[]);
    for t in ["a\n", "b\n", "c"] {
        e.type_text(t);
    }
    let ctx = e.h.ctx.clone();
    let frame = eframe::Frame::_new_kittest();
    e.app().run(Cmd::Edit(Command::ToggleBookmark), &ctx, &frame);
    assert_eq!(e.app().ws.active_tab().unwrap().view.bookmarks().len(), 1);
    let (m, k) = super::goto_line();
    e.keys(m, k);
    e.type_text("2");
    e.keys(Modifiers::NONE, Key::Enter);
    e.app().run(Cmd::Op(Op::DeleteLines), &ctx, &frame);
    assert!(!e.text().contains('b') && e.text().contains('c'));
}
