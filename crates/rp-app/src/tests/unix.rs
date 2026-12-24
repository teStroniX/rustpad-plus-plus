//! Terminal ve çalıştırma: gerçek `sh` ile, macOS ve Linux'ta.
use super::start;
use crate::commands::Cmd;
use crate::shell::screen;
use crate::terminal::{Plan, Terminal};
use egui::{Event, Key, Modifiers};
use std::fs;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const NONE: Modifiers = Modifiers::NONE;

fn text(a: &crate::app::App) -> String {
    let t = &a.terminals;
    t.list.get(t.active).map_or_else(String::new, screen)
}

/// Kullanıcı ayarları istemi değiştirmesin diye kabuk komutla belirtilir.
fn use_sh(a: &mut crate::app::App) {
    a.settings.terminal = Terminal::Custom;
    a.settings.terminal_command = "/bin/sh".into();
}

#[test]
fn terminal_runs_inside_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let at = dir.path().join("a b & ş");
    fs::create_dir(&at).unwrap();
    let file = at.join("a.txt");
    fs::write(&file, "x").unwrap();
    let mut e = start(&dir.path().join("data"), &[&file]);
    use_sh(e.app());
    e.keys(Modifiers::SHIFT, Key::F5);
    e.until("istem", |a| text(a).contains(['$', '#']));
    assert!(e.app().terminals.focused);
    e.type_text("printf '<%s>' \"${PWD##*/}\"; echo in''side");
    e.keys(NONE, Key::Enter);
    e.until("çıktı", |a| text(a).contains("<a b & ş>inside"));
    assert_eq!(e.text(), "x");
    // Ctrl+C çalışan programı durdurur, kabuk kalır.
    e.type_text("echo wai''ting; sleep 60");
    e.keys(NONE, Key::Enter);
    e.until("bekleme", |a| text(a).contains("waiting"));
    // Kabuk yazıyı basmış ama `sleep`i henüz öne almamış olabilir; o anda gelen sinyal boşa gider.
    let end = Instant::now() + Duration::from_secs(10);
    while !text(e.app()).contains("stopped") {
        assert!(Instant::now() < end, "durma: {}", text(e.app()));
        e.keys(Modifiers::CTRL, Key::C);
        e.type_text("echo sto''pped");
        e.keys(NONE, Key::Enter);
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(10));
            e.h.step();
        }
    }
    e.type_text("exit");
    e.keys(NONE, Key::Enter);
    e.until("kapanma", |a| a.terminals.list.is_empty());
}

#[test]
fn run_uses_the_panel_and_its_tab_again() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a & b.sh");
    fs::write(&file, "echo in''put\nread V\necho \"got-$V\"\nexit 3\n").unwrap();
    let mut e = start(&dir.path().join("data"), &[&file]);
    e.keys(NONE, Key::F5);
    e.until("çalışma", |a| text(a).contains("input"));
    assert_eq!(e.app().terminals.list[0].name, "▶ a & b.sh");
    // Çalışırken yeniden F5 aynı sekmede baştan başlatır.
    let first = e.app().terminals.list[0].started;
    e.keys(NONE, Key::F5);
    e.until("yeniden", |a| {
        a.terminals.list.first().is_some_and(|s| s.started > first) && text(a).contains("input")
    });
    e.keys(Modifiers::SHIFT, Key::F5);
    e.h.run_steps(3);
    e.type_text("yes");
    e.keys(NONE, Key::Enter);
    e.until("bitiş", |a| {
        a.terminals.list[0].finished() && text(a).contains("Exit code: 3")
    });
    assert!(text(e.app()).contains("got-yes"));
    // Bir tuş sekmeyi ve paneli kapatır.
    e.keys(NONE, Key::Enter);
    e.until("kapanma", |a| a.terminals.list.is_empty() && !a.terminals.open);
}

#[test]
fn interrupted_run_shows_its_result() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.sh");
    fs::write(&file, "echo rea''dy; sleep 60").unwrap();
    let mut e = start(&dir.path().join("data"), &[&file]);
    e.keys(NONE, Key::F5);
    e.until("çalışma", |a| text(a).contains("ready"));
    e.app().terminals.focus = true;
    e.h.run_steps(3);
    if cfg!(target_os = "macos") {
        // ⌘C kopyalamadır; seçim yokken programı durdurmaz.
        e.h.event(Event::Copy);
        e.h.run_steps(3);
        assert!(!e.app().terminals.list[0].finished());
        e.keys(Modifiers::CTRL, Key::C);
    } else {
        e.h.event(Event::Copy);
    }
    e.until("durma", |a| a.terminals.list[0].finished());
    e.until("sonuç", |a| text(a).contains("Exit code: 130"));
    e.keys(NONE, Key::Enter);
    e.until("kapanma", |a| a.terminals.list.is_empty());
}

#[test]
fn terminal_window_opens_in_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.txt");
    fs::write(&file, "x").unwrap();
    let mut e = start(&dir.path().join("data"), &[&file]);
    let runs: Arc<Mutex<Vec<Plan>>> = Default::default();
    let log = runs.clone();
    e.app().open_terminal = Box::new(move |p| {
        log.lock().unwrap().push(p.clone());
        Ok(())
    });
    use_sh(e.app());
    e.app().settings.terminal_command = "/bin/sh -c 'ls {dir}'".into();
    e.app().queue.push(Cmd::TerminalWindow);
    e.h.run_steps(3);
    let p = runs.lock().unwrap().pop().unwrap();
    assert_eq!(p.dir, dir.path());
    assert_eq!(p.args, ["-c", &format!("ls {}", dir.path().display())]);
}
