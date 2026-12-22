use super::*;
use crate::{TokenKind, detect};
use proptest::prelude::*;
use rp_text::Buffer;
use std::path::Path;

fn lang(file: &str) -> Language {
    detect(Some(Path::new(file)), "")
}

/// Baştan sona, önbelleksiz ayrıştırma.
fn full(language: Language, s: &Snapshot) -> Vec<Vec<Span>> {
    let mut parser = Parser::new(language).unwrap();
    let mut state = parser.initial.clone();
    (0..s.line_count())
        .map(|line| {
            let bytes = s.read(s.line_range(line).unwrap());
            let (end, spans) = parser.line(&state, &bytes, None).unwrap();
            state = end;
            spans
        })
        .collect()
}

fn settle(
    h: &mut Highlighter,
    s: &Snapshot,
    lines: Range<usize>,
    budget: Duration,
) -> (Vec<Vec<Span>>, usize) {
    for calls in 1..200_000 {
        let (spans, pending) = h.highlight(s, lines.clone(), budget);
        assert_eq!(spans.len(), lines.len());
        if !pending {
            return (spans, calls);
        }
    }
    panic!("sonuç kesinleşmedi");
}

/// Denetim noktaları ve önbellek satır başlarıyla uyumlu olmalı.
fn check(h: &Highlighter, s: &Snapshot) {
    assert_eq!((h.checkpoints[0].line, h.checkpoints[0].byte), (0, 0));
    assert!(h.checkpoints.windows(2).all(|w| w[0].line < w[1].line));
    for cp in &h.checkpoints {
        assert_eq!(s.line_start(cp.line), Some(cp.byte));
    }
    for (line, c) in &h.cache {
        assert_eq!(s.line_start(*line), Some(c.byte));
        assert_eq!(s.line_start(line + 1), c.has_next.then_some(c.byte + c.len));
    }
}

fn small_limits() -> Limits {
    Limits {
        lines: 4,
        far: 40,
        max_checkpoints: 12,
        max_cached_lines: 20,
        ..LIMITS
    }
}

fn with_limits(language: Language, limits: Limits) -> Highlighter {
    let mut h = Highlighter::new(language);
    h.limits = limits;
    h.spacing = limits.lines;
    h
}

fn pieces(file: &str) -> Vec<&'static str> {
    match file {
        "a.rs" => vec![
            "/*",
            "*/",
            "\"",
            "r#\"",
            "\"#",
            "\n",
            "\r\n",
            "fn a() {",
            "}",
            "// x",
            "let b = 1;",
            "\\",
        ],
        "a.py" => vec![
            "\"\"\"",
            "'''",
            "\n",
            "\r\n",
            "def f(a):",
            "    x = 1",
            "# c",
            "(",
            ")",
            "f\"{a}\"",
            "\\",
        ],
        "a.html" => vec![
            "<!--",
            "-->",
            "<script>",
            "</script>",
            "\n",
            "/*",
            "*/",
            "`",
            "<b a=\"",
            "\">",
            "var x;",
            "\u{11f}",
        ],
        _ => vec![
            "<#",
            "#>",
            "@\"\n",
            "\n\"@",
            "\"",
            "$(",
            ")",
            "$x",
            "\n",
            "\r\n",
            "Get-Item -Path 1",
        ],
    }
}

type Change = (
    Vec<(prop::sample::Index, usize, Vec<prop::sample::Index>)>,
    prop::sample::Index,
    bool,
);

fn changes() -> impl Strategy<Value = (Vec<prop::sample::Index>, Vec<Change>)> {
    use prop::sample::Index;
    let words = prop::collection::vec(any::<Index>(), 0..5);
    let edit = (any::<Index>(), 0usize..12, words);
    let change = (prop::collection::vec(edit, 1..5), any::<Index>(), any::<bool>());
    (
        prop::collection::vec(any::<Index>(), 0..200),
        prop::collection::vec(change, 1..7),
    )
}

fn incremental_equals_full(file: &str, text: &[prop::sample::Index], steps: &[Change], limits: Limits) {
    let words = pieces(file);
    let build = |ix: &[prop::sample::Index]| ix.iter().map(|i| *i.get(&words)).collect::<String>();
    let language = lang(file);
    let mut buffer = Buffer::from_bytes(build(text).into_bytes());
    let mut h = with_limits(language, limits);
    let exact = limits.large == LIMITS.large;
    settle(&mut h, &buffer.snapshot(), 0..5, Duration::MAX);
    for (edits, view, finish) in steps {
        let before = buffer.snapshot();
        let mut edits: Vec<Edit> = edits
            .iter()
            .map(|(at, len, words)| {
                let start = at.index(before.len() + 1);
                Edit {
                    range: start..(start + len).min(before.len()),
                    insert: build(words).into_bytes(),
                }
            })
            .collect();
        edits.sort_by_key(|e| e.range.start);
        edits.dedup_by(|b, a| b.range.start < a.range.end || b.range.start == a.range.start);
        buffer.edit(&edits, &[], &[], false).unwrap();
        let s = buffer.snapshot();
        h.edited(&before, &edits, &s);
        check(&h, &s);
        let start = view.index(s.line_count());
        let lines = start..start + 9;
        if *finish {
            let (spans, _) = settle(&mut h, &s, lines.clone(), Duration::ZERO);
            let expected = if exact { full(language, &s) } else { vec![] };
            for (line, spans) in lines.zip(spans).filter(|_| exact) {
                assert_eq!(
                    spans,
                    expected.get(line).cloned().unwrap_or_default(),
                    "satır {line}"
                );
            }
        } else {
            h.highlight(&s, lines, Duration::ZERO);
        }
        check(&h, &s);
    }
    let s = buffer.snapshot();
    // Belge başından başlayan görünüm büyük belgede de kesindir.
    let (spans, _) = settle(&mut h, &s, 0..s.line_count(), Duration::MAX);
    assert_eq!(spans, full(language, &s));
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]
    #[test]
    fn incremental_rust((text, steps) in changes()) {
        incremental_equals_full("a.rs", &text, &steps, small_limits());
    }
    #[test]
    fn incremental_python((text, steps) in changes()) {
        incremental_equals_full("a.py", &text, &steps, small_limits());
    }
    #[test]
    fn incremental_html((text, steps) in changes()) {
        incremental_equals_full("a.html", &text, &steps, small_limits());
    }
    #[test]
    fn incremental_powershell((text, steps) in changes()) {
        incremental_equals_full("a.ps1", &text, &steps, small_limits());
    }
    #[test]
    fn large_mode_stays_consistent((text, steps) in changes()) {
        incremental_equals_full("a.rs", &text, &steps, Limits { large: 150, ..small_limits() });
    }
    #[test]
    fn any_bytes_are_covered(line in prop::collection::vec(any::<u8>(), 0..80), file in 0usize..5) {
        let file = ["a.rs", "a.json", "a.md", "a.php", "a.sh"][file];
        let line: Vec<u8> = line.into_iter().filter(|b| *b != b'\n').collect();
        let mut parser = Parser::new(lang(file)).unwrap();
        let start = parser.initial.clone();
        let (_, spans) = parser.line(&start, &line, None).unwrap();
        let mut at = 0;
        for s in &spans {
            prop_assert_eq!(s.range.start, at);
            prop_assert!(s.range.end > at);
            at = s.range.end;
        }
        prop_assert_eq!(at, line.len());
        prop_assert!(spans.windows(2).all(|w| w[0].kind != w[1].kind));
    }
}

#[test]
fn undo_and_redo_stay_exact() {
    let language = lang("a.rs");
    let mut buffer = Buffer::from_bytes("fn a() {}\n".repeat(50).into_bytes());
    let mut h = with_limits(language, small_limits());
    settle(&mut h, &buffer.snapshot(), 0..50, Duration::MAX);
    let edit = [Edit {
        range: 100..100,
        insert: b"/*\n".to_vec(),
    }];
    let before = buffer.snapshot();
    buffer.edit(&edit, &[], &[], false).unwrap();
    h.edited(&before, &edit, &buffer.snapshot());
    for undo in [true, false, true] {
        let before = buffer.snapshot();
        let out = if undo { buffer.undo() } else { buffer.redo() }.unwrap();
        let s = buffer.snapshot();
        h.edited(&before, &out.edits, &s);
        check(&h, &s);
        assert_eq!(
            settle(&mut h, &s, 0..52, Duration::ZERO).0[..50],
            full(language, &s)[..50]
        );
    }
}

#[test]
fn unseen_change_resets() {
    let mut buffer = Buffer::from_bytes(b"fn a() {}\n".to_vec());
    let mut h = Highlighter::new(lang("a.rs"));
    settle(&mut h, &buffer.snapshot(), 0..1, Duration::MAX);
    let edit = [Edit {
        range: 0..0,
        insert: b"//".to_vec(),
    }];
    buffer.edit(&edit, &[], &[], false).unwrap();
    let (spans, _) = settle(&mut h, &buffer.snapshot(), 0..1, Duration::MAX);
    assert_eq!(
        spans[0],
        [Span {
            range: 0..11,
            kind: TokenKind::Comment
        }]
    );
}

#[test]
fn edit_converges_without_reparsing_the_rest() {
    let mut buffer = Buffer::from_bytes("let a = 1;\n".repeat(5000).into_bytes());
    let mut h = Highlighter::new(lang("a.rs"));
    let before = buffer.snapshot();
    settle(&mut h, &before, 4900..4950, Duration::MAX);
    let edit = [Edit {
        range: 0..0,
        insert: b"x\n".to_vec(),
    }];
    buffer.edit(&edit, &[], &[], false).unwrap();
    let s = buffer.snapshot();
    h.edited(&before, &edit, &s);
    // Sıfır bütçede çağrı başına bir satır ayrışır: yalnızca ilk bölüm (~65 satır) yinelenmeli.
    let (_, calls) = settle(&mut h, &s, 4901..4951, Duration::ZERO);
    assert!(calls <= LIMITS.lines + 3, "{calls} çağrı");
}

#[test]
fn zero_budget_progresses_and_unfinished_lines_are_empty() {
    let s = Buffer::from_bytes("let a = 1;\n".repeat(200).into_bytes()).snapshot();
    let mut h = Highlighter::new(lang("a.rs"));
    let (spans, pending) = h.highlight(&s, 0..20, Duration::ZERO);
    assert!(pending && !spans[0].is_empty() && spans[1..].iter().all(Vec::is_empty));
    let (_, calls) = settle(&mut h, &s, 0..20, Duration::ZERO);
    assert!(calls <= 20);
    // Biten görünüm yeniden iş çıkarmaz; art arda kaydırma da takılmaz.
    assert!(!h.highlight(&s, 0..20, Duration::ZERO).1);
    for start in (0..180).chain((0..180).rev()) {
        let (_, calls) = settle(&mut h, &s, start..start + 20, Duration::ZERO);
        assert!(calls <= 2 * LIMITS.lines, "{start}: {calls}");
    }
}

#[test]
fn far_view_is_approximate_first_then_exact() {
    let mut text = "let a = 1;\n".repeat(400);
    text.insert_str(0, "/*\n");
    let s = Buffer::from_bytes(text.into_bytes()).snapshot();
    let mut h = with_limits(lang("a.rs"), Limits { far: 1024, ..LIMITS });
    let mut saw_approximate = false;
    loop {
        let (spans, pending) = h.highlight(&s, 390..395, Duration::ZERO);
        if !pending {
            assert_eq!(spans[0][0].kind, TokenKind::Comment);
            break;
        }
        saw_approximate |= spans[0].first().is_some_and(|s| s.kind == TokenKind::Keyword);
    }
    assert!(saw_approximate);
}

#[test]
fn large_document_starts_near_the_view() {
    let limits = Limits {
        large: 10_000,
        ..LIMITS
    };
    let mut buffer = Buffer::from_bytes("let a = 1;\n".repeat(5000).into_bytes());
    let mut h = with_limits(lang("a.rs"), limits);
    let before = buffer.snapshot();
    let (spans, calls) = settle(&mut h, &before, 4000..4010, Duration::ZERO);
    assert_eq!(spans[0][0].kind, TokenKind::Keyword);
    assert!(calls < 300, "{calls}");
    // Görünümün üstündeki düzenleme önbellek üzerinden aşağı yayılır.
    let at = before.line_start(3995).unwrap();
    let edit = [Edit {
        range: at..at,
        insert: b"/*".to_vec(),
    }];
    buffer.edit(&edit, &[], &[], false).unwrap();
    let s = buffer.snapshot();
    h.edited(&before, &edit, &s);
    let (spans, _) = settle(&mut h, &s, 4000..4010, Duration::ZERO);
    assert_eq!(spans[0][0].kind, TokenKind::Comment);
    check(&h, &s);
}

#[test]
fn long_lines_are_plain_and_keep_the_state() {
    let text = format!(
        "/* a\n{}\r\nb */ let c;\n{}",
        "*/ x ".repeat(MAX_LINE),
        "y".repeat(MAX_LINE + 1)
    );
    let s = Buffer::from_bytes(text.into_bytes()).snapshot();
    let mut h = Highlighter::new(lang("a.rs"));
    let (spans, _) = settle(&mut h, &s, 0..5, Duration::ZERO);
    assert!(spans[1].is_empty() && spans[3].is_empty() && spans[4].is_empty());
    assert_eq!(
        spans[2][0],
        Span {
            range: 0..4,
            kind: TokenKind::Comment
        }
    );
    check(&h, &s);
}

#[test]
fn slow_line_does_not_block_the_caller() {
    let text = format!("{}\nlet a;\n", " ".repeat(8000));
    let s = Buffer::from_bytes(text.into_bytes()).snapshot();
    let mut h = Highlighter::new(lang("a.less"));
    let started = Instant::now();
    settle(&mut h, &s, 0..2, Duration::from_millis(5));
    // Vazgeçme süresi 1 sn; pay, yüklü makine içindir.
    assert!(started.elapsed() < Duration::from_secs(20));
}

/// Süre sınırı gevşek denetlenir: tüm iş saniyeler sürer, tek çağrı bunun küçük bir parçası olmalıdır.
#[test]
fn budget_is_respected() {
    let s = Buffer::from_bytes("let a = foo(1, \"x\");\n".repeat(100_000).into_bytes()).snapshot();
    let mut h = Highlighter::new(lang("a.rs"));
    h.highlight(&s, 0..50, Duration::MAX);
    let started = Instant::now();
    let (_, pending) = h.highlight(&s, 99_000..99_050, Duration::from_millis(2));
    assert!(pending);
    assert!(started.elapsed() < Duration::from_secs(1));
    assert!(h.checkpoints.last().unwrap().line < 50_000);
}

#[test]
fn million_edits_keep_checkpoints_consistent() {
    let mut buffer = Buffer::from_bytes("a\nb\n".repeat(250_000).into_bytes());
    let mut h = Highlighter::new(lang("a.ini"));
    let before = buffer.snapshot();
    settle(&mut h, &before, 3000..3050, Duration::MAX);
    let edits: Vec<Edit> = (0..before.len())
        .step_by(2)
        .map(|i| Edit {
            range: i..i + 1,
            insert: b"cd".to_vec(),
        })
        .collect();
    buffer.edit(&edits, &[], &[], false).unwrap();
    let s = buffer.snapshot();
    h.edited(&before, &edits, &s);
    assert!(h.checkpoints.len() > 10);
    check(&h, &s);
}

#[test]
fn plain_text_does_nothing() {
    let s = Buffer::from_bytes(b"abc".to_vec()).snapshot();
    let mut h = Highlighter::new(PLAIN_TEXT);
    assert_eq!(h.highlight(&s, 0..3, Duration::ZERO), (vec![vec![]; 3], false));
    assert!(h.parser.is_none() && h.revision.is_none());
}

#[test]
fn view_outside_the_document_is_empty() {
    let s = Buffer::from_bytes(b"fn a".to_vec()).snapshot();
    let mut h = Highlighter::new(lang("a.rs"));
    assert_eq!(h.highlight(&s, 10..12, Duration::ZERO), (vec![vec![]; 2], false));
    assert_eq!(settle(&mut h, &s, 0..3, Duration::ZERO).0[1..], vec![vec![]; 2]);
}

/// Dosyadaki her dil kısa ve bozuk girdide paniklemeden çalışmalı.
#[test]
fn every_language_survives_odd_input() {
    let text = b"# a \"b\" 'c' <d e=\"f\">\n\xff\xfe\x00{[(\\\n/* x */ // y\n\n```rust\n$(`%s`)\n".to_vec();
    let s = Buffer::from_bytes(text).snapshot();
    let all = &crate::languages()[1..];
    std::thread::scope(|scope| {
        for part in all.chunks(all.len().div_ceil(4)) {
            let s = &s;
            scope.spawn(move || {
                for language in part {
                    full(*language, s);
                }
            });
        }
    });
}

/// Metnin ilk geçtiği yerdeki tür.
fn kinds(file: &str, text: &str, expected: &[(&str, TokenKind)]) {
    let s = Buffer::from_bytes(text.as_bytes().to_vec()).snapshot();
    let spans = full(lang(file), &s);
    for (word, kind) in expected {
        let at = text.find(word).unwrap();
        let line = s.line_of(at);
        let column = at - s.line_start(line).unwrap();
        let found = spans[line].iter().find(|s| s.range.contains(&column)).unwrap();
        assert_eq!(found.kind, *kind, "{file}: {word:?}");
    }
}

#[test]
fn token_kinds() {
    use TokenKind::*;
    kinds(
        "a.rs",
        "// not\n#[derive(X)]\npub fn foo(v: Bar) -> u8 { let s = \"m\\n\"; dbg!(0x1F + MAX); true }\nstruct Foo;",
        &[
            ("not", Comment),
            ("derive", Macro),
            ("pub", Keyword),
            ("fn", Keyword),
            ("foo", Function),
            ("\"m", String),
            ("\\n", Escape),
            ("dbg!", Macro),
            ("0x1F", Number),
            ("+", Operator),
            ("MAX", Constant),
            ("true", Constant),
            ("{", Punctuation),
            ("Foo", Type),
        ],
    );
    kinds(
        "a.json",
        "{\"key\": \"val\\n\", \"n\": -1.5, \"b\": null, \"o\": {\"in\": [\"arr\"]}}",
        &[
            ("\"key", Property),
            ("key", Property),
            ("\"val", String),
            ("\\n", Escape),
            ("1.5", Number),
            ("null", Constant),
            ("in\"", Property),
            ("arr", String),
            ("{", Punctuation),
        ],
    );
    kinds(
        "a.py",
        "@deco\ndef foo(prm: int):\n    '''doc'''\n    s = f\"hi {prm + 7}\" and None\n    return s.go(\"a\")\nclass Foo: pass # c",
        &[
            ("deco", Macro),
            ("def", Keyword),
            ("foo", Function),
            ("prm", Variable),
            ("int", Type),
            ("doc", Comment),
            ("hi", String),
            ("+", Operator),
            ("7", Number),
            ("and", Keyword),
            ("None", Constant),
            ("return", Keyword),
            ("go", Function),
            ("Foo", Type),
            ("# c", Comment),
        ],
    );
    kinds(
        "a.cs",
        "#region R\npublic class Foo : Bar { int Get(string prm) { return Call($\"t {prm + 5}\"); } } // son",
        &[
            ("#region", Macro),
            ("public", Keyword),
            ("Foo", Type),
            ("Bar", Type),
            ("Get", Function),
            ("prm", Variable),
            ("return", Keyword),
            ("Call", Function),
            ("t {", String),
            ("+", Operator),
            ("5", Number),
            ("// son", Comment),
        ],
    );
    kinds(
        "a.ps1",
        "<# blok #>\nfunction Get-Foo { param([string]$Name) if ($Name -eq \"a $($x + 3)\") { Get-Item -Path $true } }\n$s = @\"\nic\n\"@",
        &[
            ("blok", Comment),
            ("function", Keyword),
            ("Get-Foo", Function),
            ("string", Type),
            ("$Name", Variable),
            ("-eq", Keyword),
            ("\"a", String),
            ("$x", Variable),
            ("+", Operator),
            ("3", Number),
            ("Get-Item", Function),
            ("-Path", Variable),
            ("$true", Constant),
            ("ic", String),
        ],
    );
    kinds(
        "a.vb",
        "' not\nPublic Function Topla(a As Integer) As Integer\n  Dim s = \"x\"\"y\"\n  Return 42\nEnd Function",
        &[
            ("not", Comment),
            ("Public", Keyword),
            ("Topla", Function),
            ("Integer", Type),
            ("\"x", String),
            ("42", Number),
        ],
    );
    kinds(
        "a.yaml",
        "key: 5 # c",
        &[("key", Property), ("5", Number), ("# c", Comment)],
    );
    kinds("a.toml", "[sec]\nkey = 1", &[("sec", Heading), ("key", Property)]);
    kinds(
        "a.ini",
        "[sec]\nkey=val",
        &[("sec", Heading), ("key", Property), ("val", String)],
    );
    kinds(
        "a.xml",
        "<tag attr=\"v\">x</tag>",
        &[("tag", Tag), ("attr", Attribute), ("\"v", String), ("x<", Text)],
    );
    kinds(
        "a.diff",
        "+ek\n-sil",
        &[("+ek", Inserted), ("ek", Inserted), ("sil", Deleted)],
    );
    kinds(
        "a.md",
        "# Baslik\n[a](http://x)",
        &[("# ", Heading), ("Baslik", Heading), ("http", Link)],
    );
}
