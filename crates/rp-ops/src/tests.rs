use super::*;
use Op::*;
use proptest::prelude::*;
use rp_text::Buffer;

/// `|` imleç, `‹…›` seçim (baş sağda), `›…‹` ters seçim.
fn parse(text: &str) -> (String, Vec<Selection>) {
    let (mut doc, mut sels, mut open) = (String::new(), vec![], None);
    for c in text.chars() {
        match c {
            '|' => sels.push(Selection::caret(doc.len())),
            '‹' | '›' => match open.take() {
                None => open = Some((c, doc.len())),
                Some(('‹', at)) => sels.push(Selection {
                    anchor: at,
                    head: doc.len(),
                }),
                Some((_, at)) => sels.push(Selection {
                    anchor: doc.len(),
                    head: at,
                }),
            },
            _ => doc.push(c),
        }
    }
    (doc, sels)
}

fn render(doc: &[u8], sels: &[Selection]) -> String {
    let mut marks: Vec<(usize, char)> = vec![];
    for x in sels {
        let r = x.range();
        if x.is_empty() {
            marks.push((r.start, '|'));
        } else if x.anchor < x.head {
            marks.extend([(r.start, '‹'), (r.end, '›')]);
        } else {
            marks.extend([(r.start, '›'), (r.end, '‹')]);
        }
    }
    marks.sort_by_key(|m| m.0);
    let mut out = vec![];
    let mut pos = 0;
    for (at, c) in marks {
        out.extend_from_slice(&doc[pos..at]);
        out.extend_from_slice(c.to_string().as_bytes());
        pos = at;
    }
    out.extend_from_slice(&doc[pos..]);
    String::from_utf8(out).unwrap()
}

fn ctx() -> OpContext<'static> {
    OpContext {
        tab_width: 4,
        eol: Eol::Lf,
        line_comment: Some("//"),
        insert_spaces: true,
        syntax: None,
        format: Default::default(),
    }
}

/// Belgeyi tek tek eklemelerle kurar; piece tree'de çok parça oluşur.
fn fragmented(doc: &[u8], size: usize) -> Buffer {
    let mut b = Buffer::from_bytes(vec![]);
    for c in doc.chunks(size).rev() {
        let edit = Edit {
            range: 0..0,
            insert: c.to_vec(),
        };
        b.edit(&[edit], &[], &[], false).unwrap();
    }
    b
}

/// Uygular, buffer'da dener, geri almanın içeriği geri getirdiğini denetler.
fn run(
    op: Op,
    doc: &[u8],
    sels: &[Selection],
    ctx: &OpContext,
) -> Result<(Vec<u8>, Vec<Selection>), OpError> {
    let mut b = if doc.len() < 500 {
        fragmented(doc, 3)
    } else {
        Buffer::from_bytes(doc.to_vec())
    };
    let c = apply(op, &b.snapshot(), sels, ctx)?;
    b.edit(&c.edits, sels, &c.selections, false).unwrap();
    let after = b.snapshot();
    let out = after.read(0..after.len());
    if !c.edits.is_empty() {
        b.undo().unwrap();
        let s = b.snapshot();
        assert_eq!(s.read(0..s.len()), doc, "{op:?} geri alınamadı");
    }
    for x in &c.selections {
        assert!(x.range().end <= out.len(), "{op:?} seçimi belge dışında");
    }
    Ok((out, c.selections))
}

#[track_caller]
fn check_with(ctx: &OpContext, op: Op, cases: &[(&str, &str)]) {
    for (from, to) in cases {
        let (doc, sels) = parse(from);
        let (out, sels) = run(op, doc.as_bytes(), &sels, ctx).unwrap();
        assert_eq!(render(&out, &sels), *to, "{op:?} girdi: {from:?}");
    }
}

#[track_caller]
fn check(op: Op, cases: &[(&str, &str)]) {
    check_with(&ctx(), op, cases);
}

#[test]
fn duplicate() {
    check(
        DuplicateLines,
        &[
            ("a|b\nc", "a|b\nab\nc"),
            ("a\nb|", "a\nb|\nb"),
            ("a\r\n|b\r\n", "a\r\n|b\r\nb\r\n"),
            ("‹a\nb\n›c", "‹a\nb\n›a\nb\nc"),
            ("x\n›a\nb‹\nc", "x\n›a\nb‹\na\nb\nc"),
            ("|a\n|b\nc", "|a\na\n|b\nb\nc"),
            ("a|b|\nc", "a|b|\nab\nc"),
            ("a\n|", "a\n|"),
            ("|", "|"),
        ],
    );
    let crlf = OpContext {
        eol: Eol::CrLf,
        ..ctx()
    };
    check_with(&crlf, DuplicateLines, &[("a|", "a|\r\na")]);
}

#[test]
fn delete() {
    check(
        DeleteLines,
        &[
            ("a\nb|b\nc", "a\n|c"),
            ("a\nb|", "|a"),
            ("a\r\nb|", "|a"),
            ("a\nb|\n", "a\n|"),
            ("a|", "|"),
            ("a\n|", "a\n|"),
            ("a\n‹b\n›c", "a\n|c"),
            ("|a\nb\n|c\nd", "|b\n|d"),
            ("|a\nb\nc|", "|b"),
            ("a\n|b\n|c", "|a"),
            ("‹a\nb›", "|"),
        ],
    );
}

#[test]
fn move_lines() {
    check(
        MoveLinesUp,
        &[
            ("a\nb|b\nc", "b|b\na\nc"),
            ("a\nb|", "b|\na"),
            ("a\r\nb\r\nc|", "a\r\nc|\r\nb"),
            ("|a\nb", "|a\nb"),
            ("a\n‹b\nc\n›d", "‹b\nc\n›a\nd"),
            ("a\n|b\n|c\n", "|b\n|c\na\n"),
            ("a\n|b\nc\n|d", "|b\na\n|d\nc"),
            ("a\nb\n|", "a\nb\n|"),
            ("a\n›b\nc‹", "›b\nc‹\na"),
            ("\nb|", "b|\n"),
        ],
    );
    check(
        MoveLinesDown,
        &[
            ("a|a\nb\nc", "b\na|a\nc"),
            ("|a\nb", "b\n|a"),
            ("a|\r\nb", "b\r\na|"),
            ("a\nb|\n", "a\nb|\n"),
            ("a\nb|", "a\nb|"),
            ("‹a\nb\n›c\nd", "c\n‹a\nb\n›d"),
            ("‹a\nb\n›c", "c\n‹a\nb›"),
            ("|a\nb\n|c\nd\n", "b\n|a\nd\n|c\n"),
            ("|\nb", "b\n|"),
        ],
    );
}

#[test]
fn join() {
    check(
        JoinLines,
        &[
            ("a|\n  b\nc", "a| b\nc"),
            ("a  |\r\nb", "a| b"),
            ("‹a\nb\nc›", "‹a b c›"),
            ("‹a\n\n  \nb›\n", "‹a b›\n"),
            ("  |\nb", "  |b"),
            ("|a\n\nb", "|a\nb"),
            ("|a\n|b\nc", "|a |b c"),
            ("a|\n", "a|\n"),
            ("a|", "a|"),
        ],
    );
}

#[test]
fn sort() {
    check(
        SortAscending,
        &[
            ("c\nb|x\na", "a\nb|x\nc"),
            ("b\r\na\n", "a\r\nb\n"),
            ("b\na\n|", "a\nb\n|"),
            ("c|1\na\nb\n", "a\nb\nc|1\n"),
            ("z\n‹c\na\n›b", "z\n‹a\nc\n›b"),
            ("d\n›c\na‹\nb", "d\n›a\nc\n‹b"),
            ("a\nb|", "a\nb|"),
            ("‹cc\nb›b|\na", "‹bb|\ncc\n›a"),
            ("b2\nB1\n", "B1\nb2\n"),
        ],
    );
    check(SortDescending, &[("a\nc\nb", "c\nb\na")]);
    check(
        SortNatural,
        &[
            ("a10\na2\na1\na02\nb", "a1\na02\na2\na10\nb"),
            ("10\n9\n", "9\n10\n"),
        ],
    );
    check(ReverseLines, &[("1\n2\n3", "3\n2\n1"), ("1\r\n2\n", "2\r\n1\n")]);
}

#[test]
fn turkish_order() {
    let words = "9 _ A a â ab Ankara cam Cem çam Çan dam gaz ğ hız ılık Isı iğne İnce izmir jale kum \
                 oya öz pas quiz rus sus şal tuz ucuz ûd uz üzüm vazo wok xi yaz zor é я 😀";
    let want: Vec<&str> = words.split_whitespace().collect();
    // Karışık başlangıç sırası.
    let n = want.len();
    let mixed: Vec<&str> = (0..n).map(|i| want[(i * 11 + 3) % n]).collect();
    assert!(!n.is_multiple_of(11));
    let go = |op, d: &str| String::from_utf8(run(op, d.as_bytes(), &[], &ctx()).unwrap().0).unwrap();
    assert_eq!(go(SortAscending, &mixed.join("\n")), want.join("\n"));
    assert_eq!(go(SortNatural, &mixed.join("\n")), want.join("\n"));
    let reversed: Vec<&str> = want.iter().rev().copied().collect();
    assert_eq!(go(SortDescending, &mixed.join("\n")), reversed.join("\n"));

    let alphabet = "a b c ç d e f g ğ h ı i j k l m n o ö p q r s ş t u ü v w x y z";
    let upper = "A B C Ç D E F G Ğ H I İ J K L M N O Ö P Q R S Ş T U Ü V W X Y Z";
    for a in [alphabet, upper] {
        let lines = a.replace(' ', "\n");
        let back = go(ReverseLines, &lines);
        assert_eq!(go(SortAscending, &back), lines);
    }
    check(
        SortAscending,
        &[("ali\nAli\nALİ\nalı\nALI", "ALI\nalı\nALİ\nAli\nali")],
    );
    check(
        SortNatural,
        &[
            (
                "şube 10\nŞube 9\nsube 11\nşube 09\nçay2\nçay10\nd1",
                "çay2\nçay10\nd1\nsube 11\nŞube 9\nşube 09\nşube 10",
            ),
            ("x1y2\nx1y10\nx01y3\nx", "x\nx1y2\nx01y3\nx1y10"),
        ],
    );
    // 255 basamağı aşan sayılar da uzunluğa göre sıralanır.
    let (long, longer) = ("9".repeat(300), format!("1{}", "0".repeat(300)));
    assert_eq!(
        go(SortNatural, &format!("{longer}\n{long}\n{}", "9".repeat(255))),
        format!("{}\n{long}\n{longer}", "9".repeat(255))
    );
    // Yinelenen silme harf büyüklüğüne ve alfabeye bakmaz.
    check(RemoveDuplicateLines, &[("I\nı\ni\nI", "I\nı\ni")]);
}

/// Elle çalıştırılır: `cargo test --release -p rp-ops -- --ignored --nocapture`
#[test]
#[ignore = "başarım ölçümü"]
fn sort_throughput() {
    let names = [
        "şeker", "Çınar", "ılgaz", "İzmir", "ağaç", "Ankara", "öğle", "zeytin",
    ];
    let mut x = 1u32;
    let doc: String = (0..1_000_000)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            format!(
                "{} {} kayıt {}\n",
                names[(x >> 29) as usize],
                names[(x >> 26 & 7) as usize],
                x >> 8
            )
        })
        .collect();
    let s = Buffer::from_bytes(doc.into_bytes()).snapshot();
    for op in [SortAscending, SortNatural] {
        let t = std::time::Instant::now();
        apply(op, &s, &[], &ctx()).unwrap();
        println!("{op:?} {} MB: {:?}", s.len() >> 20, t.elapsed());
    }
}

#[test]
fn remove_lines() {
    check(
        RemoveDuplicateLines,
        &[
            ("a\nb\na", "a\nb"),
            ("a\r\nb\na\n", "a\r\nb\n"),
            ("a\nA\n", "a\nA\n"),
            ("a\n‹a\na\n›a", "a\n‹a\n›a"),
        ],
    );
    check(
        RemoveEmptyLines,
        &[
            ("a\n\n  \nb\n", "a\nb\n"),
            ("a\n\n", "a\n"),
            ("a\n  ", "a"),
            ("\n\n", ""),
            ("\na", "a"),
            ("‹\n›\n‹\n›a", "|\n|a"),
            ("‹\n›‹\n›a", "|a"),
        ],
    );
}

#[test]
fn whitespace() {
    check(
        TrimTrailing,
        &[("a \t|\r\n b  \n  ", "a|\r\n b\n"), ("‹a \n›b ", "‹a\n›b ")],
    );
    check(TrimLeading, &[("  a\n\tb |c", "a\nb |c")]);
    check(
        TabsToSpaces,
        &[("\ta\tb", "    a   b"), ("ş\t|x", "ş   |x"), ("a b", "a b")],
    );
    check(
        SpacesToTabs,
        &[("      a    b", "\t  a    b"), ("  \t|x", "\t|x"), ("  x", "  x")],
    );
}

#[test]
fn case() {
    check(
        Upper,
        &[
            ("‹istanbul ışık ß›x", "‹ISTANBUL IŞIK SS›x"),
            ("a|b", "a|b"),
            ("›ab‹ ‹cd›", "›AB‹ ‹CD›"),
        ],
    );
    check(Lower, &[("‹İSTANBUL IĞDIR ΟΔΟΣ›", "‹istanbul iğdir οδος›")]);
    check(TitleCase, &[("‹ankara'da BİR gün 3d›", "‹Ankara'da Bir Gün 3d›")]);
    check(InvertCase, &[("‹aBç›", "‹AbÇ›")]);
}

#[test]
fn comments() {
    check(
        ToggleLineComment,
        &[
            ("  a|b\n", "  // a|b\n"),
            ("|a", "// |a"),
            ("  // a|b\n", "  a|b\n"),
            ("//a|", "a|"),
            ("‹  a\n\n    b›", "‹  // a\n\n  //   b›"),
            ("‹// a\nb›", "‹// // a\n// b›"),
            ("‹  // a\n// b\n›c", "‹  a\nb\n›c"),
            ("|\n", "|\n"),
        ],
    );
    let none = OpContext {
        line_comment: None,
        ..ctx()
    };
    let s = Buffer::from_bytes(b"a".to_vec()).snapshot();
    assert!(matches!(
        apply(ToggleLineComment, &s, &[], &none),
        Err(OpError::NoComment)
    ));
    assert_eq!(
        OpError::NoComment.message(false),
        "no line comment is defined for this language"
    );
}

#[test]
fn eol() {
    check(
        ConvertEol(Eol::CrLf),
        &[("a|\nb\r\n|c", "a|\r\nb\r\n|c"), ("a\r\n", "a\r\n")],
    );
    for e in [Eol::Lf, Eol::Cr] {
        check(
            ConvertEol(e),
            &[("a|\r\nb\n|c", "a|\nb\n|c"), ("a\r\r\nb", "a\nb")],
        );
    }
}

#[test]
fn json() {
    check(
        Format,
        &[
            (
                " {\"b\":1.0,\"a\":[1E5,{}, [ ]],\"b\":\"\\u00e7\"}\n",
                " {\n    \"b\": 1.0,\n    \"a\": [\n        1E5,\n        {},\n        []\n    ],\n    \"b\": \"\\u00e7\"\n}\n",
            ),
            ("x = ‹[1]›;", "x = ‹[\n    1\n]›;"),
        ],
    );
    let two = OpContext {
        tab_width: 2,
        eol: Eol::CrLf,
        ..ctx()
    };
    check_with(&two, Format, &[("[1,2]", "[\r\n  1,\r\n  2\r\n]")]);
    check(Minify, &[("{ \"a b\" : [ 1 , -0 ] }\n", "{\"a b\":[1,-0]}\n")]);
    let err = |d: &str| run(Format, d.as_bytes(), &[], &ctx()).unwrap_err().to_string();
    assert_eq!(
        err("{\n \"ş\": x}"),
        "geçersiz JSON: satır 2, sütun 7: değer bekleniyordu"
    );
    let e = run(Minify, "{\n \"ş\": x}".as_bytes(), &[], &ctx()).unwrap_err();
    assert_eq!(
        e.message(false),
        "invalid JSON: line 2, column 7: expected a value"
    );
    assert!(matches!(e, OpError::Syntax(j) if (j.line, j.column) == (2, 7)));
    assert!(err("[1,]").contains("sütun 4"));
    assert!(err("[").contains("bitiyor"));
    assert_eq!(run(Format, b"abc", &[], &ctx()).unwrap_err(), OpError::NoFormat);
    // Derin iç içelik yığını taşırmaz.
    let deep = [b"[".repeat(100_000), b"]".repeat(100_000)].concat();
    assert_eq!(run(Minify, &deep, &[], &ctx()).unwrap().0, deep);
}

#[test]
fn invalid_utf8_is_preserved() {
    let all = |d: &[u8]| {
        [Selection {
            anchor: 0,
            head: d.len(),
        }]
    };
    let d = b"b\xFFa\n\xC5a  \n";
    let r = |op| run(op, d, &all(d), &ctx()).unwrap().0;
    assert_eq!(r(Upper), b"B\xFFA\n\xC5A  \n");
    assert_eq!(r(TrimTrailing), b"b\xFFa\n\xC5a\n");
    assert_eq!(r(SortDescending), b"\xC5a  \nb\xFFa\n");
    assert_eq!(r(DuplicateLines), d.repeat(2));
}

#[test]
fn indent() {
    check(
        Indent,
        &[
            ("a|b\nc", "    a|b\nc"),
            ("|a", "    |a"),
            ("a\n|", "a\n    |"),
            ("|", "    |"),
            ("|\r\na", "    |\r\na"),
            ("‹a\n\n  b\n›c", "‹    a\n\n      b\n›c"),
            ("x‹a\r\n\r\nb›", "    x‹a\r\n\r\n    b›"),
            ("|a\n|\nb", "    |a\n|\nb"),
            ("a|b|\nc", "    a|b|\nc"),
            ("›a\nb‹", "›    a\n    b‹"),
        ],
    );
    let tabs = OpContext {
        insert_spaces: false,
        ..ctx()
    };
    check_with(&tabs, Indent, &[("‹a\nb›", "‹\ta\n\tb›")]);
    check(
        Outdent,
        &[
            ("      a|", "  a|"),
            ("  \ta|", "a|"),
            ("    \ta|", "\ta|"),
            ("\t\t|a", "\t|a"),
            (" | a", "|a"),
            ("a|", "a|"),
            ("‹  a\n\n\tb\n›  c", "‹a\n\nb\n›  c"),
        ],
    );
}

/// rp-editor'daki girinti kuralının birebir yazımı; iki yol aynı sonucu vermelidir.
fn editor_indent(doc: &str, sels: &[Selection], width: usize, unit: Option<&str>) -> String {
    let mut starts = vec![];
    for x in sels {
        let r = x.range();
        let end = if r.is_empty() { r.end } else { r.end - 1 };
        let start = doc[..r.start].rfind('\n').map_or(0, |i| i + 1);
        starts.push(start);
        starts.extend(
            (start..end)
                .filter(|&i| doc.as_bytes()[i] == b'\n')
                .map(|i| i + 1),
        );
    }
    starts.sort_unstable();
    starts.dedup();
    let mut out = doc.to_string();
    for &p in starts.iter().rev() {
        match unit {
            Some(u) => {
                if starts.len() == 1 || !matches!(doc.as_bytes().get(p), None | Some(b'\r' | b'\n')) {
                    out.insert_str(p, u);
                }
            }
            None => {
                let head = &doc.as_bytes()[p..doc.len().min(p + width)];
                let spaces = head.iter().take_while(|&&c| c == b' ').count();
                out.replace_range(p..p + spaces + usize::from(head.get(spaces) == Some(&b'\t')), "");
            }
        }
    }
    out
}

#[test]
fn many_edits_are_coalesced() {
    let doc = "a \n".repeat(50_000);
    let s = Buffer::from_bytes(doc.clone().into_bytes()).snapshot();
    let caret = [Selection::caret(doc.len())];
    let c = apply(TrimTrailing, &s, &caret, &ctx()).unwrap();
    assert!(c.edits.len() < 10);
    let (out, sels) = run(TrimTrailing, doc.as_bytes(), &caret, &ctx()).unwrap();
    assert_eq!(out, "a\n".repeat(50_000).as_bytes());
    assert_eq!(sels, [Selection::caret(100_000)]);

    let doc = format!(
        "{}{}{}",
        "a\n".repeat(30_000),
        "z".repeat(5_000_000),
        "\nb".repeat(30_000)
    );
    let all = [Selection {
        anchor: 0,
        head: doc.len(),
    }];
    let s = Buffer::from_bytes(doc.clone().into_bytes()).snapshot();
    let c = apply(Indent, &s, &all, &ctx()).unwrap();
    // El değmemiş uzun metin düzenlemeye kopyalanmaz.
    assert_eq!(c.edits.len(), 2);
    assert!(c.edits.iter().map(|e| e.insert.len()).sum::<usize>() < 500_000);
    let (out, sels) = run(Indent, doc.as_bytes(), &all, &ctx()).unwrap();
    assert_eq!(out, editor_indent(&doc, &all, 4, Some("    ")).as_bytes());
    assert_eq!(sels[0].range(), 0..out.len());
}

const OPS: &[Op] = &[
    DuplicateLines,
    DeleteLines,
    MoveLinesUp,
    MoveLinesDown,
    JoinLines,
    SortAscending,
    SortDescending,
    SortNatural,
    ReverseLines,
    RemoveDuplicateLines,
    RemoveEmptyLines,
    TrimTrailing,
    TrimLeading,
    TabsToSpaces,
    SpacesToTabs,
    Upper,
    Lower,
    TitleCase,
    InvertCase,
    ToggleLineComment,
    ConvertEol(Eol::Lf),
    ConvertEol(Eol::CrLf),
    Indent,
    Outdent,
];

/// Sıralama testinin satır parçaları; tek başına geçersiz baytlar da var.
const PIECES: &[&[u8]] = &[
    b"a",
    b"A",
    b"0",
    b"1",
    b"12",
    b" ",
    b"i",
    b"I",
    "ı".as_bytes(),
    "İ".as_bytes(),
    "ş".as_bytes(),
    "Ş".as_bytes(),
    "â".as_bytes(),
    "é".as_bytes(),
    "😀".as_bytes(),
    b"\xFF",
    b"\xC5",
    b"\x9F",
    b"\0",
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4000))]

    #[test]
    fn invariants(
        parts in proptest::collection::vec(
            proptest::sample::select(&["a", "b1", "  ", "\t", "\n", "\n", "\r\n", "ş", "İ", "//"][..]), 0..25),
        op in proptest::sample::select(OPS),
        points in proptest::collection::vec(0usize..1000, 1..7),
    ) {
        let doc = parts.concat();
        // Karakter sınırında, sıralı, çakışmasız seçimler.
        let bounds: Vec<usize> = (0..=doc.len())
            .filter(|&i| doc.is_char_boundary(i) && !doc[..i].ends_with('\r'))
            .collect();
        let mut points: Vec<usize> = points.iter().map(|p| bounds[p % bounds.len()]).collect();
        points.sort_unstable();
        let sels: Vec<_> = points.chunks(2)
            .map(|c| Selection { anchor: c[0], head: *c.last().unwrap() })
            .collect();
        let (out, after) = run(op, doc.as_bytes(), &sels, &ctx()).unwrap();
        let out = String::from_utf8(out).unwrap();
        if op == Indent || op == Outdent {
            let unit = (op == Indent).then_some("    ");
            prop_assert_eq!(&out, &editor_indent(&doc, &sels, 4, unit));
            prop_assert_eq!(after.is_empty(), sels.is_empty());
            return Ok(());
        }
        prop_assert!(!after.is_empty());
        for x in &after {
            prop_assert!(out.is_char_boundary(x.anchor) && out.is_char_boundary(x.head));
        }
        // Belge sonundaki satır sonu korunur. Satır sonsuz belgede son sıraya boş satır
        // gelirse metin zorunlu olarak `\n` ile biter; o durum ayrı tutulur.
        if op != ToggleLineComment && !out.is_empty() && (doc.ends_with('\n') || doc.lines().all(|l| !l.trim().is_empty())) {
            prop_assert_eq!(out.ends_with('\n'), doc.ends_with('\n'));
        }
        match op {
            SortAscending | SortDescending | SortNatural | ReverseLines | MoveLinesUp | MoveLinesDown => {
                prop_assert_eq!(out.len(), doc.len());
                prop_assert_eq!(out.matches('\n').count(), doc.matches('\n').count());
                let lines = |d: &str| {
                    let mut v: Vec<_> = d.split('\n').map(|l| l.trim_end_matches('\r').to_string()).collect();
                    v.sort_unstable();
                    v
                };
                prop_assert_eq!(lines(&out), lines(&doc));
            }
            ConvertEol(_) | TrimTrailing | TabsToSpaces | SpacesToTabs => {
                prop_assert_eq!(out.matches('\n').count(), doc.matches('\n').count());
            }
            _ => {}
        }
        // Yapacak iş kalmayınca düzenleme üretilmez.
        if sels.iter().all(Selection::is_empty)
            && matches!(op, TrimTrailing | TrimLeading | SortAscending | RemoveEmptyLines
                | RemoveDuplicateLines | TabsToSpaces | SpacesToTabs | ConvertEol(_))
        {
            let s = Buffer::from_bytes(out.into_bytes()).snapshot();
            prop_assert!(apply(op, &s, &[], &ctx()).unwrap().edits.is_empty());
        }
    }

    #[test]
    fn collation_is_total_and_sort_permutes(
        lines in proptest::collection::vec(proptest::collection::vec(proptest::sample::select(
            PIECES), 0..5).prop_map(|v| v.concat()), 3..12),
        natural: bool,
    ) {
        use std::cmp::Ordering;
        let cmp = |a: &[u8], b: &[u8]| collate::compare(a, b, natural);
        for a in &lines {
            for b in &lines {
                prop_assert_eq!(cmp(a, b), cmp(b, a).reverse());
                prop_assert_eq!(cmp(a, b) == Ordering::Equal, a == b);
                for c in &lines {
                    if cmp(a, b).is_le() && cmp(b, c).is_le() {
                        prop_assert!(cmp(a, c).is_le());
                    }
                }
            }
        }
        let doc = lines.join(&b'\n');
        for op in [if natural { SortNatural } else { SortAscending }, SortDescending] {
            let out = run(op, &doc, &[], &ctx()).unwrap().0;
            let got: Vec<Vec<u8>> = out.split(|&b| b == b'\n').map(<[u8]>::to_vec).collect();
            let mut want = lines.clone();
            // Sondaki boş satır gerçek satır sayılmaz, yerinde kalır.
            let tail = want.pop_if(|l| l.is_empty());
            if op == SortDescending {
                want.sort_by(|a, b| collate::compare(b, a, false));
            } else {
                want.sort_by(|a, b| cmp(a, b));
            }
            want.extend(tail);
            prop_assert_eq!(got, want);
        }
    }

    /// Birleştirme eşiği sonucu değiştirmez.
    #[test]
    fn merging_keeps_the_result(
        gaps in proptest::collection::vec((0usize..600, 0usize..4, 0usize..4), 0..30), max in 0usize..5,
    ) {
        let (mut pos, mut edits) = (0, vec![]);
        for (i, (gap, del, ins)) in gaps.iter().enumerate() {
            pos += gap;
            edits.push(Edit { range: pos..pos + del, insert: vec![b'A' + i as u8; *ins] });
            pos += del;
        }
        let doc: Vec<u8> = (0..pos + 10).map(|i| b'a' + (i % 26) as u8).collect();
        let apply = |edits: &[Edit]| {
            let mut b = fragmented(&doc, 97);
            b.edit(edits, &[], &[], false).unwrap();
            let s = b.snapshot();
            s.read(0..s.len())
        };
        let b = fragmented(&doc, 97);
        let s = b.snapshot();
        let mut m = merge::Merger::new(&s, max);
        for e in &edits {
            m.push(e.range.clone(), &e.insert);
        }
        let merged = m.finish();
        if edits.len() > max {
            prop_assert!(merged.windows(2).all(|w| w[1].range.start - w[0].range.end > merge::MERGE_GAP));
        }
        prop_assert_eq!(apply(&merged), apply(&edits));
    }

    #[test]
    fn visit_is_chunk_independent(
        d in proptest::collection::vec(proptest::sample::select(&b"ab\r\n\n"[..]), 0..40), size in 1usize..6,
    ) {
        let lines = |size: usize| {
            let mut v = vec![];
            lines::visit_chunks(d.chunks(size), 7, &mut |s, l, e| v.push((s, l.to_vec(), e)));
            v
        };
        prop_assert_eq!(lines(size), lines(100));
        let joined: usize = lines(size).iter().map(|l| l.1.len() + l.2).sum();
        prop_assert_eq!(joined, d.len());
    }

    /// Kabul/ret serde_json ile aynıdır; biçimlendirme değeri değiştirmez.
    #[test]
    fn json_agrees_with_serde(
        parts in proptest::collection::vec(proptest::sample::select(
            &["{", "}", "[", "]", ",", ":", "\"a\"", "\"\\n\"", "1", "-0.5", "01", "true", "null", " ", "\n"][..]), 1..10),
        nested in "(\\[|\\{\"k\": ?){0,3}",
    ) {
        let close: String = nested.chars().rev()
            .filter_map(|c| match c { '[' => Some(']'), '{' => Some('}'), _ => None }).collect();
        for text in [parts.concat(), format!("{nested}{}{close}", parts[0]), format!("{nested}[1, \"x\"]{close}")] {
            let want = serde_json::from_str::<serde_json::Value>(&text).ok();
            let pretty = format::json::reformat(text.as_bytes(), Some(&format::Style { unit: b"  ".to_vec(), eol: b"\n", base: vec![], options: Default::default() })).ok();
            prop_assert_eq!(want.is_some(), pretty.is_some(), "{}", text);
            if let (Some(v), Some(p)) = (want, pretty) {
                let min = format::json::reformat(&p, None).unwrap();
                prop_assert_eq!(serde_json::to_string_pretty(&v).unwrap(), String::from_utf8(p).unwrap());
                prop_assert_eq!(serde_json::to_string(&v).unwrap(), String::from_utf8(min).unwrap());
            }
        }
    }
}

/// Elle çalıştırılır; 5 milyon satırda düzenleme üretme ve uygulama süresi.
#[test]
#[ignore = "başarım ölçümü"]
fn bulk_edit_throughput() {
    let data = "    kayıt: işlem tamam \t\n".repeat(5_000_000).into_bytes();
    let all = [Selection {
        anchor: 0,
        head: data.len(),
    }];
    // Karşılaştırma: satır başına ayrı düzenleme.
    let mut b = Buffer::from_bytes(data.clone());
    let t = std::time::Instant::now();
    let line = data.len() / 5_000_000;
    let edits: Vec<Edit> = (0..5_000_000)
        .map(|i| Edit {
            range: i * line..i * line,
            insert: vec![b' '; 4],
        })
        .collect();
    let made = t.elapsed();
    let t = std::time::Instant::now();
    b.edit(&edits, &all, &all, false).unwrap();
    println!(
        "birleştirmesiz Indent: üretme {made:?}, uygulama {:?}",
        t.elapsed()
    );
    for op in [
        ConvertEol(Eol::CrLf),
        ToggleLineComment,
        TabsToSpaces,
        TrimTrailing,
        Indent,
        Outdent,
    ] {
        let mut b = Buffer::from_bytes(data.clone());
        let t = std::time::Instant::now();
        let c = apply(op, &b.snapshot(), &all, &ctx()).unwrap();
        let made = t.elapsed();
        let t = std::time::Instant::now();
        b.edit(&c.edits, &all, &c.selections, false).unwrap();
        println!(
            "{op:?}: üretme {made:?}, uygulama {:?}, {} düzenleme",
            t.elapsed(),
            c.edits.len()
        );
    }
}

#[test]
fn whole_document_ops_keep_the_selection() {
    check(FinalNewline, &[("a|", "a|\n"), ("a\n|", "a\n|"), ("|", "|")]);
    let s = Buffer::from_bytes(b"a  \nbc  \n".to_vec()).snapshot();
    let sel = Selection { anchor: 4, head: 6 };
    let c = apply_whole(TrimTrailing, &s, &[sel], &ctx()).unwrap();
    assert_eq!(c.edits.len(), 2);
    assert_eq!(c.selections, [Selection { anchor: 2, head: 4 }]);
}

#[test]
fn encodings_convert_the_selection() {
    check(
        Base64Encode,
        &[("a ‹Çay?›", "a ‹w4dheT8=›"), ("›ab‹ ‹c›", "‹YWI=› ‹Yw==›")],
    );
    check(
        Base64Decode,
        &[
            ("‹ w4dheT8=\n›", " ‹Çay?›\n"),
            ("‹w4dheT8›", "‹Çay?›"),
            ("‹Pz8-Pz8_›", "‹??>???›"),
            ("‹Pz8+\r\nPz8/›", "‹??>???›"),
        ],
    );
    check(UrlEncode, &[("‹a b/ş&~›", "‹a%20b%2F%C5%9F%26~›")]);
    check(
        UrlDecode,
        &[("‹a%20b%2f%C5%9F+100%›", "‹a b/ş+100%›"), ("‹%2›", "‹%2›")],
    );
    check(
        TimeToDate,
        &[
            ("‹0›", "‹1970-01-01T00:00:00Z›"),
            (
                "‹-1› ‹1766587919›",
                "‹1969-12-31T23:59:59Z› ‹2025-12-24T14:51:59Z›",
            ),
            ("‹1766587919123›", "‹2025-12-24T14:51:59.123Z›"),
            ("‹1766587919000›", "‹2025-12-24T14:51:59Z›"),
            ("‹1766587919000001›", "‹2025-12-24T14:51:59.000001Z›"),
        ],
    );
    check(
        DateToTime,
        &[
            ("‹2025-12-24T14:51:59Z›", "‹1766587919›"),
            ("‹2025-12-24 17:51:59 +03:00›", "‹1766587919›"),
            ("‹2025-12-24T10:21:59.1234-0430›", "‹1766587919123›"),
            ("‹1970-01-02›", "‹86400›"),
            ("‹1970-01-01 00:01›", "‹60›"),
        ],
    );
    let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    check(Sha256, &[("‹abc›", &format!("‹{abc}›"))]);
}

#[test]
fn encodings_refuse_what_they_cannot_convert() {
    for (op, text, error) in [
        (Base64Encode, "ab|", OpError::NoSelection),
        (Sha256, "ab|", OpError::NoSelection),
        (Base64Decode, "‹a*b›", OpError::NotBase64),
        (Base64Decode, "‹YWI=› ‹!›", OpError::NotBase64),
        (Base64Decode, "‹/w==›", OpError::NotText),
        (UrlDecode, "‹%FF›", OpError::NotText),
        (UrlDecode, "‹%00›", OpError::NotText),
        (TimeToDate, "‹12a›", OpError::NotTime),
        (TimeToDate, "‹ ›", OpError::NotTime),
        (DateToTime, "‹2025-02-29›", OpError::NotDate),
        (DateToTime, "‹2025-00-10›", OpError::NotDate),
        (DateToTime, "‹2025-01-01 24:00›", OpError::NotDate),
        (DateToTime, "‹2025-01-01T10:00+ş›", OpError::NotDate),
        (DateToTime, "‹ş025-01-01›", OpError::NotDate),
        (DateToTime, "‹2025-01-01 10:00:00.ş›", OpError::NotDate),
    ] {
        let (doc, sels) = parse(text);
        assert_eq!(
            run(op, doc.as_bytes(), &sels, &ctx()).unwrap_err(),
            error,
            "{op:?} {text}"
        );
        assert_ne!(error.message(true), error.message(false));
    }
}

#[test]
fn guid_goes_to_every_caret() {
    let (doc, sels) = parse("a|\n‹old›\n|");
    let (out, after) = run(NewGuid, doc.as_bytes(), &sels, &ctx()).unwrap();
    let out = String::from_utf8(out).unwrap();
    let lines: Vec<_> = out.lines().collect();
    assert_eq!([lines[0].len(), lines[1].len(), lines[2].len()], [37, 36, 36]);
    assert_ne!(lines[1], lines[2]);
    assert_eq!(after, [37, 74, 111].map(Selection::caret));
}

proptest! {
    #[test]
    fn encodings_round_trip(text in "[^\0]{1,60}", secs in -62_167_219_200i64..253_402_300_800) {
        let whole = |t: &str| [Selection { anchor: 0, head: t.len() }];
        for (to, from) in [(Base64Encode, Base64Decode), (UrlEncode, UrlDecode)] {
            let (out, sels) = run(to, text.as_bytes(), &whole(&text), &ctx()).unwrap();
            prop_assert!(out.is_ascii());
            prop_assert_eq!(run(from, &out, &sels, &ctx()).unwrap().0, text.as_bytes());
        }
        // Anlamsız metin çökertmez.
        for op in [Base64Decode, UrlDecode, TimeToDate, DateToTime] {
            let _ = run(op, text.as_bytes(), &whole(&text), &ctx());
        }
        let t = utc_date(secs).unwrap();
        let (out, _) = run(DateToTime, t.as_bytes(), &whole(&t), &ctx()).unwrap();
        prop_assert_eq!(out, secs.to_string().into_bytes());
    }
}
