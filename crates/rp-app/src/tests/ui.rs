//! İkinci incelemede bulunan arayüz hatalarının tekrarı.
use super::regress::dir;
use super::{Env, start};
use crate::app::App;
use crate::commands::{self, Cmd};
use crate::i18n::Lang;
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
    assert_eq!(e.text(), super::native("oneABCDP\r\noneABCDP"));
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
    e.until("taşıma", |a| a.relocations.is_empty());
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
    // Satırlar arayüzde ve arka planda eşlenir.
    for inline in [usize::MAX, 0] {
        huge_replace_keeps_count_caret_and_bookmarks_with(inline);
    }
}

fn huge_replace_keeps_count_caret_and_bookmarks_with(inline: usize) {
    const N: usize = 25_000;
    let d = dir(&"xx foo\nara\n".repeat(N));
    let mut e = start(&d.data, &[&d.file]);
    e.app().remap_inline = inline;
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
        let shown: String = e.app().toasts.0[0]
            .text
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        assert_eq!(shown, N.to_string());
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
    // Satırlar arayüzde ve arka planda eşlenir.
    for inline in [usize::MAX, 0] {
        huge_operations_keep_bookmarks_with(inline);
    }
}

fn huge_operations_keep_bookmarks_with(inline: usize) {
    let d = dir(&"\tab  \r\n".repeat(25_000));
    let mut e = start(&d.data, &[&d.file]);
    e.app().remap_inline = inline;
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
    env.app().queue.push(Cmd::Op(Op::Format));
    env.until("hata", |a| !a.toasts.0.is_empty());
    let t = env.app().toasts.0[0].text.clone();
    assert!(t.to_lowercase().starts_with("invalid json"), "{t}");
}

fn alt(e: &mut Env, k: Key, pressed: bool) {
    let mut ev = key(k, Modifiers::ALT);
    if let Event::Key { pressed: p, .. } = &mut ev {
        *p = pressed;
    }
    batch(e, vec![ev]);
}

#[cfg(target_os = "macos")]
#[test]
fn option_key_only_types() {
    use egui_kittest::kittest::Queryable;
    let d = dir("");
    let mut e = start(&d.data, &[]);
    batch(&mut e, vec![key(Key::F, Modifiers::ALT), text("ƒ")]);
    alt(&mut e, Key::AltLeft, true);
    alt(&mut e, Key::AltLeft, false);
    batch(&mut e, vec![key(Key::Q, Modifiers::ALT), text("@")]);
    assert_eq!(e.text(), "ƒ@");
    assert!(e.h.query_by_label_contains("Reload from disk").is_none());
}

#[cfg(not(target_os = "macos"))]
#[test]
fn c_alt_letters_open_menus() {
    use egui_kittest::kittest::Queryable;
    for (language, letter, entry, next) in [
        ("english", Key::F, "Reload from disk", "Select all"),
        ("turkish", Key::D, "Diskten yeniden yükle", "Tümünü seç"),
    ] {
        let d = dir("");
        std::fs::create_dir_all(&d.data).unwrap();
        std::fs::write(
            d.data.join("settings.toml"),
            format!("language = \"{language}\"\n"),
        )
        .unwrap();
        let mut e = start(&d.data, &[]);
        let shown = |e: &Env, label: &str| e.h.query_by_label_contains(label).is_some();
        let has = |e: &Env| shown(e, entry);
        assert!(!has(&e));
        batch(&mut e, vec![key(letter, Modifiers::ALT), text(letter.name())]);
        assert!(has(&e), "{language}");
        assert_eq!(e.text(), "", "harf belgeye yazılmamalı");
        e.keys(Modifiers::NONE, Key::ArrowRight);
        e.h.run_steps(4);
        assert!(!has(&e) && shown(&e, next));
        e.keys(Modifiers::NONE, Key::Escape);
        assert!(!shown(&e, next));
        e.type_text("y");
        assert_eq!(e.text(), "y");
        // Alt'a tek başına basmak çubuğu odaklar; harf menüyü açar, Enter ilk komutu çalıştırır.
        alt(&mut e, Key::AltLeft, true);
        alt(&mut e, Key::AltLeft, false);
        batch(&mut e, vec![key(letter, Modifiers::NONE), text(letter.name())]);
        assert!(has(&e));
        assert_eq!(e.text(), "y");
        e.keys(Modifiers::NONE, Key::Enter);
        assert_eq!(e.app().ws.docs.len(), 2, "Yeni");
        e.keys(CTRL, Key::W);
        // AltGr menü açmaz; ürettiği karakter yazılır.
        alt(&mut e, Key::AltRight, true);
        batch(&mut e, vec![key(letter, Modifiers::ALT), text("đ")]);
        alt(&mut e, Key::AltRight, false);
        assert!(!has(&e));
        assert_eq!(e.text(), "yđ");
        // Sağ Alt'ı bildirmeyen uzak masaüstünde de.
        batch(&mut e, vec![key(letter, Modifiers::ALT), text("@")]);
        assert!(!has(&e));
        assert_eq!(e.text(), "yđ@");
        // Menüsü olmayan Alt+harf de yazmaz; Alt+Tab çubuğu odaklamaz.
        batch(&mut e, vec![key(Key::X, Modifiers::ALT), text("x")]);
        alt(&mut e, Key::AltLeft, true);
        batch(&mut e, vec![Event::WindowFocused(false)]);
        alt(&mut e, Key::AltLeft, false);
        e.type_text("z");
        assert_eq!(e.text(), "yđ@z");
    }
}

#[test]
fn n8_lossy_file_warns_and_asks_once() {
    // Yazı tiplerinde U+FFFD yok.
    let tofu =
        |data: &std::path::Path, files: &[&std::path::Path]| super::start_with(data, files, None, true);
    let d = dir("");
    // Tek sayıda bayt: UTF-16 kuyruğu korunamaz.
    std::fs::write(&d.file, b"\xff\xfea\0b\0c").unwrap();
    let mut e = tofu(&d.data, &[&d.file]);
    assert!(e.app().ws.active_doc().unwrap().lossy);
    assert_eq!(e.app().toasts.0.len(), 1);
    e.type_text("x");
    // Uyarı oturum geri yüklenince de geçerlidir.
    e.backup();
    drop(e);
    let mut e = tofu(&d.data, &[]);
    let raw = std::fs::read(&d.file).unwrap();
    e.keys(CTRL, Key::S);
    assert!(matches!(
        e.app().prompts.front(),
        Some(crate::prompts::Prompt::Lossy { .. })
    ));
    e.click("Cancel");
    assert_eq!(std::fs::read(&d.file).unwrap(), raw);
    e.keys(CTRL, Key::S);
    e.click("Overwrite");
    e.until("kayıt", |a| !a.ws.active_doc().unwrap().is_dirty());
    assert_ne!(std::fs::read(&d.file).unwrap(), raw);
    e.type_text("y");
    e.keys(CTRL, Key::S);
    e.until("kayıt", |a| !a.ws.active_doc().unwrap().is_dirty());
    assert!(e.app().prompts.is_empty());
}

#[test]
fn n4_change_during_save_asks() {
    let d = dir("a");
    let mut e = start(&d.data, &[&d.file]);
    e.type_text("b");
    std::fs::write(&d.file, "başkası").unwrap();
    e.keys(CTRL, Key::S);
    e.until("soru", |a| !a.prompts.is_empty());
    assert!(matches!(
        e.app().prompts.front(),
        Some(crate::prompts::Prompt::Conflict { .. })
    ));
    assert_eq!(std::fs::read_to_string(&d.file).unwrap(), "başkası");
}

#[test]
fn a_second_start_opens_in_the_running_window() {
    use crate::instance::{Server, Start, start as launch};
    let d = dir("bir\niki\nüç");
    let server = Server::bind(&d.data).unwrap();
    let mut e = super::start_with(&d.data, &[], Some(server), false);
    let (data, file) = (d.data.clone(), d.file.clone());
    let second = std::thread::spawn(move || {
        let args = [format!("{}:2:3", file.display()).into()];
        let args = crate::cli::parse(args, std::path::Path::new(""));
        matches!(launch(&data, &args.targets, args.new_window), Start::Forwarded)
    });
    let file = d.file.clone();
    e.until("açılış", |a| {
        let doc = a.ws.active_doc().unwrap();
        doc.path.as_ref() == Some(&file) && !doc.loading
    });
    assert!(second.join().unwrap());
    assert_eq!(sel(e.app()), 6..6);
    // İstenirse ayrı pencere açılır.
    assert!(matches!(launch(&d.data, &[], true), Start::Own(None)));
}

#[test]
fn u10_rejected_typing_is_reported() {
    let d = dir("");
    std::fs::write(&d.file, "satır\n".repeat(20 << 20)).unwrap();
    let mut e = start(&d.data, &[&d.file]);
    // İndeks bitmiş de olabilir; tuş ya işlenir ya da nedeni söylenir.
    e.type_text("x");
    assert_ne!(e.dirty(), !e.app().toasts.0.is_empty());
    if !e.dirty() {
        e.app().toasts.0.clear();
        e.app().paste_text("y");
        assert_ne!(e.dirty(), !e.app().toasts.0.is_empty());
    }
}

#[test]
fn toolbar_runs_commands_and_keeps_the_keyboard() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.txt");
    std::fs::write(&file, "bir").unwrap();
    let mut e = start(&dir.path().join("data"), &[&file]);
    e.type_text("x");
    assert!(e.dirty());
    e.click("Undo (Ctrl+Z)");
    assert_eq!(e.text(), "bir");
    e.click(if super::MAC {
        "Redo (⇧⌘Z)"
    } else {
        "Redo (Ctrl+Y)"
    });
    assert_eq!(e.text(), "xbir");
    // Düğmeden sonra yazı yine editöre gider.
    e.type_text("y");
    assert_eq!(e.text(), "xybir");
    e.click("Save (Ctrl+S)");
    e.until("kaydet", |a| a.ws.docs.values().all(|d| !d.is_dirty()));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "xybir");
    // Aç/kapa düğmesi ayarı değiştirir.
    e.click("Word wrap");
    assert!(e.app().settings.word_wrap);
    e.click("New (Ctrl+N)");
    assert_eq!(e.app().ws.docs.len(), 2);
}

#[test]
fn narrow_toolbar_moves_the_rest_into_a_menu() {
    use egui_kittest::kittest::Queryable;
    let dir = tempfile::tempdir().unwrap();
    let mut e = start(&dir.path().join("data"), &[]);
    // Olağan pencerede yalnızca makro düğmeleri menüye geçer.
    let name = commands::find(Cmd::Terminal).unwrap();
    let name = format!("{} ({})", Lang::En.t(name.name), name.shortcut_text());
    assert!(e.h.query_by_label(&name).is_some());
    e.h.set_size(egui::vec2(1300.0, 500.0));
    e.h.run_steps(3);
    assert!(e.h.query_by_label("More tools").is_none());
    e.h.set_size(egui::vec2(400.0, 500.0));
    e.h.run_steps(3);
    assert!(e.h.query_by_label(&super::local("New (Ctrl+N)")).is_some());
    assert!(e.h.query_by_label("Minimap").is_none());
    e.click("More tools");
    let item = e.h.get_by_label_contains("Minimap");
    item.click();
    e.h.run_steps(4);
    assert!(e.app().settings.minimap);
    // Menüden kapatılabilir.
    e.app().settings.toolbar = false;
    e.h.run_steps(3);
    assert!(e.h.query_by_label(&super::local("New (Ctrl+N)")).is_none());
}

#[test]
fn status_bar_changes_the_indentation() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let mut e = start(&data, &[]);
    e.click("Spaces: 4");
    e.click("      Width: 2");
    e.keys(Modifiers::NONE, Key::Tab);
    assert_eq!(e.text(), "  ");
    e.click("Spaces: 2");
    e.click("      Indent with tabs");
    e.keys(Modifiers::NONE, Key::Tab);
    assert_eq!(e.text(), "  \t");
    // Çevirme komutu açık belgeye uygulanır.
    e.click("TAB: 2");
    use egui_kittest::kittest::Queryable;
    e.h.get_by_label_contains("Convert tabs to spaces").click();
    e.h.run_steps(4);
    e.until("çevirme", |a| !a.op_running);
    assert_eq!(e.text(), "    ");
    // Ayarlardan gelen alışılmadık genişlik de listede durur.
    e.app().settings.tab_width = 6;
    e.h.run_steps(3);
    e.click("TAB: 6");
    e.click("✓  Width: 6");
    assert_eq!(e.app().settings.tab_width, 6);
}

#[test]
fn theme_list_previews_and_escape_restores() {
    use crate::settings::ThemePref;
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("settings.toml"), "theme = \"one-dark\"\n").unwrap();
    let mut e = start(&data, &[]);
    let panel = |e: &Env| e.h.ctx.global_style().visuals.panel_fill;
    let of = |p: ThemePref| {
        let t = crate::theme::all().iter().find(|t| t.pref == p).unwrap();
        t.palette.panel
    };
    assert_eq!(panel(&e), of(ThemePref::OneDark));
    // Aşağı ok bir sonraki temayı dener, ayar değişmez.
    e.app().queue.push(Cmd::Theme);
    e.h.run_steps(3);
    e.keys(Modifiers::NONE, Key::ArrowDown);
    assert_eq!(panel(&e), of(ThemePref::Monokai));
    assert_eq!(e.app().settings.theme, ThemePref::OneDark);
    e.keys(Modifiers::NONE, Key::Escape);
    assert_eq!(panel(&e), of(ThemePref::OneDark));
    // Aranıp seçilen açık tema uygulanır ve kaydedilir.
    e.app().queue.push(Cmd::Theme);
    e.h.run_steps(3);
    e.type_text("solarized light");
    e.keys(Modifiers::NONE, Key::Enter);
    assert_eq!(panel(&e), of(ThemePref::SolarizedLight));
    assert!(!e.h.ctx.global_style().visuals.dark_mode);
    let saved = std::fs::read_to_string(data.join("settings.toml")).unwrap();
    assert!(saved.contains("theme = \"solarized-light\""), "{saved}");
}

#[test]
fn format_follows_the_document_language() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        let p = dir.path().join(name);
        std::fs::write(&p, text).unwrap();
        p
    };
    let sql = write("a.sql", "select a,b from t\n");
    let css = write("a.css", "a{b:c}\n");
    let py = write("a.py", "x  =  1");
    let mut e = start(&dir.path().join("data"), &[&sql]);
    let mut run = |file: Option<&std::path::Path>, op| {
        if let Some(f) = file {
            e.app()
                .open_with(f.to_path_buf(), None, crate::documents::IfMissing::Forget);
            e.until("açma", |a| {
                a.ws.active_doc()
                    .is_some_and(|d| !d.loading && d.path.as_deref() == Some(f))
            });
        }
        e.app().queue.push(Cmd::Op(op));
        e.h.run_steps(4);
        (e.text(), e.app().toasts.0.last().map(|t| t.text.clone()))
    };
    assert_eq!(run(None, Op::Format).0, "select\n    a,\n    b\nfrom t\n");
    assert_eq!(run(None, Op::Minify).0, "select a,b from t\n");
    assert_eq!(run(Some(&css), Op::Format).0, "a {\n    b: c\n}\n");
    let (text, toast) = run(Some(&py), Op::Format);
    assert_eq!(text, "x  =  1");
    assert!(toast.unwrap().contains("not supported for Python"));
}

/// Pencere, önceki kısa listenin boyutunda sıkışıp kalmaz.
#[test]
fn lists_grow_back_after_being_short() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = start(dir.path(), &[]);
    let height = |e: &Env| {
        let area = egui::AreaState::load(&e.h.ctx, crate::ui::overlays::pick_id());
        area.unwrap().size.unwrap().y
    };
    let open = |e: &mut Env, cmd| {
        e.app().queue.push(cmd);
        e.h.run_steps(4);
        height(e)
    };
    let full = open(&mut e, Cmd::PickLanguage);
    assert!(full > 28.0 * 12.0, "{full}");
    // Arama tek sonuca iner, silinince liste eski boyuna döner.
    e.type_text("typescript jsx");
    e.h.run_steps(4);
    assert!(height(&e) < full / 2.0);
    e.keys(CTRL, Key::A);
    e.keys(Modifiers::NONE, Key::Backspace);
    e.h.run_steps(4);
    assert_eq!(height(&e), full);
    e.type_text("zzzz");
    e.keys(Modifiers::NONE, Key::Escape);
    assert_eq!(open(&mut e, Cmd::PickLanguage), full);
    e.keys(Modifiers::NONE, Key::Escape);
    // Küçük pencereye sığar.
    e.h.set_size(egui::vec2(500.0, 300.0));
    e.h.run_steps(4);
    let small = open(&mut e, Cmd::PickLanguage);
    assert!((150.0..=300.0 - 48.0).contains(&small), "{small}");
}

#[test]
fn run_saves_first_and_explains_refusals() {
    use std::sync::{Arc, Mutex};
    let dir = tempfile::tempdir().unwrap();
    let (name, language) = if cfg!(windows) {
        ("a.bat", "Batch")
    } else {
        ("a.sh", "Shell (Bash)")
    };
    let file = dir.path().join(name);
    std::fs::write(&file, "echo 1").unwrap();
    let data = dir.path().join("data");
    let mut e = start(&data, &[&file]);
    let runs = Arc::new(Mutex::new(vec![]));
    let log = runs.clone();
    e.app().settings.run_inside = false;
    e.app().launcher = Box::new(move |p, _, _| {
        log.lock().unwrap().push(format!("{p:?}"));
        Ok(())
    });
    e.type_text("@");
    e.keys(Modifiers::NONE, Key::F5);
    e.until("çalıştırma", |_| !runs.lock().unwrap().is_empty());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "@echo 1");
    assert!(!e.dirty());
    assert!(runs.lock().unwrap()[0].contains(name));
    // Dosya diskte değişmişse önce sorulur, eski içerik çalıştırılmaz.
    e.type_text("x");
    std::fs::write(&file, "echo another version").unwrap();
    e.keys(Modifiers::NONE, Key::F5);
    e.until("soru", |a| !a.prompts.is_empty());
    assert_eq!(e.app().run_after_save, None);
    assert_eq!(runs.lock().unwrap().len(), 1);
    e.app().prompts.clear();
    // Aynı değişiklik için bir de "yenilensin mi" sorulmaz.
    e.until("uyarı", |a| a.ws.active_doc().unwrap().alert.is_some());
    e.h.run_steps(3);
    assert!(e.app().prompts.is_empty());
    // Kaydedilmemiş belge: düz metin açıklanır, dili seçilince geçici dosyadan çalışır.
    e.app().queue.push(Cmd::New);
    e.h.run_steps(3);
    e.type_text("echo 2");
    e.keys(Modifiers::NONE, Key::F5);
    assert!(e.app().toasts.0.last().unwrap().text.contains("cannot be run"));
    let script = rp_syntax::languages()
        .iter()
        .find(|l| l.name == language)
        .unwrap();
    e.app().ws.active_mut().unwrap().1.set_language(*script);
    e.keys(Modifiers::NONE, Key::F5);
    assert_eq!(runs.lock().unwrap().len(), 2);
    let temp = std::fs::read_dir(data.join("run"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    assert_eq!(std::fs::read_to_string(temp.path()).unwrap(), "echo 2");
}

#[test]
fn run_commands_window_edits_the_rules() {
    use egui_kittest::kittest::Queryable;
    use std::sync::{Arc, Mutex};
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.sql");
    std::fs::write(&file, "select 1").unwrap();
    let data = dir.path().join("data");
    let mut e = start(&data, &[&file]);
    let runs = Arc::new(Mutex::new(vec![]));
    let log = runs.clone();
    e.app().settings.run_inside = false;
    e.app().launcher = Box::new(move |p, _, _| {
        log.lock().unwrap().push(format!("{p:?}"));
        Ok(())
    });
    // Etkin dosyanın satırı hazır ve odaktadır.
    e.app().queue.push(Cmd::RunCommands);
    e.h.run_steps(4);
    e.type_text("sqlcmd -E -i {file}");
    e.h.run_steps(4);
    assert_eq!(e.app().settings.run["sql"], "sqlcmd -E -i {file}");
    assert_eq!(e.text(), "select 1");
    assert!(e.h.get_by_label("Command .py").rect().width() > 400.0);
    e.h.get_by_label("Add extension").scroll_to_me();
    e.h.run_steps(20);
    e.click("Add extension");
    e.type_text("*.FOO");
    e.h.get_by_label("Command .*.FOO").focus();
    e.h.run_steps(2);
    e.type_text("bar");
    e.h.run_steps(4);
    assert_eq!(e.app().settings.run["foo"], "bar");
    e.keys(Modifiers::NONE, Key::Escape);
    assert!(e.app().run_rows.is_none());
    let saved = std::fs::read_to_string(data.join("settings.toml")).unwrap();
    assert!(
        saved.contains("[run]") && saved.contains("foo = \"bar\""),
        "{saved}"
    );
    e.keys(Modifiers::NONE, Key::F5);
    assert!(runs.lock().unwrap()[0].contains("sqlcmd -E -i"));
}

#[test]
fn the_icons_on_the_left_open_and_close_the_panel() {
    use crate::settings::SidebarView;
    use egui_kittest::kittest::Queryable;
    let d = tempfile::tempdir().unwrap();
    let mut e = super::start(d.path(), &[]);
    assert!(!e.app().settings.sidebar);
    for (label, view) in [
        ("Search (Ctrl+Shift+F)", SidebarView::Search),
        ("Outline", SidebarView::Outline),
        ("Tabs (Ctrl+Shift+B)", SidebarView::Tabs),
    ] {
        e.click(label);
        let s = &e.app().settings;
        assert!(s.sidebar && s.sidebar_view == view, "{label}");
    }
    // Açık görünümün simgesi paneli kapatır.
    e.click("Tabs (Ctrl+Shift+B)");
    assert!(!e.app().settings.sidebar);
    // Üstünde beklenince adı görünür.
    let shown = |e: &super::Env| e.h.query_all_by_label("Outline").count();
    assert_eq!(shown(&e), 1);
    let icon = e.h.get_by_label("Outline").rect();
    e.h.hover_at(icon.center());
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while shown(&e) < 2 {
        assert!(std::time::Instant::now() < end, "ipucu görünmedi");
        e.h.step();
    }
}
