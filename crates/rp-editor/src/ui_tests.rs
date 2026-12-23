use crate::EditorTheme;
use egui::Color32;

pub fn theme() -> EditorTheme {
    EditorTheme {
        background: Color32::BLACK,
        foreground: Color32::WHITE,
        gutter_background: Color32::BLACK,
        gutter_foreground: Color32::GRAY,
        gutter_active: Color32::WHITE,
        current_line: Color32::from_gray(20),
        selection: Color32::BLUE,
        caret: Color32::WHITE,
        match_background: Color32::YELLOW,
        match_active: Color32::ORANGE,
        bracket: Color32::GREEN,
        whitespace: Color32::DARK_GRAY,
        bookmark: Color32::RED,
        levels: [Color32::RED, Color32::YELLOW, Color32::GRAY],
        diff: crate::DiffColors {
            added: Color32::from_rgb(0, 40, 0),
            removed: Color32::from_rgb(40, 0, 0),
            changed: Color32::from_rgb(0, 0, 40),
            inner: Color32::from_rgb(0, 0, 90),
            gap: Color32::from_gray(30),
            ticks: [Color32::GREEN, Color32::RED, Color32::BLUE],
        },
        tokens: std::array::from_fn(|k| Color32::from_rgb(90, 150, 40 + 7 * k as u8)),
    }
}

use crate::commands::tests::{T, t};
use crate::{Command, EditorResponse};
use egui::{Event, ImeEvent, Key, Modifiers, PointerButton, Pos2, Vec2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use rp_text::{Buffer, Selection};

struct App {
    t: T,
    out: EditorResponse,
    /// Editörden sonra girdide kalan olaylar.
    left: Vec<Event>,
    zoom: i32,
}

type H = Harness<'static, App>;

fn harness_for(t: T) -> H {
    let app = App {
        t,
        out: Default::default(),
        left: vec![],
        zoom: 0,
    };
    let mut h = Harness::builder()
        .with_size(vec2(600.0, 400.0))
        .with_step_dt(1.0 / 60.0)
        .allow_missing_glyphs()
        .build_ui_state(
            |ui, a: &mut App| {
                let T { v, b, hl, o, .. } = &mut a.t;
                a.out = v.ui(ui, b, hl, &theme(), o);
                a.zoom += a.out.zoom_steps;
                a.left.extend(ui.input(|i| i.events.clone()));
            },
            app,
        );
    h.run_steps(3);
    h
}

fn harness(text: &str) -> H {
    harness_for(t(text))
}

fn show(h: &H) -> String {
    h.state().t.show()
}

fn key(h: &mut H, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    h.step();
}

fn text(h: &mut H, s: &str) {
    h.event(Event::Text(s.into()));
    h.step();
}

/// (satır, sütun) hücresinin ekran konumu.
fn at(h: &H, row: usize, col: f32) -> Pos2 {
    let v = &h.state().t.v;
    let f = &v.caches.frame.rows;
    let left = v.caches.text_left();
    pos2(left + col * 8.43, f[0].y + (row as f32 + 0.5) * 17.0)
}

fn button(h: &mut H, pos: Pos2, m: Modifiers, pressed: bool) {
    h.event(Event::PointerMoved(pos));
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: m,
    });
    h.step();
}

fn click(h: &mut H, pos: Pos2, m: Modifiers) {
    button(h, pos, m, true);
    button(h, pos, m, false);
}

/// Çoklu tıklama sayacını sıfırlar.
fn pause(h: &mut H) {
    h.run_steps(30);
}

fn wheel(h: &mut H, delta: Vec2, modifiers: Modifiers) {
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers,
    });
    h.run_steps(40);
}

fn lines(n: usize) -> Buffer {
    Buffer::from_bytes(
        (0..n)
            .map(|i| format!("satır {i}\n"))
            .collect::<String>()
            .into_bytes(),
    )
}

#[test]
fn typing_and_movement() {
    let mut h = harness("|");
    assert!(h.state().out.focused);
    text(&mut h, "ğüş i");
    key(&mut h, Modifiers::NONE, Key::Enter);
    text(&mut h, "x");
    assert!(h.state().out.changed);
    assert_eq!(show(&h), "ğüş i\nx|");
    let (n, s, c) = (Modifiers::NONE, Modifiers::SHIFT, Modifiers::CTRL);
    for (m, k, want) in [
        (n, Key::ArrowUp, "ğ|üş i\nx"),
        (n, Key::End, "ğüş i|\nx"),
        (n, Key::ArrowDown, "ğüş i\nx|"),
        (n, Key::ArrowUp, "ğüş i|\nx"),
        (c, Key::ArrowLeft, "ğüş |i\nx"),
        (s, Key::ArrowLeft, "ğüş[ ]i\nx"),
        (n, Key::ArrowLeft, "ğüş| i\nx"),
        (c, Key::End, "ğüş i\nx|"),
        (c, Key::Home, "|ğüş i\nx"),
        (c | s, Key::ArrowRight, "[ğüş ]i\nx"),
        (n, Key::Delete, "|i\nx"),
        (c, Key::Z, "[ğüş ]i\nx"),
        (c, Key::Y, "|i\nx"),
        (n, Key::Tab, "    |i\nx"),
        (n, Key::Home, "|    i\nx"),
        (n, Key::Home, "    |i\nx"),
        (s, Key::Tab, "|i\nx"),
        (c, Key::A, "[i\nx]"),
        (n, Key::Backspace, "|"),
    ] {
        key(&mut h, m, k);
        assert_eq!(show(&h), want, "{m:?} {k:?}");
    }
    assert!(h.state().out.focused, "Tab odağı kaçırmamalı");
}

#[test]
fn altgr_types_and_app_shortcuts_pass_through() {
    let mut h = harness("|");
    let altgr = Modifiers {
        ctrl: true,
        command: true,
        alt: true,
        ..Default::default()
    };
    for (k, s) in [
        (Key::Q, "@"),
        (Key::Num7, "{"),
        (Key::Num8, "["),
        (Key::A, "æ"),
        (Key::Z, "\\"),
    ] {
        key(&mut h, altgr, k);
        text(&mut h, s);
    }
    assert_eq!(h.state().t.text(), "@{[æ\\");
    h.state_mut().left.clear();
    let ours = [Key::F, Key::S, Key::D, Key::G, Key::W, Key::Tab, Key::PageDown];
    for k in ours {
        key(&mut h, Modifiers::CTRL, k);
    }
    key(&mut h, Modifiers::NONE, Key::F3);
    key(&mut h, Modifiers::ALT, Key::ArrowUp);
    let pressed = |e: &&Event| matches!(e, Event::Key { pressed: true, .. });
    // macOS'ta ⌥↑ imleci taşır.
    let others = if cfg!(target_os = "macos") { 1 } else { 2 };
    assert_eq!(h.state().left.iter().filter(pressed).count(), ours.len() + others);
    h.state_mut().left.clear();
    key(&mut h, Modifiers::NONE, Key::ArrowLeft);
    key(&mut h, Modifiers::CTRL, Key::Z);
    assert_eq!(h.state().left.iter().filter(pressed).count(), 0);
}

#[test]
fn clipboard_events() {
    let mut h = harness("ab|\ncd");
    let copied = |h: &H| {
        h.output().platform_output.commands.iter().find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
    };
    h.event(Event::Copy);
    h.step();
    assert_eq!(copied(&h).as_deref(), Some("ab\n"));
    h.event(Event::Cut);
    h.step();
    assert_eq!((copied(&h).as_deref(), show(&h).as_str()), (Some("ab\n"), "|cd"));
    h.state_mut().t.o.eol = rp_text::Eol::CrLf;
    h.event(Event::Paste("x\ny\n".into()));
    h.step();
    assert_eq!(show(&h), "x\r\ny\r\n|cd");
    h.state_mut().t.o.read_only = true;
    h.event(Event::Paste("no".into()));
    h.event(Event::Text("no".into()));
    h.step();
    assert_eq!(show(&h), "x\r\ny\r\n|cd");
}

#[test]
fn ime_composition() {
    let mut h = harness("a|b");
    let preedit = |t: &str| {
        Event::Ime(ImeEvent::Preedit {
            text: t.into(),
            active_range_chars: None,
        })
    };
    h.event(preedit("に"));
    h.step();
    assert_eq!(show(&h), "a|b", "bileşim belgeye yazılmaz");
    assert!(h.state().t.v.state.ime.is_some());
    let ime = h.output().platform_output.ime.expect("IME alanı");
    let caret = at(&h, 0, 1.0);
    assert!(ime.cursor_rect.center().x > caret.x + 5.0);
    h.event(Event::Ime(ImeEvent::Commit("日本".into())));
    h.step();
    assert_eq!(show(&h), "a日本|b");
    assert!(h.state().t.v.state.ime.is_none());
}

#[test]
fn mouse_selection() {
    let mut h = harness("|foo bar\nbaz qux\nlast");
    let p = at(&h, 0, 5.2);
    click(&mut h, p, Modifiers::NONE);
    assert_eq!(show(&h), "foo b|ar\nbaz qux\nlast");
    click(&mut h, p, Modifiers::NONE);
    assert_eq!(show(&h), "foo [bar]\nbaz qux\nlast");
    click(&mut h, p, Modifiers::NONE);
    assert_eq!(show(&h), "[foo bar\n]baz qux\nlast");
    pause(&mut h);
    let p = at(&h, 0, 1.0);
    click(&mut h, p, Modifiers::NONE);
    pause(&mut h);
    let p = at(&h, 1, 2.0);
    click(&mut h, p, Modifiers::SHIFT);
    assert_eq!(show(&h), "f[oo bar\nba]z qux\nlast");
    pause(&mut h);
    let p = at(&h, 2, 0.0);
    click(&mut h, p, Modifiers::CTRL);
    assert_eq!(show(&h), "f[oo bar\nba]z qux\n|last");
    pause(&mut h);
    let p = at(&h, 1, -3.0);
    click(&mut h, p, Modifiers::NONE);
    assert_eq!(
        show(&h),
        "foo bar\n[baz qux\n]last",
        "satır numarası satırı seçer"
    );
    // Alt ile sütun.
    pause(&mut h);
    let (a, b) = (at(&h, 0, 1.0), at(&h, 2, 3.0));
    button(&mut h, a, Modifiers::ALT, true);
    h.event(Event::PointerMoved(b));
    h.step();
    button(&mut h, b, Modifiers::ALT, false);
    assert_eq!(show(&h), "f[oo] bar\nb[az] qux\nl[as]t");
    text(&mut h, "-");
    assert_eq!(show(&h), "f-| bar\nb-| qux\nl-|t");
    // Orta tuş karışmaz.
    let p = at(&h, 0, 0.0);
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: p,
            button: PointerButton::Middle,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    h.step();
    assert_eq!(show(&h), "f-| bar\nb-| qux\nl-|t");
}

#[test]
fn horizontal_bar_takes_the_pointer_from_the_text() {
    let mut h = harness(&format!("|{}", "uzun satır ".repeat(60)));
    let before = show(&h);
    h.event(Event::PointerMoved(pos2(300.0, 200.0)));
    h.step();
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::Text);
    // Çubuk, düşey çubukla aynı alt kenarda biter.
    let main = h.state().out.response.as_ref().unwrap().rect;
    let y = main.left_top().y + h.state().t.v.state.view.y + crate::scrollbar::SIZE / 2.0;
    let (from, to) = (pos2(100.0, y), pos2(260.0, y));
    h.event(Event::PointerMoved(from));
    h.step();
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::Default);
    button(&mut h, from, Modifiers::NONE, true);
    h.event(Event::PointerMoved(to));
    h.run_steps(3);
    button(&mut h, to, Modifiers::NONE, false);
    assert_eq!(show(&h), before, "metin seçilmemeli");
    assert!(h.state().t.v.state.scroll.x > 100.0);
}

#[test]
fn drag_auto_scrolls() {
    let mut a = t("|");
    a.b = lines(1000);
    let mut h = harness_for(a);
    let p = at(&h, 0, 2.0);
    button(&mut h, p, Modifiers::NONE, true);
    h.event(Event::PointerMoved(pos2(200.0, 460.0)));
    h.run_steps(60);
    let sel = h.state().t.v.primary();
    assert_eq!(sel.anchor, 2);
    let s = h.state().t.b.snapshot();
    assert!(s.line_of(sel.head) > 30, "{}", s.line_of(sel.head));
    button(&mut h, pos2(200.0, 200.0), Modifiers::NONE, false);
    let before = h.state().t.v.state.scroll;
    h.run_steps(10);
    assert_eq!(h.state().t.v.state.scroll, before);
}

#[test]
fn wheel_zoom_and_page_keys() {
    let mut a = t("|");
    a.b = lines(1000);
    let mut h = harness_for(a);
    let p = at(&h, 3, 3.0);
    h.hover_at(p);
    h.step();
    let top = |h: &H| {
        let sc = h.state().t.v.state.scroll;
        h.state().t.b.snapshot().line_of(sc.top) as f64 + sc.frac
    };
    wheel(&mut h, vec2(0.0, -3.0), Modifiers::NONE);
    let t1 = top(&h);
    assert!(t1 > 2.0, "{t1}");
    wheel(&mut h, vec2(0.0, 50.0), Modifiers::NONE);
    assert_eq!(top(&h), 0.0);
    wheel(&mut h, vec2(0.0, 2.0), Modifiers::CTRL);
    assert_eq!((h.state().zoom, top(&h)), (2, 0.0));
    key(&mut h, Modifiers::NONE, Key::PageDown);
    assert!(top(&h) > 15.0);
    key(&mut h, Modifiers::NONE, Key::PageUp);
    assert_eq!((top(&h), h.state().t.v.primary().head), (0.0, 0));
    key(&mut h, Modifiers::CTRL, Key::End);
    let v = &h.state().t.v;
    let last = v.caches.frame.rows.last().unwrap();
    assert_eq!(last.row.line, 1000);
    assert!(last.y + 5.0 < 400.0);
    key(&mut h, Modifiers::CTRL, Key::ArrowUp);
    assert!(top(&h) < 1001.0 - 20.0);
}

#[test]
fn wrapping_moves_by_visual_rows() {
    let mut a = t("|");
    a.b = Buffer::from_bytes(("kelime ".repeat(60) + "\nson").into_bytes());
    a.o.word_wrap = true;
    let mut h = harness_for(a);
    let rows = |h: &H| {
        h.state()
            .t
            .v
            .caches
            .frame
            .rows
            .iter()
            .map(|r| r.row.r.clone())
            .collect::<Vec<_>>()
    };
    let r = rows(&h);
    assert!(r.len() > 5, "{r:?}");
    key(&mut h, Modifiers::NONE, Key::ArrowDown);
    assert_eq!(h.state().t.v.primary().head, r[1].start);
    key(&mut h, Modifiers::NONE, Key::End);
    assert_eq!(h.state().t.v.primary().head, r[1].end - 1);
    key(&mut h, Modifiers::NONE, Key::End);
    assert_eq!(h.state().t.v.primary().head, 420);
    let p = at(&h, 2, 3.0);
    click(&mut h, p, Modifiers::NONE);
    assert_eq!(h.state().t.v.primary().head, r[2].start + 3);
    key(&mut h, Modifiers::NONE, Key::Home);
    assert_eq!(h.state().t.v.primary().head, r[2].start);
}

#[test]
fn frame_work_is_bounded_for_many_lines() {
    let mut a = t("|");
    a.b = lines(2_000_000);
    a.o.minimap = true;
    a.v.matches = {
        let s = a.b.snapshot();
        (0..1_000_000)
            .map(|i| s.line_start(i * 2).unwrap())
            .map(|p| p..p + 3)
            .collect()
    };
    let mut h = harness_for(a);
    let check = |h: &H| {
        let st = h.state().t.v.caches.stats;
        assert!(st.rows <= 30 && st.rows > 10, "{st:?}");
        assert!(st.laid_bytes < 1000, "{st:?}");
        assert_eq!(h.state().t.v.caches.columns.scanned, 0);
    };
    check(&h);
    // Kaydırma çubuğunu ortaya sürükle.
    let bar = pos2(594.0, 5.0);
    button(&mut h, bar, Modifiers::NONE, true);
    h.event(Event::PointerMoved(pos2(594.0, 200.0)));
    h.step();
    button(&mut h, pos2(594.0, 200.0), Modifiers::NONE, false);
    check(&h);
    let s = h.state().t.b.snapshot();
    let line = s.line_of(h.state().t.v.state.scroll.top);
    assert!((800_000..1_200_000).contains(&line), "{line}");
    assert!(h.state().t.v.caches.ticks_len() <= 200);
    // Uzak konumda da tek satırlık kaydırma tam doğrudur.
    key(&mut h, Modifiers::CTRL, Key::ArrowDown);
    assert_eq!(s.line_of(h.state().t.v.state.scroll.top), line + 1);
    let b = &h.state().t.b;
    let mut v = h.state().t.v.clone();
    v.go_to_line(b, 1_999_999);
    h.state_mut().t.v = v;
    h.run_steps(2);
    check(&h);
    assert_eq!(
        h.state().t.v.caches.frame.rows.last().unwrap().row.line,
        2_000_000
    );
}

#[test]
fn frame_work_is_bounded_for_a_giant_line() {
    let n = 40 << 20;
    let mut a = t("|");
    a.b = Buffer::from_bytes(b"abc \tdefg ".repeat(n / 10));
    let len = a.b.snapshot().len();
    let mut h = harness_for(a);
    let check = |h: &H| {
        let c = &h.state().t.v.caches;
        assert!(c.stats.laid_bytes < 4000, "{:?}", c.stats);
        assert!(
            c.columns.scanned <= crate::columns::FRAME_BUDGET + 2048,
            "{}",
            c.columns.scanned
        );
    };
    check(&h);
    key(&mut h, Modifiers::NONE, Key::End);
    check(&h);
    let mut frames = 0;
    while h.state().t.v.caches.columns.starved {
        h.step();
        check(&h);
        frames += 1;
        let c = &h.state().t.v.caches.columns;
        assert!(frames < 200, "{} {}", c.scanned, c.budget);
    }
    assert_eq!(h.state().t.v.primary().head, len);
    text(&mut h, "son");
    h.run_steps(2);
    check(&h);
    // Sondaki düzenleme baştan taratmaz.
    assert!(h.state().t.v.caches.columns.scanned < 10_000);
    let r = &h.state().t.v.caches.frame.rows[0];
    assert_eq!(r.start + r.layout.len(), len + 3, "satır sonu görünmeli");
    // Aynı dev satır, kaydırma açıkken.
    h.state_mut().t.o.word_wrap = true;
    h.run_steps(2);
    check(&h);
    key(&mut h, Modifiers::NONE, Key::ArrowUp);
    text(&mut h, "x");
    check(&h);
    assert!(h.state().t.v.primary().head > len - 200);
}

#[test]
fn bytes_and_caches_stay_correct_after_edits() {
    let mut a = t("|");
    a.b = Buffer::from_bytes(b"a\xffb\0c\r\nx".to_vec());
    a.o.show_whitespace = true;
    let mut h = harness_for(a);
    // xFF ve NUL üçer hücre: 1+3+1+3.
    let p = at(&h, 0, 8.0);
    click(&mut h, p, Modifiers::NONE);
    assert_eq!(h.state().t.v.primary().head, 4);
    text(&mut h, "Z");
    let s = h.state().t.b.snapshot();
    assert_eq!(s.read(0..99), b"a\xffb\0Zc\r\nx");
}

#[test]
fn blink_only_when_focused() {
    let mut h = harness("a|");
    h.ctx.all_styles_mut(|s| s.visuals.text_cursor.blink = true);
    h.run_steps(5);
    let delay = |h: &H| h.output().viewport_output.values().next().unwrap().repaint_delay;
    let d = delay(&h);
    assert!(d.as_millis() > 20 && d.as_secs() < 2, "{d:?}");
    h.input_mut().focused = false;
    h.event(Event::WindowFocused(false));
    h.run_steps(5);
    assert!(delay(&h).as_secs() > 60, "{:?}", delay(&h));
}

#[test]
fn look_follows_the_options() {
    let mut h = harness("a|b\nc\nd");
    h.ctx.all_styles_mut(|s| s.visuals.text_cursor.blink = true);
    let rows = |h: &H| {
        h.state()
            .t
            .v
            .caches
            .frame
            .rows
            .iter()
            .map(|r| r.y)
            .collect::<Vec<_>>()
    };
    let normal = rows(&h);
    h.state_mut().t.o.line_height = 1.5;
    h.state_mut().t.o.caret_blink = false;
    h.run_steps(3);
    let tall = rows(&h);
    let ratio = (tall[1] - tall[0]) / (normal[1] - normal[0]);
    assert!((1.4..1.6).contains(&ratio), "{ratio}");
    let delay = h.output().viewport_output.values().next().unwrap().repaint_delay;
    assert!(delay.as_secs() > 60, "yanıp sönmeyen imleç yeniden çizim istemez");
    // Kalın imleç, geçerli satır rengi ve cetvel çizilir ya da çizilmez.
    let shapes = |h: &H| {
        let mut thick = 0;
        let mut line = 0;
        let mut ruler = 0;
        for s in &h.output().shapes {
            match &s.shape {
                egui::Shape::Rect(r) if r.fill == theme().caret && r.rect.width() == 3.0 => thick += 1,
                egui::Shape::Rect(r) if r.fill == theme().current_line => line += 1,
                egui::Shape::LineSegment { points: [a, b], .. } if a.x == b.x && b.y - a.y > 300.0 => {
                    ruler += 1
                }
                _ => {}
            }
        }
        (thick, line, ruler)
    };
    assert_eq!(shapes(&h), (0, 1, 0));
    let o = &mut h.state_mut().t.o;
    (o.caret_width, o.highlight_line, o.ruler) = (3.0, false, 20);
    h.run_steps(3);
    assert_eq!(shapes(&h), (1, 0, 1));
}

#[test]
fn indent_guides_mark_levels_and_the_active_block() {
    let mut h = harness("f {\n    if x {\n        a|\n\n        b\n    }\n}\n");
    // (x, kalınlık) başına satır sayısı
    let lines = |h: &H| {
        let mut n = std::collections::BTreeMap::new();
        for s in &h.output().shapes {
            if let egui::Shape::LineSegment {
                points: [a, b],
                stroke,
            } = &s.shape
                && a.x == b.x
                && b.y - a.y < 30.0
            {
                *n.entry((a.x.floor() as i32, stroke.width as i32)).or_insert(0) += 1;
            }
        }
        n.into_iter().map(|((_, w), n)| (w, n)).collect::<Vec<_>>()
    };
    // Dış blok ince, imlecin bloğu kalın.
    assert_eq!(lines(&h), [(1, 5), (2, 3)]);
    key(&mut h, Modifiers::CTRL, Key::Home);
    assert_eq!(lines(&h), [(2, 5), (1, 3)]);
    h.state_mut().t.o.indent_guides = false;
    h.run_steps(2);
    assert_eq!(lines(&h), []);
}

#[test]
fn accessibility_is_small() {
    let h = harness_for({
        let mut a = t("|");
        a.b = Buffer::from_bytes(vec![b'x'; 5 << 20]);
        a
    });
    let n = h.get_by_role(egui::accesskit::Role::MultilineTextInput);
    assert_eq!(n.accesskit_node().value().unwrap().len(), 512);
    assert_eq!(n.accesskit_node().label().as_deref(), Some("Editor"));
}

#[test]
fn split_views_share_focus_and_follow_edits() {
    let a = t("bir\niki|\nüç");
    let second = a.v.clone();
    let mut h = Harness::builder().with_size(vec2(800.0, 300.0)).build_ui_state(
        |ui, (a, v2): &mut (T, crate::EditorView)| {
            ui.columns(2, |c| {
                a.v.track_edits(true);
                a.v.ui(&mut c[0], &mut a.b, &mut a.hl, &theme(), &a.o);
                for e in a.v.take_edits() {
                    v2.rebase(&e);
                }
                v2.ui(&mut c[1], &mut a.b, &mut a.hl, &theme(), &a.o);
            });
        },
        (a, second),
    );
    h.run_steps(3);
    h.state_mut().0.v.set_selections(vec![Selection::caret(0)]);
    h.event(Event::Text("yy".into()));
    h.run_steps(2);
    let (a, v2) = h.state();
    assert_eq!(a.show(), "yy|bir\niki\nüç", "yalnız odaktaki görünüm yazar");
    assert_eq!(v2.primary().head, 9);
    assert!(!h.output().shapes.is_empty());
}

#[test]
fn proportional_font_hit_testing() {
    let mut a = t("|iiiiWWWW");
    a.o.font = egui::FontId::proportional(20.0);
    let mut h = harness_for(a);
    let v = &h.state().t.v;
    let r = &v.caches.frame.rows[0];
    let p = pos2(v.caches.text_left() + r.layout.x_of(6) + 1.0, r.y + 5.0);
    click(&mut h, p, Modifiers::NONE);
    assert_eq!(show(&h), "iiiiWW|WW");
    h.state_mut().t.exec(Command::SelectAll);
    h.step();
}

#[test]
fn works_while_the_index_is_being_built() {
    let path = std::env::temp_dir().join(format!("rp-editor-index-{}.txt", std::process::id()));
    let line = "0123456789 abcdefghij\r\n";
    std::fs::write(&path, line.repeat(6_000_000)).unwrap();
    let mut a = t("|");
    a.b = rp_text::open(&path, None).unwrap().buffer;
    a.v.go_to_line(&a.b, 5_000_000);
    let mut h = harness_for(a);
    let mut unready = 0;
    let start = std::time::Instant::now();
    while !h.state().t.b.snapshot().index_ready() {
        // Düzenleme reddedilse de görünüm tutarlı kalır.
        text(&mut h, "x");
        let ready = h.state().t.b.snapshot().index_ready();
        assert!(h.state().out.rejected || ready);
        h.event(Event::Paste("x".into()));
        h.step();
        assert!(h.state().out.rejected || h.state().t.b.snapshot().index_ready());
        key(&mut h, Modifiers::NONE, Key::ArrowDown);
        assert!(!h.state().out.rejected);
        let c = &h.state().t.v.caches;
        assert!(c.stats.laid_bytes < 4000 && c.stats.rows > 10, "{:?}", c.stats);
        unready += 1;
        assert!(start.elapsed().as_secs() < 60);
    }
    println!("indeks sürerken {unready} tur");
    // Bekleyen satıra gidiş, araya giren tuşlarla iptal olmadıysa da konum geçerlidir.
    let v = &mut h.state_mut().t;
    v.v.go_to_line(&v.b, 5_000_000);
    h.run_steps(3);
    let t = &h.state().t;
    assert_eq!(t.v.caret_position(&t.b, 4), (5_000_000, 0));
    text(&mut h, "x");
    let t = &h.state().t;
    assert!(!h.state().out.rejected);
    assert_eq!(t.v.caret_position(&t.b, 4), (5_000_000, 1));
    drop(h);
    std::fs::remove_file(&path).unwrap();
}

/// Çoklu imleçle yazma ve silme, editör yolunda tek adımda geri alınır.
#[test]
fn multi_caret_run_is_one_undo_step() {
    fn doc(h: &H) -> String {
        let s = h.state().t.b.snapshot();
        String::from_utf8(s.read(0..s.len())).unwrap()
    }
    let mut h = harness("aa\nbb\ncc");
    let carets = [2, 5, 8].map(Selection::caret).to_vec();
    h.state_mut().t.v.set_selections(carets.clone());
    for c in ["x", "ş", "z"] {
        text(&mut h, c);
    }
    assert_eq!(doc(&h), "aaxşz\nbbxşz\nccxşz");
    key(&mut h, Modifiers::CTRL, Key::Z);
    assert_eq!(doc(&h), "aa\nbb\ncc");
    assert_eq!(h.state().t.v.selections(), carets);
    key(&mut h, Modifiers::CTRL, Key::Y);
    assert_eq!(doc(&h), "aaxşz\nbbxşz\nccxşz");
    for _ in 0..3 {
        key(&mut h, Modifiers::NONE, Key::Backspace);
    }
    assert_eq!(doc(&h), "aa\nbb\ncc");
    key(&mut h, Modifiers::CTRL, Key::Z);
    assert_eq!(doc(&h), "aaxşz\nbbxşz\nccxşz");
}

fn rust_source(bytes: usize) -> Buffer {
    let mut s = String::from("/* baş\n açıklama */\n");
    let mut i = 0;
    while s.len() < bytes {
        s += &format!(
            "/// Belge {i}\nfn işlev_{i}(a: usize) -> String {{\n    let s = \"metin {i}\\n\"; // yorum\n    if a > {i} {{ return format!(\"{{s}}\"); }}\n    s.to_owned()\n}}\n\n"
        );
        i += 1;
    }
    Buffer::from_bytes(s.into_bytes())
}

fn rust_doc(b: Buffer) -> T {
    let mut a = t("|");
    a.b = b;
    a.hl = rp_syntax::Highlighter::new(rp_syntax::detect(Some(std::path::Path::new("a.rs")), ""));
    assert_eq!(a.hl.language().name, "Rust");
    a
}

/// Ekrandaki satırların renkli parça sayısı.
fn colour_runs(h: &H) -> Vec<usize> {
    h.state()
        .t
        .v
        .caches
        .frame
        .rows
        .iter()
        .map(|r| r.layout.color_runs())
        .collect()
}

fn delay(h: &H) -> std::time::Duration {
    let views = h.output().viewport_output.values();
    views.map(|v| v.repaint_delay).min().unwrap()
}

/// Bekleyen iş (renklendirme) bitene kadar çizer.
fn settle(h: &mut H) {
    let mut n = 0;
    while delay(h).is_zero() {
        h.step();
        n += 1;
        assert!(n < 20_000, "renklendirme bitmiyor");
    }
}

#[test]
fn real_highlighter_colours_while_typing_and_scrolling() {
    let mut h = harness_for(rust_doc(rust_source(300_000)));
    settle(&mut h);
    // 4. satır (dizin 3): `fn işlev_0(...) -> String {`
    assert!(colour_runs(&h)[3] > 3, "{:?}", colour_runs(&h));
    let comment = colour_runs(&h)[5];
    assert!(comment > 3);
    // Üst satırda açılan blok yorum görünümdeki her şeyi tek renge çevirir.
    let p = h.state().t.b.snapshot().line_start(2).unwrap();
    h.state_mut().t.v.set_selections(vec![Selection::caret(p)]);
    text(&mut h, "/*");
    settle(&mut h);
    assert!(
        colour_runs(&h)[3..10].iter().all(|n| *n <= 1),
        "{:?}",
        colour_runs(&h)
    );
    key(&mut h, Modifiers::CTRL, Key::Z);
    settle(&mut h);
    assert_eq!(colour_runs(&h)[5], comment);
    key(&mut h, Modifiers::CTRL, Key::End);
    settle(&mut h);
    assert!(colour_runs(&h).iter().any(|n| *n > 3));
    key(&mut h, Modifiers::NONE, Key::PageUp);
    text(&mut h, "let x = 1; // ı");
    settle(&mut h);
    assert!(colour_runs(&h).iter().any(|n| *n > 3));
}

/// Minimap açıkken boşta yalnız imleç geçişlerinde çizilir ve hiçbir şey yeniden kurulmaz.
#[test]
fn idle_frames_reuse_everything() {
    let mut a = rust_doc(rust_source(20_000));
    a.o.minimap = true;
    a.v.matches = vec![10..12, 5000..5010];
    let mut h = harness_for(a);
    h.ctx.all_styles_mut(|s| s.visuals.text_cursor.blink = true);
    settle(&mut h);
    h.run_steps(30);
    let before = h.state().t.v.caches.builds();
    // 10 sn boyunca gerçek döngünün çizeceği kareler: istenen süre dolunca bir kare.
    let (mut painted, mut due) = (0, 0.0);
    for i in 0..600 {
        h.step();
        let now = i as f64 / 60.0;
        if now + 1e-6 >= due {
            painted += 1;
            due = now + delay(&h).as_secs_f64();
        }
    }
    assert_eq!(h.state().t.v.caches.builds(), before);
    assert!((15..=25).contains(&painted), "{painted}");
}

#[test]
fn visible_range_is_bounded_and_follows_edits() {
    assert_eq!(t("a|").v.visible_range(), 0..0);
    let h = harness("ab\nşç");
    assert_eq!(h.state().t.v.visible_range(), 0..7);

    let mut h = harness(&"satır\n".repeat(1000));
    key(&mut h, Modifiers::CTRL, Key::End);
    let App { t: a, .. } = h.state_mut();
    let (len, r) = (a.b.snapshot().len(), a.v.visible_range());
    assert!(r.end == len && r.start > len / 2, "{r:?}");
    // Çizimden önce: silme, büyük ekleme ve başka görünümden kaydırma.
    a.exec(Command::SelectAll);
    a.exec(Command::Cut);
    assert_eq!(a.v.visible_range(), 0..0);
    a.paste(&"x".repeat(1 << 20));
    let r = a.v.visible_range();
    assert!(r.len() <= 64 * 1024 && r.end <= 1 << 20, "{r:?}");
    a.v.rebase_spans(&[crate::EditSpan {
        range: 0..1 << 20,
        inserted: 3,
        ends_line: false,
    }]);
    assert!(a.v.visible_range().end <= 3);

    // Uzun satır, çok baytlı karakterlerle, ortasında; altında kısa satırlar.
    let long = format!("ilk\n{}\nson\nsatır", "ğ".repeat(4 << 20));
    let mut h = harness(&long);
    let tail = long.len() - "son\nsatır".len();
    let v = h.state().t.v.visible_ranges().to_vec();
    assert_eq!(v.len(), 2, "{v:?}");
    assert!(v[0].start == 0 && v[0].end < 10_000);
    assert_eq!(v[1], tail..long.len());
    assert_eq!(h.state().t.v.visible_range(), v[0]);
    h.state_mut()
        .t
        .v
        .set_selections(vec![Selection::caret(4 + (4 << 20))]);
    h.run_steps(3);
    let v = h.state().t.v.visible_ranges();
    assert!(v.iter().any(|r| r.contains(&(4 + (4 << 20)))), "{v:?}");
    for r in v {
        assert!(r.len() < 10_000);
        assert!(long.is_char_boundary(r.start) && long.is_char_boundary(r.end));
    }
}

/// Ölçüm: `cargo test --release -p rp-editor perf_report -- --ignored --nocapture`
#[test]
#[ignore = "ölçüm"]
fn perf_report() {
    // Satır içi sınırının hemen altı: en pahalı girinti komutu.
    let mut a = rust_doc(Buffer::from_bytes("    let x = 1;\n".repeat(49_000).into_bytes()));
    a.exec(Command::SelectAll);
    for c in [Command::Indent, Command::Outdent] {
        let time = std::time::Instant::now();
        assert!(a.exec(c));
        println!("{c:?} 49 bin satır: {:.2} ms", time.elapsed().as_secs_f64() * 1e3);
    }
    fn frame(h: &mut H, worst: &mut Vec<f64>) {
        let t = std::time::Instant::now();
        h.step();
        let ui = t.elapsed().as_secs_f64() * 1e3;
        let shapes = h.output().shapes.clone();
        let t = std::time::Instant::now();
        std::hint::black_box(h.ctx.tessellate(shapes, 1.0));
        worst.push(ui + t.elapsed().as_secs_f64() * 1e3);
    }
    fn report(name: &str, mut v: Vec<f64>) {
        v.sort_by(f64::total_cmp);
        let p = |q: f64| v[((v.len() - 1) as f64 * q) as usize];
        println!(
            "{name}: {} kare, ortanca {:.2} ms, p99 {:.2} ms, en kötü {:.2} ms",
            v.len(),
            p(0.5),
            p(0.99),
            p(1.0)
        );
    }
    let big = |minimap: bool, b: Buffer| {
        let mut a = rust_doc(b);
        a.o.minimap = minimap;
        let mut h = harness_for(a);
        h.set_size(vec2(1600.0, 1000.0));
        h.run_steps(2);
        h
    };
    for minimap in [false, true] {
        let tag = if minimap { "minimap" } else { "sade" };
        let code: String = (0..1_000_000)
            .map(|i| format!("    let x{i} = call({i}); // n\n"))
            .collect();
        let mut h = big(minimap, Buffer::from_bytes(code.into_bytes()));
        h.hover_at(pos2(500.0, 300.0));
        h.step();
        let mut v = vec![];
        for _ in 0..200 {
            h.event(Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0.0, -5.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: Modifiers::NONE,
            });
            frame(&mut h, &mut v);
        }
        report(&format!("1M satır tekerlek ({tag})"), v);
        let mut v = vec![];
        let bar = |y: f32| pos2(1594.0, y);
        button(&mut h, bar(5.0), Modifiers::NONE, true);
        for i in 0..200 {
            h.event(Event::PointerMoved(bar(5.0 + i as f32 * 4.5)));
            frame(&mut h, &mut v);
        }
        button(&mut h, bar(900.0), Modifiers::NONE, false);
        report(&format!("1M satır çubuk sürükleme ({tag})"), v);

        let mut h = big(minimap, rust_source(3 << 20));
        let mut v = vec![];
        h.key_down_modifiers(Modifiers::CTRL, Key::End);
        frame(&mut h, &mut v);
        for i in 0..150 {
            h.event(Event::Text(if i % 20 == 19 { ";" } else { "x" }.into()));
            frame(&mut h, &mut v);
            if i == 149 {
                let busy = h
                    .output()
                    .viewport_output
                    .values()
                    .any(|v| v.repaint_delay.is_zero());
                println!("yazma sonunda renkler sürüyor mu: {busy}");
            }
        }
        report(&format!("3 MB Rust sonunda yazma ({tag})"), v);
        settle(&mut h);
        let mut v = vec![];
        for _ in 0..200 {
            frame(&mut h, &mut v);
        }
        report(&format!("boşta kare ({tag})"), v);
    }
}

mod compare {
    use super::*;
    use crate::{DiffKind, DiffLayer, sync_scroll};
    use std::sync::Arc;

    type Last = Option<(f64, f64)>;
    type Pair = Harness<'static, (T, T, Last)>;

    /// Sağda 10. satırdan önce `added` satır fazla.
    fn pair(lines: usize, added: usize) -> Pair {
        let body = |r: std::ops::Range<usize>| r.map(|i| format!("satır {i}\n")).collect::<String>();
        let (mut a, mut b) = (
            t(&body(0..lines)),
            t(&format!(
                "{}{}{}",
                body(0..10),
                "yeni\n".repeat(added),
                body(10..lines)
            )),
        );
        let (mut l, mut r) = (DiffLayer::default(), DiffLayer::default());
        l.gap(10, added);
        r.mark(10..10 + added, DiffKind::Added);
        a.v.set_diff(Some(Arc::new(l)));
        b.v.set_diff(Some(Arc::new(r)));
        let mut h = Harness::builder()
            .with_size(vec2(900.0, 400.0))
            .with_step_dt(1.0 / 60.0)
            .allow_missing_glyphs()
            .build_ui_state(
                |ui, (a, b, last): &mut (T, T, Last)| {
                    let full = ui.available_rect_before_wrap();
                    let (x, y) = full.split_left_right_at_fraction(0.5);
                    for (i, rect) in [x, y].into_iter().enumerate() {
                        let T { v, b: buf, hl, o, .. } = if i == 0 { &mut *a } else { &mut *b };
                        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                            v.ui(ui, buf, hl, &theme(), o)
                        });
                        let (sa, sb) = (a.b.snapshot(), b.b.snapshot());
                        if sync_scroll([(&mut a.v, &sa), (&mut b.v, &sb)], 0, last) {
                            ui.ctx().request_repaint();
                        }
                    }
                },
                (a, b, None),
            );
        h.run_steps(3);
        h
    }

    /// Görünen satırların (metin, y) listesi.
    fn rows(t: &T) -> Vec<(String, f32)> {
        let s = t.b.snapshot();
        let f = &t.v.caches.frame.rows;
        f.iter()
            .filter(|r| (0.0..400.0).contains(&r.y))
            .map(|r| (String::from_utf8(s.read(r.row.r.clone())).unwrap(), r.y))
            .collect()
    }

    /// Ortak satırlar iki tarafta aynı yükseklikte.
    fn aligned(h: &Pair) -> usize {
        let (a, b, _) = h.state();
        let right = rows(b);
        let mut n = 0;
        for (text, y) in rows(a) {
            if text.starts_with("satır")
                && let Some(r) = right.iter().find(|r| r.0 == text)
            {
                assert!((r.1 - y).abs() < 1.1, "{text}: {y} {}", r.1);
                n += 1;
            }
        }
        n
    }

    fn wheel(h: &mut Pair, x: f32, dy: f32) {
        h.event(Event::PointerMoved(pos2(x, 200.0)));
        h.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, dy),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        });
        h.run_steps(30);
    }

    #[test]
    fn common_lines_stay_level_on_both_sides() {
        let mut h = pair(200, 7);
        assert!(aligned(&h) > 10);
        for (x, dy) in [
            (100.0, -130.0),
            (700.0, -200.0),
            (100.0, -900.0),
            (700.0, 500.0),
            (700.0, 9000.0),
        ] {
            wheel(&mut h, x, dy);
            assert!(aligned(&h) > 10, "{x} {dy}");
        }
        assert_eq!(h.state().0.v.state.scroll.top, 0);
        // Sonda da birlikte dururlar.
        wheel(&mut h, 100.0, -9000.0);
        assert!(aligned(&h) > 10);
        assert_eq!(rows(&h.state().1).last().unwrap().0, "");
    }

    #[test]
    fn long_gap_fills_the_view() {
        let mut h = pair(60, 500);
        wheel(&mut h, 700.0, -3000.0);
        let (a, b, _) = h.state();
        assert_eq!(rows(a), []);
        assert!(rows(b).iter().all(|r| r.0 == "yeni"));
        // Boşluğa tıklamak komşu satıra gider, çökmez.
        h.event(Event::PointerMoved(pos2(100.0, 200.0)));
        for pressed in [true, false] {
            h.event(Event::PointerButton {
                pos: pos2(100.0, 200.0),
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        h.run_steps(3);
        assert_eq!(h.state().0.b.snapshot().line_of(h.state().0.v.primary().head), 10);
    }

    #[test]
    fn going_to_a_line_moves_both() {
        let mut h = pair(400, 30);
        let (a, _, _) = h.state_mut();
        a.v.go_to_line(&a.b, 300);
        h.run_steps(4);
        assert!(aligned(&h) > 10);
        assert!(rows(&h.state().1).iter().any(|r| r.0 == "satır 300"));
        // Katman kalkınca tek görünüm eski sınırlarına döner.
        let (a, b, _) = h.state_mut();
        a.v.set_diff(None);
        b.v.set_diff(None);
        h.run_steps(3);
        let sc = h.state().0.v.state.scroll;
        assert!((0.0..1.0).contains(&sc.frac));
    }

    #[test]
    fn icons_next_to_the_line_numbers_tell_the_kind() {
        let mut h = pair(200, 2);
        let mut d = DiffLayer::default();
        d.mark(1..2, DiffKind::Changed);
        d.mark(3..5, DiffKind::Removed);
        d.mark(6..7, DiffKind::Added);
        h.state_mut().1.v.set_diff(Some(Arc::new(d)));
        h.run_steps(3);
        // (çizgi, daire) sayısı; simgeler metnin solunda, kendi satırlarının ortasındadır.
        let count = |h: &Pair, k: DiffKind| {
            let color = theme().diff.ticks[k as usize];
            let left = h.state().1.v.caches.frame.text_left;
            let (mut lines, mut dots) = (0, 0);
            for s in &h.output().shapes {
                match &s.shape {
                    egui::Shape::LineSegment { points, stroke } if stroke.color == color => {
                        assert!(points.iter().all(|p| p.x < left && p.x > left - 24.0));
                        lines += 1;
                    }
                    egui::Shape::Circle(c) if c.fill == color => {
                        assert!(c.center.x < left);
                        dots += 1;
                    }
                    _ => {}
                }
            }
            (lines, dots)
        };
        assert_eq!(count(&h, DiffKind::Changed), (0, 1));
        assert_eq!(count(&h, DiffKind::Removed), (2, 0));
        assert_eq!(count(&h, DiffKind::Added), (2, 0));
        // Karşılaştırma bitince yer de kalkar.
        let left = h.state().1.v.caches.frame.text_left;
        h.state_mut().1.v.set_diff(None);
        h.run_steps(3);
        assert!(h.state().1.v.caches.frame.text_left <= left);
    }

    #[test]
    fn minimap_shows_the_differences() {
        let mut h = pair(200, 7);
        let color = theme().diff.ticks[DiffKind::Added as usize].gamma_multiply(0.6);
        let bands = |h: &Pair| {
            let shapes = h.output().shapes.iter();
            let rects = shapes.filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.fill == color => Some(r.rect),
                _ => None,
            });
            rects.collect::<Vec<_>>()
        };
        assert_eq!(bands(&h), []);
        h.state_mut().1.o.minimap = true;
        h.run_steps(3);
        let b = bands(&h);
        assert_eq!(b.len(), 1);
        // 8 piksel kenar payı + 10 satır.
        assert_eq!((b[0].height(), b[0].top().round()), (14.0, 28.0));
    }

    #[test]
    fn diff_marks_reach_the_scroll_bar() {
        let h = pair(200, 40);
        assert!(h.state().1.v.caches.ticks.diff_len() > 10);
        assert_eq!(h.state().0.v.caches.ticks.diff_len(), 0);
    }
}

const BLOCKS: &str = "f {\n    if x {\n        a\n    }\n    c\n}\nz\n";

/// Ekrandaki belge satırları.
fn shown(h: &H) -> Vec<usize> {
    let rows = &h.state().t.v.caches.frame.rows;
    rows.iter().map(|r| r.row.line).collect()
}

fn exec(h: &mut H, cmd: Command) {
    let ctx = h.ctx.clone();
    let T { v, b, hl, o, .. } = &mut h.state_mut().t;
    v.exec(&ctx, cmd, b, hl, o);
    h.run_steps(2);
}

#[test]
fn folding_hides_lines_and_arrows_step_over() {
    let mut h = harness(BLOCKS);
    exec(&mut h, Command::ToggleFold);
    assert_eq!(shown(&h), [0, 5, 6, 7]);
    key(&mut h, Modifiers::NONE, Key::ArrowDown);
    assert_eq!(show(&h), BLOCKS.replace("\n}", "\n|}"));
    key(&mut h, Modifiers::NONE, Key::ArrowLeft);
    assert_eq!(show(&h), BLOCKS.replacen("{\n", "{|\n", 1));
    key(&mut h, Modifiers::NONE, Key::ArrowRight);
    assert_eq!(shown(&h), [0, 5, 6, 7]);
    // İçine gidilen blok açılır.
    let caret = Selection::caret(BLOCKS.find("a\n").unwrap());
    h.state_mut().t.v.set_selections(vec![caret]);
    h.run_steps(2);
    assert_eq!(shown(&h).len(), 8);
    exec(&mut h, Command::ToggleFold);
    assert_eq!(shown(&h), [0, 1, 3, 4, 5, 6, 7]);
    exec(&mut h, Command::FoldAll);
    assert_eq!(shown(&h), [0, 5, 6, 7]);
    exec(&mut h, Command::UnfoldAll);
    assert_eq!(shown(&h).len(), 8);
}

#[test]
fn folds_follow_edits() {
    let mut h = harness(BLOCKS);
    exec(&mut h, Command::ToggleFold);
    // Üstüne satır eklenince blok satırıyla kayar.
    h.state_mut().t.v.set_selections(vec![Selection::caret(0)]);
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(shown(&h), [0, 1, 6, 7, 8]);
    // Başlığın sonunda Enter: yazılan satır görünür olmalı.
    let end = h.state().t.b.snapshot().line_range(1).unwrap().end;
    h.state_mut().t.v.set_selections(vec![Selection::caret(end)]);
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(shown(&h).len(), 10);
}

#[test]
fn clicking_the_arrow_and_the_box_toggles() {
    let mut h = harness(BLOCKS);
    let y = at(&h, 0, 0.0).y;
    let left = h.state().t.v.caches.text_left();
    let before = show(&h);
    // Ok, işaretçi kenara gelince çizilir.
    h.event(Event::PointerMoved(pos2(left - 8.0, y)));
    h.run_steps(2);
    click(&mut h, pos2(left - 8.0, y), Modifiers::NONE);
    h.run_steps(2);
    assert_eq!((shown(&h), show(&h)), (vec![0, 5, 6, 7], before));
    let dots = h.state().t.v.caches.frame.dots[0].0.center();
    click(&mut h, dots, Modifiers::NONE);
    h.run_steps(2);
    assert_eq!(shown(&h).len(), 8);
}

#[test]
fn a_filter_shows_and_copies_only_its_lines() {
    let mut doc = t("");
    doc.b = lines(100_000);
    let mut h = harness_for(doc);
    let some = (0..100_000).filter(|i| i % 1000 == 7);
    h.state_mut()
        .t
        .v
        .set_filter(Some(crate::Hidden::except(some).into()));
    h.run_steps(3);
    assert_eq!(shown(&h)[..3], [7, 1007, 2007]);
    assert!(h.state().t.v.caches.stats.laid_bytes < 2000);
    h.state_mut().t.v.scroll_to_end();
    h.run_steps(3);
    assert_eq!(shown(&h).last(), Some(&99_007));
    exec(&mut h, Command::SelectAll);
    let ctx = h.ctx.clone();
    let T { v, b, o, .. } = &mut h.state_mut().t;
    v.copy(&ctx, b, o);
    let copied = ctx.output(|out| match &out.commands[..] {
        [egui::OutputCommand::CopyText(t)] => t.clone(),
        _ => panic!(),
    });
    assert_eq!(copied.lines().count(), 100);
    assert!(copied.starts_with("satır 7\nsatır 1007\n"));
}
