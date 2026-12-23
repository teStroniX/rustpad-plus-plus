//! Makro kaydı ve oynatma.
use super::{Env, start};
use crate::commands::Cmd;
use crate::pick::PickAction;
use egui::{Key, Modifiers};
use std::fs;

const CTRL: Modifiers = Modifiers::COMMAND;
const NONE: Modifiers = Modifiers::NONE;

fn setup(text: &str) -> (tempfile::TempDir, Env) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.txt");
    fs::write(&file, text).unwrap();
    let mut e = start(&dir.path().join("data"), &[&file]);
    e.h.run_steps(3);
    (dir, e)
}

fn record(e: &mut Env) {
    e.keys(CTRL | Modifiers::SHIFT, Key::R);
}

fn play(e: &mut Env, times: Option<usize>) {
    e.app().play_macro(times);
    e.until("makro", |a| a.macros.playing.is_none());
}

#[test]
fn a_macro_repeats_over_the_rest_of_the_lines() {
    let lines: String = (0..500).map(|i| format!("satır {i}\n")).collect();
    let (_d, mut e) = setup(&lines);
    record(&mut e);
    e.keys(NONE, Key::Home);
    e.type_text("\"");
    e.keys(NONE, Key::End);
    e.type_text("\"");
    e.type_text(",");
    e.keys(NONE, Key::ArrowDown);
    record(&mut e);
    assert!(
        e.h.state().macros.last.len() >= 6,
        "{:?}",
        e.h.state().macros.last
    );
    let once = e.text();
    play(&mut e, None);
    let want: String = (0..500).map(|i| format!("\"satır {i}\",\n")).collect();
    assert_eq!(e.text(), want);
    // Bütün oynatma tek adımda geri alınır, sonra yinelenir.
    e.keys(CTRL, Key::Z);
    assert_eq!(e.text(), once);
    e.keys(CTRL | Modifiers::SHIFT, Key::Z);
    assert_eq!(e.text(), want);
}

#[test]
fn searches_commands_and_the_clipboard_are_replayed() {
    let (_d, mut e) = setup("ad=bir\nad=iki\nad=üç\n");
    record(&mut e);
    e.keys(CTRL, Key::F);
    e.type_text("=");
    e.until("bulundu", |a| {
        !a.ws.active_tab().unwrap().view.primary().is_empty()
    });
    e.keys(NONE, Key::Escape);
    e.keys(NONE, Key::ArrowRight);
    e.keys(Modifiers::SHIFT, Key::End);
    e.app().queue.push(Cmd::Op(rp_ops::Op::Upper));
    e.h.run_steps(2);
    e.h.event(egui::Event::Copy);
    e.h.run_steps(2);
    e.keys(NONE, Key::End);
    e.type_text("-");
    e.h.event(egui::Event::Paste("BİR".into()));
    e.h.run_steps(2);
    record(&mut e);
    let first = e.text();
    assert!(first.starts_with("ad=") && first.contains('-'), "{first}");
    play(&mut e, Some(10));
    // Arama artık bulamayınca durur; her satırda o satırın metni yapıştırılır.
    let t = e.text();
    let lines: Vec<_> = t.lines().collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[1..], ["ad=IKI-IKI", "ad=ÜÇ-ÜÇ"], "{t}");
}

#[test]
fn an_empty_recording_keeps_the_previous_macro() {
    let (_d, mut e) = setup("");
    record(&mut e);
    e.type_text("a");
    record(&mut e);
    record(&mut e);
    record(&mut e);
    e.keys(CTRL, Key::R);
    e.until("makro", |a| a.macros.playing.is_none());
    assert_eq!(e.text(), "aa");
    // Sayı yazınca o kadar kez oynatılır.
    e.app().queue.push(Cmd::MacroRepeat);
    e.h.run_steps(3);
    e.type_text("25");
    let a = e.h.state().pick.as_ref().unwrap().action();
    assert!(matches!(a, Some(PickAction::Macro(Some(25)))));
    e.keys(NONE, Key::Enter);
    e.until("makro", |a| a.macros.playing.is_none() && a.pick.is_none());
    assert_eq!(e.text().len(), 27);
}

#[test]
fn a_macro_that_does_not_move_plays_once_to_the_end() {
    let (_d, mut e) = setup("x\ny\n");
    record(&mut e);
    e.type_text("a");
    e.keys(NONE, Key::Home);
    record(&mut e);
    play(&mut e, None);
    assert_eq!(e.text(), "aax\ny\n");
    let (_d, mut e) = setup("");
    record(&mut e);
    e.type_text("a");
    record(&mut e);
    e.app().play_macro(Some(5_000_000));
    e.h.run_steps(2);
    e.keys(NONE, Key::Escape);
    assert!(e.h.state().macros.playing.is_none());
}
