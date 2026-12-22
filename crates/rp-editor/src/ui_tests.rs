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
        token: |_| Color32::LIGHT_BLUE,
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
    assert_eq!(h.state().left.iter().filter(pressed).count(), ours.len() + 2);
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
        key(&mut h, Modifiers::NONE, Key::ArrowDown);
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
