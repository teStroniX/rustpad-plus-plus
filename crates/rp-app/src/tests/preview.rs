//! Markdown önizlemesi.
use super::{Env, start};
use crate::commands::Cmd;
use crate::ui::preview::Mode;
use egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use std::fs;

const TEXT: &str = "# Başlık\n\nbir **iki** [komşu](b.md) ve [aşağı](#son-bölüm)\n\n- [x] iş\n- madde\n\n```rust\nfn main() {}\n```\n\n| a | b |\n|---|--:|\n| 1 | 2 |\n";

fn open(text: &str) -> (tempfile::TempDir, Env) {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("a.md");
    fs::write(&file, text).unwrap();
    fs::write(d.path().join("b.md"), "komşu dosya").unwrap();
    let e = start(&d.path().join("data"), &[&file]);
    (d, e)
}

fn run(e: &mut Env, c: Cmd) {
    e.app().queue.push(c);
    e.h.run_steps(4);
}

fn sees(e: &Env, label: &str) -> bool {
    e.h.query_by_label(label).is_some()
}

fn has_editor(e: &Env) -> bool {
    e.h.query_by_label("Editor").is_some()
}

/// Etiketin içindeki bir harfe tıklar; `at` genişliğin oranıdır.
fn click_in(e: &mut Env, label: &str, x: f32) {
    let r = e.h.get_by_label(label).rect();
    let pos = r.left_center() + egui::vec2(x, 0.0);
    e.h.event(egui::Event::PointerMoved(pos));
    e.h.step();
    for pressed in [true, false] {
        e.h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        e.h.step();
    }
    e.h.run_steps(3);
}

#[test]
fn modes_switch_and_follow_the_text() {
    let (_d, mut e) = open(TEXT);
    assert!(has_editor(&e) && sees(&e, "Side by side") && !sees(&e, "Başlık"));
    e.click("Side by side");
    assert!(has_editor(&e) && sees(&e, "Başlık"));
    // Yazılan hemen önizlenir.
    e.type_text("Yeni\n\n");
    assert!(sees(&e, "Yeni") && sees(&e, "bir iki komşu ve aşağı"));
    e.keys(Modifiers::COMMAND | Modifiers::SHIFT, Key::M);
    assert_eq!(e.app().preview_mode(), Mode::Preview);
    assert!(!has_editor(&e) && sees(&e, "madde") && sees(&e, "fn main() {}"));
    // Önizlemede yazılanlar metne gitmez.
    let before = e.text();
    e.type_text("x");
    e.keys(Modifiers::NONE, Key::Delete);
    assert_eq!(e.text(), before);
    // Düzenleme komutu gizli metni değiştirmek yerine editöre döner.
    run(&mut e, Cmd::Edit(rp_editor::Command::Undo));
    assert_eq!(e.app().preview_mode(), Mode::Edit);
    assert!(has_editor(&e) && e.text() != before);
    e.type_text("y");
    assert!(e.text().contains('y'));
}

#[test]
fn links_open_neighbours_and_scroll() {
    let long = format!("{TEXT}\n{}\n## Son bölüm\n\nsonda\n", "dolgu\n\n".repeat(300));
    let (_d, mut e) = open(&long);
    run(&mut e, Cmd::Preview);
    let label = "bir iki komşu ve aşağı";
    let url = |e: &mut Env, link: &str| {
        // Bağlantının yazıdaki yeri, aynı yazı tipiyle ölçülür.
        let size = e.app().settings.editor_font_size() + 1.0;
        let before = label.split(link).next().unwrap().to_owned();
        let font = egui::FontId::proportional(size);
        e.h.ctx
            .fonts_mut(|f| f.layout_no_wrap(before, font, egui::Color32::WHITE).size().x)
            + 12.0
    };
    let x = url(&mut e, "aşağı");
    click_in(&mut e, label, x);
    e.h.run_steps(5);
    let last = e.h.get_by_label("sonda").rect();
    assert!(last.top() < 700.0, "başlığa kaydırmalı: {last:?}");
    // Yukarı tuşları geri getirir.
    e.keys(Modifiers::NONE, Key::Home);
    e.h.run_steps(3);
    assert!(e.h.get_by_label("Başlık").rect().top() > 0.0);
    let x = url(&mut e, "komşu");
    click_in(&mut e, label, x);
    e.until("komşu dosya", |a| {
        a.ws.active_doc()
            .is_some_and(|d| !d.loading && d.file_name().as_deref() == Some("b.md"))
    });
    assert_eq!(
        e.app().preview_mode(),
        Mode::Edit,
        "her sekmenin kipi kendinindir"
    );
}

#[test]
fn only_markdown_has_a_preview() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("a.txt");
    fs::write(&file, "# x").unwrap();
    let mut e = start(&d.path().join("data"), &[&file]);
    assert!(!sees(&e, "Side by side") && !e.app().enabled(Cmd::Preview));
    run(&mut e, Cmd::Preview);
    assert!(has_editor(&e));
}

#[test]
fn long_documents_are_drawn_in_part() {
    let text = "## Bölüm\n\nmetin `kod` **kalın**\n\n- a\n- b\n\n".repeat(20_000);
    let (_d, mut e) = open(&text);
    run(&mut e, Cmd::Preview);
    let started = std::time::Instant::now();
    e.h.run_steps(20);
    let frame = started.elapsed() / 20;
    assert!(frame.as_millis() < 100, "{frame:?}");
    // Sona gidince oradaki bloklar çizilir.
    e.keys(Modifiers::NONE, Key::End);
    e.h.run_steps(5);
    assert!(e.h.query_all_by_label("Bölüm").count() > 0);
}
