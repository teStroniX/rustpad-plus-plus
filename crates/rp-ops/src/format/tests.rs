use super::*;
use proptest::prelude::*;

fn style() -> Style {
    Style {
        unit: b"    ".to_vec(),
        eol: b"\n",
        base: vec![],
        options: FormatOptions::default(),
    }
}

fn pretty(syntax: Syntax, text: &str) -> String {
    let out = reformat(text.as_bytes(), syntax, Some(&style()));
    String::from_utf8(out.unwrap_or_else(|e| panic!("{text}\n{e:?}"))).unwrap()
}
fn small(syntax: Syntax, text: &str) -> String {
    String::from_utf8(reformat(text.as_bytes(), syntax, None).unwrap()).unwrap()
}

/// Bütün seçenekler varsayılanın tersi.
fn other() -> Style {
    Style {
        options: FormatOptions {
            blank_lines: false,
            json_short_arrays: true,
            sql_keywords: KeywordCase::Upper,
            sql_columns: false,
            sql_conditions: false,
            css_rule_gap: false,
        },
        ..style()
    }
}

#[test]
fn options_change_the_layout() {
    let run = |syntax, text: &str| {
        let out = reformat(text.as_bytes(), syntax, Some(&other())).unwrap();
        assert_eq!(reformat(&out, syntax, Some(&other())).as_ref(), Ok(&out));
        String::from_utf8(out).unwrap()
    };
    assert_eq!(
        run(
            Syntax::Sql,
            "select a.id, name, t.order, 'from' from t -- where\n\n\nwhere a = 1 and [in] = 2 or date is null"
        ),
        "SELECT a.id, name, t.order, 'from'\nFROM t -- where\nWHERE a = 1 AND [in] = 2 OR date IS NULL"
    );
    assert_eq!(
        run(Syntax::Css, "a{b:c}\n\n\nd{e:f}"),
        "a {\n    b: c\n}\nd {\n    e: f\n}"
    );
    let long = format!("[{}1]", "1234567890, ".repeat(9));
    assert_eq!(
        run(Syntax::Json, "{\"a\":[1,\n\"b\" ,null],\"c\":[],\"d\":[1,{}]}"),
        "{\n    \"a\": [1, \"b\", null],\n    \"c\": [],\n    \"d\": [\n        1,\n        {}\n    ]\n}"
    );
    assert_eq!(run(Syntax::Json, &long).lines().count(), 12);
    for bad in ["[1", "[1,", "[1 2]", "[1,]", "[1}"] {
        let error = |s: &Style| reformat(bad.as_bytes(), Syntax::Json, Some(s)).unwrap_err();
        assert_eq!(error(&other()), error(&style()), "{bad}");
    }
    assert_eq!(run(Syntax::Xml, "<a>\n\n\n<b/></a>"), "<a>\n    <b/>\n</a>");
    assert_eq!(run(Syntax::JavaScript, "a();\n\n\nb();"), "a();\nb();");
    assert!(sql::RESERVED.is_sorted());
}

/// Büyüyen sözcükler yalnızca kendi harflerini değiştirir.
#[test]
fn case_changes_are_small_edits() {
    let edits = gaps(b"select  a from b", b"SELECT a\nFrom b").unwrap();
    assert_eq!(edits, [(0..8, b"SELECT ".to_vec()), (9..11, b"\nF".to_vec())]);
    assert_eq!(gaps(b"a", b"b"), None);
}

/// Biçimlenmiş metin yeniden biçimlenince değişmez.
#[track_caller]
fn check(syntax: Syntax, from: &str, to: &str) {
    let out = pretty(syntax, from);
    assert_eq!(out, to, "\n--- çıktı\n{out}\n--- beklenen\n{to}");
    assert_eq!(pretty(syntax, &out), out, "ikinci biçimlendirme değiştirdi");
}

#[test]
fn sql() {
    use Syntax::Sql;
    check(
        Sql,
        "select a.id,count(*) as adet from dbo.M a inner join S s on s.mid=a.id and s.x=1 where a.t between 1 and 2 and (a.x=1 or a.y=2) group by a.id order by a.id;update t set a=1 where id=3",
        "select\n    a.id,\n    count(*) as adet\nfrom dbo.M a\ninner join S s on s.mid = a.id\n    and s.x = 1\nwhere a.t between 1 and 2\n    and (a.x = 1 or a.y = 2)\ngroup by a.id\norder by a.id;\nupdate t\nset a = 1\nwhere id = 3",
    );
    check(
        Sql,
        "CREATE PROC p @a INT AS BEGIN SET NOCOUNT ON DECLARE @x INT = 0 IF @a = 1 SET @x = 2 ELSE BEGIN SELECT @x = 1 END WHILE @x < 9 SET @x += 1 END\nGO\nPRINT 1",
        "CREATE PROC p @a INT AS\nBEGIN\n    SET NOCOUNT ON\n    DECLARE @x INT = 0\n    IF @a = 1\n        SET @x = 2\n    ELSE\n    BEGIN\n        SELECT @x = 1\n    END\n    WHILE @x < 9\n        SET @x += 1\nEND\nGO\nPRINT 1",
    );
    check(
        Sql,
        "CREATE TABLE #t (id INT IDENTITY(1,1), ad NVARCHAR(50)) INSERT INTO #t (ad) SELECT ad FROM k WHERE id IN (SELECT id FROM z)",
        "CREATE TABLE #t (\n    id INT IDENTITY(1, 1),\n    ad NVARCHAR(50)\n)\nINSERT INTO #t (ad)\nSELECT ad\nFROM k\nWHERE id IN (\n    SELECT id\n    FROM z\n)",
    );
    check(
        Sql,
        "SELECT CASE WHEN a = 1 THEN 'x  y' ELSE N'ş' END AS k, * FROM [a  b] -- not\nWHERE a = 1",
        "SELECT\n    CASE WHEN a = 1 THEN 'x  y' ELSE N'ş' END AS k,\n    *\nFROM [a  b] -- not\nWHERE a = 1",
    );
    assert_eq!(
        small(
            Sql,
            "SELECT  a , b -- not\nFROM /* x */ t /*+ ipucu */\nWHERE a >= - 1\n\nGO\nSELECT 'a  b'"
        ),
        "SELECT a,b FROM t /*+ ipucu */ WHERE a>= - 1\nGO\nSELECT 'a  b'"
    );
    assert_eq!(small(Sql, "SET @a = @@ROWCOUNT"), "SET @a=@@ROWCOUNT");
    // Dizge sınırı belirsizse belgeye dokunulmaz.
    let bad = |t: &str| reformat(t.as_bytes(), Sql, None).unwrap_err().0;
    assert_eq!(bad("SELECT 'it\\'s  x'"), 10);
    assert_eq!(bad("SELECT 'a"), 7);
    assert_eq!(small(Sql, "SELECT 'C:\\' , 1"), "SELECT 'C:\\',1");
}

#[test]
fn css() {
    check(
        Syntax::Css,
        "@media (max-width:600px){a:hover,.b>.c{color:red;margin:0 auto;}}body{font:12px/1.5 \"A  B\",serif}",
        "@media (max-width:600px) {\n    a:hover,\n    .b > .c {\n        color: red;\n        margin: 0 auto;\n    }\n}\n\nbody {\n    font: 12px/1.5 \"A  B\", serif\n}",
    );
    check(
        Syntax::Scss,
        "$a:1px;.x{&:hover{color:$a}// not\n@if $a==1{b:c}@else{d:e}}",
        "$a: 1px;\n.x {\n    &:hover {\n        color: $a\n    } // not\n    @if $a==1 {\n        b: c\n    } @else {\n        d: e\n    }\n}",
    );
    assert_eq!(
        small(
            Syntax::Css,
            "/* n */ a :hover , b > c {\n  width : calc( 1px + 2px ) ;\n  background: url(a;b//c)\n}\n/*! lisans */"
        ),
        "a :hover,b>c{width:calc(1px + 2px);background:url(a;b//c)}/*! lisans */"
    );
    assert!(reformat(b"a{b:c", Syntax::Css, Some(&style())).is_err());
}

#[test]
fn markup() {
    check(
        Syntax::Xml,
        "<?xml version=\"1.0\"?><a><b x=\"1  2\"  y='2'/><c>metin  <i> x</i></c><!-- n --><d><e> </e></d></a>",
        "<?xml version=\"1.0\"?>\n<a>\n    <b x=\"1  2\" y='2'/>\n    <c>metin  <i> x</i></c><!-- n -->\n    <d>\n        <e> </e>\n    </d>\n</a>",
    );
    assert_eq!(
        small(Syntax::Xml, "<a>\n <!-- n -->\n <b> x </b>\n <c/>\n</a>"),
        "<a><b> x </b><c/></a>"
    );
    assert_eq!(reformat(b"<a><b></a>", Syntax::Xml, None).unwrap_err().0, 6);
    check(
        Syntax::Html,
        "<!DOCTYPE html><html><head><title>X</title><script>\n var a  = 1;\n</script></head><body><p>Bir <b>iki</b>!</p><ul><li>a</li><li>b</li></ul><pre>\n a\n</pre></body></html>",
        "<!DOCTYPE html>\n<html>\n<head>\n    <title>X</title>\n    <script>\n var a  = 1;\n</script>\n</head>\n<body>\n    <p>Bir <b>iki</b>!</p>\n    <ul>\n        <li>a</li>\n        <li>b</li>\n    </ul>\n    <pre>\n a\n</pre>\n</body>\n</html>",
    );
    // Satır içi öğelerin arasındaki boşluk görünümdür: ne eklenir ne silinir.
    assert_eq!(
        small(
            Syntax::Html,
            "<div>\n  <b>a</b>\n  <i>b</i><u>c</u>  <!-- n -->\n</div>"
        ),
        "<div><b>a</b> <i>b</i><u>c</u></div>"
    );
    assert!(reformat(b"<div>@if (x) { <p>a</p> }</div>", Syntax::Html, None).is_err());
}

#[test]
fn script() {
    use Syntax::{JavaScript, TypeScript};
    check(
        JavaScript,
        "const f=(x)=>{if(x){return{a:1,b:[1,2]}}else{for(let i=0;i<3;i++){g(x?1:-1);}}};",
        "const f = (x) => {\n    if (x) {\n        return {a: 1, b: [1, 2]}\n    } else {\n        for (let i = 0; i<3; i++) {\n            g(x ? 1 : -1);\n        }\n    }\n};",
    );
    check(
        JavaScript,
        "switch(a){case 1:x();break;default:y()}\n/**\n* belge\n*/\nfunction z(){\nreturn a\n.b(/a  b/g)\n}",
        "switch (a) {\n    case 1: x();\n        break;\n    default: y()\n}\n/**\n * belge\n */\nfunction z() {\n    return a\n        .b(/a  b/g)\n}",
    );
    check(
        TypeScript,
        "interface A<T=string>{a:string;b?:number}\nconst f=<T>(x:T):Array<T>=>{return [x]}",
        "interface A<T = string> {\n    a: string;\n    b?: number\n}\nconst f = <T>(x: T): Array<T> => {\n    return [x]\n}",
    );
    // Noktalı virgülsüz yazımda anlam taşıyan satır sonları kalır.
    assert_eq!(
        small(
            JavaScript,
            "let a = 1 // n\nlet b = a + +a /* x\n */ let c = `a  b`\nreturn\na\n++b;/re  x/.test(c)"
        ),
        "let a=1\nlet b=a+ +a\nlet c=`a  b`\nreturn\na\n++b;/re  x/.test(c)"
    );
    // Üslü sayı bölünmez, onaltılık sayıdan sonraki artı işleçtir.
    check(JavaScript, "f(3.4e+38,-1E-7,0xe+1)", "f(3.4e+38, -1E-7, 0xe + 1)");
    assert_eq!(
        reformat(b"x = <div>a  b</div>", JavaScript, None).unwrap_err().0,
        4
    );
}

#[test]
fn indentation_follows_settings_and_selection() {
    use crate::{Op, OpContext, apply};
    use rp_text::{Buffer, Eol};
    let ctx = |syntax| OpContext {
        tab_width: 4,
        eol: Eol::CrLf,
        line_comment: None,
        insert_spaces: false,
        syntax,
        format: FormatOptions::default(),
    };
    let run = |text: &str, sel: Range<usize>, syntax| {
        let mut b = Buffer::from_bytes(text.as_bytes().to_vec());
        let sels = [Selection {
            anchor: sel.start,
            head: sel.end,
        }];
        let c = apply(Op::Format, &b.snapshot(), &sels, &ctx(syntax)).unwrap();
        b.edit(&c.edits, &sels, &c.selections, false).unwrap();
        let s = b.snapshot();
        (
            String::from_utf8(s.read(0..s.len())).unwrap(),
            c.selections[0].range(),
        )
    };
    // İmleç sözcüğünde kalır.
    let (text, caret) = run("a{b:c}", 4..4, Some(Syntax::Css));
    assert_eq!(
        (text.as_str(), &text[caret.start..]),
        ("a {\r\n\tb: c\r\n}", " c\r\n}")
    );
    // Seçimin girintisi korunur; SQL içindeki JSON tanınır.
    let (text, _) = run("x\r\n  [1]", 5..8, Some(Syntax::Sql));
    assert_eq!(text, "x\r\n  [\r\n  \t1\r\n  ]");
    // Dili bilinmeyen belge içeriğinden anlaşılır.
    assert_eq!(run("<a><b/></a>", 0..0, None).0, "<a>\r\n\t<b/>\r\n</a>");
}

/// Rastgele parça dizileri: çökmez; başarılı sonuç yeniden biçimlenince değişmez. Anlamsız
/// girdide işlem "içerik değişecekti" diyerek vazgeçebilir, `allowed` bunun binde oranıdır.
fn soup(syntax: Syntax, parts: &'static [&'static str], allowed: usize) {
    let one = proptest::sample::select(parts);
    let gap = proptest::sample::select(&["", "", " ", " ", "\n", "\n\n\n", "  \n\t"][..]);
    let doc = proptest::collection::vec((one, gap), 1..24);
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    let (mut bad, mut total) = (vec![], 0);
    for _ in 0..10_000 {
        let doc = proptest::strategy::ValueTree::current(&doc.new_tree(&mut runner).unwrap());
        let text: String = doc.iter().map(|(a, b)| format!("{a}{b}")).collect();
        let text = text.trim();
        for style in [Some(style()), Some(other()), None] {
            total += 1;
            match reformat(text.as_bytes(), syntax, style.as_ref()) {
                Ok(out) => {
                    let again = reformat(&out, syntax, style.as_ref());
                    if again.as_ref() != Ok(&out) {
                        bad.push((
                            text.to_owned(),
                            String::from_utf8(out).unwrap(),
                            again.map(|a| String::from_utf8(a).unwrap()),
                        ));
                    }
                }
                Err((_, UNSAFE)) => bad.push((text.to_owned(), String::new(), Err((0, UNSAFE)))),
                Err(_) => total -= 1,
            }
        }
    }
    bad.sort_by_key(|b| b.0.len());
    for (text, out, again) in bad.iter().take(12) {
        println!("{text:?}\n   {out:?}\n   {:?}", again.as_ref().map_err(|e| e.1.1));
    }
    println!("{syntax:?}: {} / {total}", bad.len());
    assert!(
        bad.len() * 1000 <= total * allowed,
        "{syntax:?}: {} / {total}",
        bad.len()
    );
}

#[test]
fn random_sql() {
    soup(
        Syntax::Sql,
        &[
            "SELECT",
            "a",
            "b.c",
            "*",
            ",",
            ",",
            "(",
            ")",
            "(",
            ")",
            "FROM",
            "WHERE",
            "AND",
            "=",
            "-",
            "1",
            "'x  y'",
            "[a b]",
            "CASE",
            "WHEN",
            "THEN",
            "ELSE",
            "END",
            "BEGIN",
            "IF",
            "GO",
            "\nGO\n",
            ";",
            "-- n\n",
            "/* y  z */",
            "SET",
            "UPDATE",
            "INSERT",
            "INTO",
            "VALUES",
            "LEFT",
            "JOIN",
            "ON",
            "CREATE",
            "TABLE",
            "PROC",
            "AS",
            "WITH",
            "@x",
            "UNION",
            "BETWEEN",
            "LOOP",
            "TOP",
            "DECLARE",
            "TRY",
            "ORDER",
            "BY",
            "<",
            ">",
        ],
        5,
    );
}

#[test]
fn random_css() {
    let parts = &[
        "a",
        ".b",
        "#c",
        "{",
        "}",
        "{",
        "}",
        ";",
        ":",
        ",",
        "(",
        ")",
        ">",
        "+",
        "color: red;",
        "a:hover",
        "/* x  y */",
        "'a  b'",
        "@media",
        "url(a b)",
        "!important",
        "--v",
        "$x",
        "&",
        "-1px",
        "@else",
        "/*! k */",
    ];
    soup(Syntax::Css, parts, 0);
    soup(
        Syntax::Scss,
        &[
            "a", "{", "}", ";", ":", ",", "// n\n", "/* y */", "#{$a}", "@if", "@else", "(", ")", "$x: 1;",
            "&:hover",
        ],
        0,
    );
}

#[test]
fn random_markup() {
    soup(
        Syntax::Xml,
        &[
            "<a>",
            "</a>",
            "<a>",
            "</a>",
            "<b/>",
            "<!-- x  y -->",
            "<b c = '1  2'\n d=\"\"/>",
            "<a></a>",
            "<?p q?>",
            "metin",
            "<![CDATA[ x ]]>",
        ],
        0,
    );
    soup(
        Syntax::Html,
        &[
            "<div>",
            "</div>",
            "<p>",
            "</p>",
            "<b>",
            "</b>",
            "<li>",
            "<ul>",
            "</ul>",
            "<br>",
            "x",
            "y z",
            "<!-- n -->",
            "<!--[if IE]-->",
            "<pre> a\n  b </pre>",
            "<script>a  b</script>",
            "{{ a  b }}",
            "<td>",
            "</tr>",
            "<head>",
            "</head>",
            "<img src=x\n alt='a  b' >",
            "<",
            "a < b",
        ],
        1,
    );
}

#[test]
fn random_script() {
    soup(
        Syntax::JavaScript,
        &[
            "a",
            "b",
            "1",
            "1.5",
            "{",
            "}",
            "{",
            "}",
            "(",
            ")",
            "(",
            ")",
            "[",
            "]",
            ";",
            ";",
            ",",
            ":",
            "?",
            "=",
            "=>",
            "+",
            "++",
            "-",
            "/",
            "/x y/g",
            "'s  t'",
            "`t  ${a + {b:1}.b}  `",
            "// n\n",
            "/* y\n * z */",
            "/* y\nz */",
            "if",
            "else",
            "for",
            "switch",
            "case",
            "default",
            "return",
            "function",
            "class",
            ".",
            "...",
            "?.",
            "&&",
            "|",
            "/*! k */",
            "\n",
        ],
        10,
    );
}

/// Elle çalıştırılır: `FORMAT_LIST` dosyasındaki yolları okur, `FORMAT_OUT` varsa sonucu oraya yazar.
#[test]
#[ignore = "gerçek dosyalar gerekir"]
fn real_files() {
    let list = std::fs::read_to_string(std::env::var("FORMAT_LIST").unwrap()).unwrap();
    let out_dir = std::env::var("FORMAT_OUT").ok();
    let (mut ok, mut slow) = (
        std::collections::BTreeMap::<String, [usize; 4]>::new(),
        std::time::Duration::ZERO,
    );
    for (n, path) in list.lines().enumerate() {
        let ext = path.rsplit('.').next().unwrap().to_owned();
        let syntax = match ext.as_str() {
            "js" | "mjs" | "cjs" => Syntax::JavaScript,
            "ts" => Syntax::TypeScript,
            "css" => Syntax::Css,
            "scss" | "less" => Syntax::Scss,
            "html" | "htm" => Syntax::Html,
            "sql" => Syntax::Sql,
            _ => Syntax::Xml,
        };
        let Ok(data) = std::fs::read(path) else { continue };
        let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&data).trim_ascii();
        for (i, style) in [Some(style()), None].into_iter().enumerate() {
            let count = ok.entry(ext.clone()).or_default();
            let t = std::time::Instant::now();
            let r = reformat(data, syntax, style.as_ref());
            if t.elapsed() > slow {
                slow = t.elapsed();
                println!("en yavaş {slow:?} {} bayt {path}", data.len());
            }
            match r {
                Ok(out) => {
                    count[0] += 1;
                    if reformat(&out, syntax, style.as_ref()).as_ref() != Ok(&out) {
                        count[3] += 1;
                        println!("KARARSIZ {i} {path}");
                    }
                    if let Some(d) = &out_dir {
                        std::fs::write(format!("{d}/{n}_{i}.{ext}"), out).unwrap();
                    }
                }
                Err((_, UNSAFE)) => {
                    count[2] += 1;
                    println!("GÜVENSİZ {i} {path}");
                }
                Err((at, cause)) => {
                    count[1] += 1;
                    println!("HATA {i} {path}@{at}: {}", cause.1);
                }
            }
        }
    }
    println!("tamam/hata/güvensiz/kararsız: {ok:?}");
}
