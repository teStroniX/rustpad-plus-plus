use super::*;
use proptest::prelude::*;
use rp_text::Buffer;
use scan::Source;
use std::fs;
use std::sync::Mutex;

/// Her parçası `size` bayt olan kaynak; kopyalanan toplam baytı izlemez, yalnız böler.
struct Tiny {
    data: Vec<u8>,
    size: usize,
}

impl Source for Tiny {
    fn len(&self) -> usize {
        self.data.len()
    }
    fn chunks(&self, r: Range<usize>) -> impl Iterator<Item = &[u8]> {
        // Parça sınırları piece tree'deki gibi belgeye göre sabittir.
        let (size, end) = (self.size, r.end);
        let mut pos = r.start;
        std::iter::from_fn(move || {
            let next = end.min((pos / size + 1) * size);
            let c = (pos < end).then(|| &self.data[pos..next]);
            pos = next;
            c
        })
    }
}

fn query(pattern: &str, flags: &str) -> Query {
    Query {
        pattern: pattern.into(),
        regex: flags.contains('r'),
        case_sensitive: flags.contains('c'),
        whole_word: flags.contains('w'),
    }
}

fn matcher(pattern: &str, flags: &str) -> Matcher {
    Matcher::new(&query(pattern, flags)).unwrap()
}

fn all<S: Source>(m: &Matcher, s: &S, r: Range<usize>) -> Vec<Range<usize>> {
    let mut v = vec![];
    m.scan(s, &Cancel::default()).each(r, &mut |x| {
        v.push(x);
        assert!(v.len() <= s.len() + 1, "sonsuz döngü");
        true
    });
    v
}

/// Eşleşme metinleri.
fn texts(pattern: &str, flags: &str, doc: &str) -> Vec<String> {
    all(&matcher(pattern, flags), &doc.as_bytes(), 0..doc.len())
        .into_iter()
        .map(|r| doc[r].to_string())
        .collect()
}

fn snap(doc: &[u8]) -> Snapshot {
    Buffer::from_bytes(doc.to_vec()).snapshot()
}

const PATTERNS: &[&str] = &[
    "a",
    "ab",
    "a+",
    "^",
    "$",
    "^$",
    "x*",
    "a*",
    r"\bab?\b",
    r"\w+",
    r"\s+",
    r"^\s*",
    r"[^b]+",
    "ş",
    "çb|a",
    r"a.*b",
    r"(?s)a.*?b",
    r"(?s)a.*b",
    r"\n",
    r"b$",
    r"^a.*$",
    r"\B",
    r"\r?\n",
    r"a{2,5}",
    r"\z",
    r"\A.",
];

fn doc() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            4 => Just("a"), 4 => Just("b"), 2 => Just(" "), 2 => Just("\n"), 2 => Just("\r\n"),
            1 => Just("\r"), 1 => Just("ş"), 1 => Just("Ç"), 1 => Just("A"), 1 => Just("😀"), 1 => Just("_"),
        ],
        0..50,
    )
    .prop_map(|v| v.concat())
}

fn tiny_limits() -> impl Strategy<Value = Limits> {
    (1usize..12, 1usize..40).prop_map(|(initial, max)| Limits {
        initial,
        max,
        span: 512,
    })
}

fn oracle(pattern: &str, case_sensitive: bool) -> regex::Regex {
    regex::RegexBuilder::new(pattern)
        .multi_line(true)
        .crlf(true)
        .case_insensitive(!case_sensitive)
        .build()
        .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1500))]

    #[test]
    fn windows_match_direct_regex(
        d in doc(), p in proptest::sample::select(PATTERNS), cs: bool,
        size in 1usize..9, limits in tiny_limits(), from in 0usize..100,
    ) {
        let mut m = matcher(p, if cs { "rc" } else { "r" });
        m.limits = limits;
        let re = oracle(p, cs);
        let want: Vec<_> = re.find_iter(&d).map(|m| m.range()).collect();
        let s = Tiny { data: d.clone().into_bytes(), size };
        prop_assert_eq!(all(&m, &s, 0..d.len()), want);

        let from = (0..=from.min(d.len())).rev().find(|&i| d.is_char_boundary(i)).unwrap();
        let want = re.find_at(&d, from).map(|m| m.range());
        prop_assert_eq!(m.scan(&s, &Cancel::default()).first(from), want);
    }

    /// Alt aralıkta küçük pencereler tek pencereyle aynı sonucu verir ve aralığı aşmaz.
    #[test]
    fn subrange_is_independent_of_windows(
        d in doc(), p in proptest::sample::select(PATTERNS), size in 1usize..9,
        limits in tiny_limits(), a in 0usize..100, b in 0usize..100,
    ) {
        let whole = matcher(p, "rc");
        let mut m = whole.clone();
        m.limits = limits;
        let (a, b) = (a.min(d.len()), b.min(d.len()));
        let r = a.min(b)..a.max(b);
        let want = all(&whole, &d.as_bytes(), r.clone());
        prop_assert!(want.iter().all(|x| x.start >= r.start && x.end <= r.end));
        prop_assert_eq!(all(&m, &Tiny { data: d.into_bytes(), size }, r), want);
    }

    /// Eşik ne olursa olsun sonuç, sayı ve konumlar tek tek uygulamayla aynıdır.
    #[test]
    fn merged_replacements_equal_plain(
        d in doc(), p in proptest::sample::select(PATTERNS), size in 1usize..9, max in 0usize..4,
        with in proptest::sample::select(&["", "yeni", "<$0>"][..]),
    ) {
        let m = matcher(p, "rc");
        let c = Cancel::default();
        let src = Tiny { data: d.clone().into_bytes(), size };
        let all_pos: Vec<usize> = (0..=d.len()).collect();
        let run = |max| replace::replace_all(&m.scan(&src, &c), 0..d.len(), with, &all_pos, max).unwrap();
        let (plain, merged) = (run(usize::MAX), run(max));
        prop_assert_eq!(plain.count, plain.edits.len());
        prop_assert_eq!(merged.count, plain.count);
        prop_assert_eq!(&merged.positions, &plain.positions);
        let apply = |e: &[Edit]| {
            let mut b = Buffer::from_bytes(d.clone().into_bytes());
            b.edit(e, &[], &[], false).unwrap();
            let s = b.snapshot();
            s.read(0..s.len())
        };
        let text = apply(&plain.edits);
        prop_assert_eq!(&apply(&merged.edits), &text);
        prop_assert!(plain.positions.is_sorted() && plain.positions.iter().all(|&p| p <= text.len()));
    }

    /// Bozuk UTF-8 içinde boş olmayan eşleşmeler bayt regex'iyle aynıdır.
    #[test]
    fn invalid_utf8(
        d in proptest::collection::vec(proptest::sample::select(&b"aab \n\xC5\x9F\xFF\x80\xF0"[..]), 0..60),
        p in proptest::sample::select(&["a", "ş", "a+", r"\bab\b", r"[^a]+", r"(?-u)\xFF", "a.*b", r"\w+"][..]),
        size in 1usize..9, limits in tiny_limits(),
    ) {
        let mut m = matcher(p, "rc");
        m.limits = limits;
        let re = regex::bytes::RegexBuilder::new(p).multi_line(true).crlf(true).build().unwrap();
        let want: Vec<_> = re.find_iter(&d).map(|m| m.range()).collect();
        let len = d.len();
        prop_assert_eq!(all(&m, &Tiny { data: d, size }, 0..len), want);
    }

    #[test]
    fn literal_prev_is_last_occurrence(
        d in doc(), p in proptest::sample::select(&["a", "ab", "aa", "aba", "ş", "a\nb", "\r\n"][..]),
        size in 1usize..9, limits in tiny_limits(), before in 0usize..100,
    ) {
        let mut m = matcher(p, "c");
        m.limits = limits;
        let before = before.min(d.len());
        let b = d.as_bytes();
        let want = (0..=before).rev()
            .find(|&i| i + p.len() <= before && b[i..].starts_with(p.as_bytes()))
            .map(|i| i..i + p.len());
        let s = Tiny { data: b.to_vec(), size };
        prop_assert_eq!(m.scan(&s, &Cancel::default()).last(before), want);
    }

    #[test]
    fn regex_prev(
        d in doc(), p in proptest::sample::select(PATTERNS), size in 1usize..9,
        limits in tiny_limits(), before in 0usize..100,
    ) {
        let mut m = matcher(p, "rc");
        let before = before.min(d.len());
        let re = oracle(p, true);
        let want = re.find_iter(&d).map(|m| m.range()).take_while(|r| r.end <= before).last();
        let s = Tiny { data: d.clone().into_bytes(), size };
        let c = Cancel::default();
        prop_assert_eq!(m.scan(&s, &c).last(before), want.clone());
        // Küçük blokta hizalama farklı olabilir; varlık ve geçerlilik değişmez.
        m.limits = limits;
        let got = m.scan(&s, &c).last(before);
        prop_assert_eq!(got.is_some(), want.is_some());
        if let Some(g) = got {
            prop_assert!(g.end <= before);
            prop_assert_eq!(m.scan(&s, &c).first(g.start), Some(g));
        }
    }
}

#[test]
fn prev_resyncs_inside_long_runs() {
    let mut m = matcher(r"\w+", "r");
    m.limits = Limits {
        initial: 4,
        max: 16,
        span: 512,
    };
    let d = format!("x {} y", "k".repeat(100));
    let c = Cancel::default();
    let s = Tiny {
        data: d.clone().into_bytes(),
        size: 3,
    };
    assert_eq!(m.scan(&s, &c).last(d.len() - 2), Some(2..102));
    // İmleç sözcüğün ortasındaysa yarım eşleşme değil, önceki sözcük döner.
    assert_eq!(m.scan(&s, &c).last(50), Some(0..1));
}

#[test]
fn unbounded_match_up_to_span_is_found() {
    let limits = Limits {
        initial: 4,
        max: 16,
        span: 100,
    };
    for shift in 0..60 {
        let mut m = matcher("(?s)a.*?b", "rc");
        m.limits = limits;
        let d = format!(
            "{}a{}b\nzz{}",
            "-".repeat(shift),
            "\n".repeat(98),
            "z".repeat(300)
        );
        let s = Tiny {
            data: d.into_bytes(),
            size: 7,
        };
        assert_eq!(m.scan(&s, &Cancel::default()).first(0), Some(shift..shift + 100));
    }
}

#[test]
fn literal_longer_than_window_across_chunks() {
    let needle = "uzunşey".repeat(100);
    let mut m = matcher(&needle, "");
    m.limits.initial = 8;
    m.limits.max = 16;
    m.limits.span = 16;
    let d = format!("uzun{}uz{}", needle.to_uppercase(), needle);
    let s = Tiny {
        data: d.clone().into_bytes(),
        size: 5,
    };
    let n = needle.len();
    assert_eq!(all(&m, &s, 0..d.len()), vec![4..4 + n, 6 + n..6 + 2 * n]);
    assert_eq!(
        m.scan(&s, &Cancel::default()).last(d.len()),
        Some(6 + n..6 + 2 * n)
    );
}

#[test]
fn turkish_case_folding() {
    let d = "istanbul ISTANBUL İSTANBUL Istanbul ıstanbul";
    assert_eq!(texts("istanbul", "", d).len(), 5);
    assert_eq!(texts("İstanbul", "", d).len(), 5);
    assert_eq!(texts("istanbul", "r", d).len(), 5);
    assert_eq!(texts("ISTANBUL", "c", d), ["ISTANBUL"]);
    assert_eq!(texts("ışık", "", "IŞIK ışık"), ["IŞIK", "ışık"]);
    assert_eq!(texts("ÇĞÖŞÜ", "", "çğöşü"), ["çğöşü"]);
    assert_eq!(texts("[ı]", "r", "iIİı").len(), 4);
    assert_eq!(texts("[^i]", "r", "iIx"), ["x"]);
}

#[test]
fn whole_word() {
    assert_eq!(texts("ev", "w", "ev evet Ev sev ev_ şev ev."), ["ev", "Ev", "ev"]);
    assert_eq!(texts("C++", "w", "C++ xC++ C++11 (C++)").len(), 3);
    assert_eq!(texts(r"C\+\+", "rw", "C++ xC++ C++11 (C++)").len(), 3);
    assert_eq!(texts("(x", "w", "f(x) f(xy)"), ["(x"]);
    assert_eq!(texts("a|ab", "rwc", "ab a"), ["ab", "a"]);
    assert_eq!(texts("şey", "w", "bişey şey şeyi"), ["şey"]);
}

#[test]
fn dollar_before_crlf() {
    let d = "ab\r\nab\nab";
    let m = matcher("b$", "r");
    assert_eq!(all(&m, &d.as_bytes(), 0..d.len()), [1..2, 5..6, 8..9]);
    assert_eq!(texts("^.*$", "r", d), ["ab", "ab", "ab"]);
    // Aralık sonu satır sonu sayılmaz.
    assert!(all(&matcher("a$", "r"), &d.as_bytes(), 0..1).is_empty());
    assert!(all(&matcher("^b", "r"), &d.as_bytes(), 1..3).is_empty());
}

#[test]
fn empty_matches_step_over_whole_chars() {
    let d = "aş😀";
    let m = matcher("x*", "r");
    assert_eq!(all(&m, &d.as_bytes(), 0..d.len()), [0..0, 1..1, 3..3, 7..7]);
}

#[test]
fn replacement() {
    let s = snap("ad: Ali, ad: Ayşe".as_bytes());
    let c = Cancel::default();
    let m = matcher(r"ad: (?<isim>\w+)", "r");
    let run = |r: &str| {
        let e = m.replace_all(&s, 0..s.len(), r, &c).unwrap();
        String::from_utf8(e[1].insert.clone()).unwrap()
    };
    assert_eq!(run("<$1>"), "<Ayşe>");
    assert_eq!(run("${isim}2 $12 \\1"), "Ayşe2 Ayşe2 Ayşe");
    assert_eq!(run("$0$$1"), "ad: Ayşe$1");
    assert_eq!(run(r"\n\r\t\\\$\q"), "\n\r\t\\$\\q");
    assert_eq!(run("$ ${yok} ${1 $9"), "$ ${yok} ${1 $9");
    assert_eq!(run(""), "");
    assert_eq!(m.expand(&s, 0..7, "$1!"), b"Ali!");

    let lit = matcher("ad", "");
    let e = lit.replace_all(&s, 0..s.len(), r"$0\n", &c).unwrap();
    assert_eq!(e.len(), 2);
    assert_eq!(e[0].insert, br"$0\n");
    // Bağlama bakan desen açılırken de aynı grubu bulur.
    let m = matcher(r"\b(l?)(i)\b", "r");
    assert_eq!(m.expand(&snap(b"li"), 0..2, "$2$1"), b"il");
}

#[test]
fn replace_applies_and_undoes() {
    let mut b = Buffer::from_bytes("bir\r\niki\r\nüç".as_bytes().to_vec());
    let s = b.snapshot();
    let e = matcher("^", "r")
        .replace_all(&s, 0..s.len(), "> ", &Cancel::default())
        .unwrap();
    b.edit(&e, &[], &[], false).unwrap();
    let after = b.snapshot();
    assert_eq!(after.read(0..after.len()), "> bir\r\n> iki\r\n> üç".as_bytes());
    b.undo().unwrap();
    assert_eq!(b.snapshot().read(0..99), "bir\r\niki\r\nüç".as_bytes());
}

/// Gerçek buffer'da çok parçalı belge: harf harf eklenmiş metin.
#[test]
fn fragmented_buffer() {
    let mut b = Buffer::from_bytes("ş-ş-ş-\r\n".repeat(200).into_bytes());
    let len = b.snapshot().len();
    let edits: Vec<_> = (0..len)
        .filter(|&i| b.snapshot().byte_at(i) == Some(b'-'))
        .map(|i| Edit {
            range: i..i + 1,
            insert: "ey".into(),
        })
        .collect();
    b.edit(&edits, &[], &[], false).unwrap();
    let s = b.snapshot();
    assert!(s.chunks(0..s.len()).count() > 100);
    let text = String::from_utf8(s.read(0..s.len())).unwrap();
    for p in ["şey", "yş", r"^(şey)+$", r"\bşey", r"y\r\nş", r"\w+"] {
        let m = matcher(p, "rc");
        let want: Vec<_> = oracle(p, true).find_iter(&text).map(|m| m.range()).collect();
        assert!(!want.is_empty());
        assert_eq!(all(&m, &s, 0..s.len()), want, "{p}");
        assert_eq!(
            m.find_prev(&s, s.len(), &Cancel::default()).as_ref(),
            want.last(),
            "{p}"
        );
    }
}

/// Elle çalıştırılır: `cargo test --release -p rp-search -- --ignored --nocapture`
#[test]
#[ignore = "başarım ölçümü, 1 GB geçici dosya yazar"]
fn throughput() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("buyuk.log");
    let block = "2026-12-22 bilgi: şu işlem tamamlandı, süre 12 ms\r\n".repeat(20_000);
    let mut f = fs::File::create(&path).unwrap();
    for _ in 0..(1 << 30) / block.len() {
        f.write_all(block.as_bytes()).unwrap();
    }
    f.write_all(b"HEDEF son").unwrap();
    drop(f);
    let s = rp_text::open(&path, None).unwrap().buffer.snapshot();
    let c = Cancel::default();
    for (p, flags) in [
        ("HEDEF", "c"),
        ("hedef", ""),
        ("hedefi", ""),
        ("hedef", "w"),
        (r"HED\w+ s", "rc"),
        (r"\bHEDEF\b", "rc"),
    ] {
        let m = matcher(p, flags);
        let t = std::time::Instant::now();
        let hit = m.find_next(&s, 0, &c).is_some();
        println!("{p:12} {flags:3} ileri {:?} bulundu={hit}", t.elapsed());
        let t = std::time::Instant::now();
        m.find_prev(&s, s.len() - 9, &c);
        println!("{p:12} {flags:3} geri  {:?}", t.elapsed());
    }
}

#[test]
fn many_replacements_are_merged() {
    let doc = format!(
        "{}{}{}",
        "ab ".repeat(30_000),
        "z".repeat(3_000_000),
        " ab".repeat(30_000)
    );
    let mut b = Buffer::from_bytes(doc.clone().into_bytes());
    let s = b.snapshot();
    let c = Cancel::default();
    let m = matcher("a(b)", "rc");
    let last = doc.len() - 2;
    // Ters sırada istenen konumlar aynı sırada döner.
    let r = m
        .replace_all_mapped(&s, 0..s.len(), "$1$1x", &[doc.len(), last, last + 1, 0, 3], &c)
        .unwrap();
    assert_eq!((r.count, r.edits.len()), (60_000, 2));
    assert!(r.edits.iter().map(|e| e.insert.len()).sum::<usize>() < 500_000);
    b.edit(&r.edits, &[], &[], false).unwrap();
    let after = b.snapshot();
    assert_eq!(after.read(0..after.len()), doc.replace("ab", "bbx").as_bytes());
    let n = after.len();
    assert_eq!(r.positions, [n, n - 3, n - 3, 0, 4]);
    b.undo().unwrap();
    assert_eq!(b.snapshot().read(0..doc.len()), doc.as_bytes());
}

#[test]
fn cancellation() {
    let s = snap(&b"a".repeat(1000));
    let c = Cancel::default();
    let m = matcher("a", "");
    let mut n = 0;
    m.for_each(&s, 0..1000, &c, &mut |_| {
        n += 1;
        if n == 10 {
            c.cancel();
        }
        true
    });
    assert_eq!(n, 10);
    assert!(m.replace_all(&s, 0..1000, "", &c).is_none());
    assert!(m.find_next(&s, 0, &c).is_none() && m.find_prev(&s, 1000, &c).is_none());
}

#[test]
fn bad_patterns() {
    let err = |p: &str| {
        Matcher::new(&query(p, "r"))
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default()
    };
    assert_eq!(err("(a"), "geçersiz ifade: parantez kapatılmamış (1. karakter)");
    let e = Matcher::new(&query("ş(a", "r")).err().unwrap();
    assert_eq!(
        e.message(false),
        "invalid pattern: unclosed parenthesis (character 2)"
    );
    assert!(
        matches!(e, SearchError::BadPattern(p) if p.message(true) == "parantez kapatılmamış (2. karakter)")
    );
    assert!(err(r"(a)\1").contains("geri başvuru"));
    assert!(err(r"\p{Yok}").contains("Unicode"));
    assert!(err(r"\w{1000}{100}").contains("çok büyük"));
    assert!(err("").contains("boş"));
    // Düz metin modunda özel karakterler sorun değildir.
    assert_eq!(texts("(a", "", "((a"), ["(a"]);
}

struct Hit {
    path: std::path::PathBuf,
    hit: FolderHit,
}

impl std::ops::Deref for Hit {
    type Target = FolderHit;
    fn deref(&self) -> &FolderHit {
        &self.hit
    }
}

fn folder_query(root: &std::path::Path, q: Query) -> FolderQuery {
    FolderQuery {
        root: root.into(),
        query: q,
        include: String::new(),
        exclude: String::new(),
        respect_gitignore: true,
        open_only: false,
    }
}

fn run_folder(q: &FolderQuery, open: &[OpenFile], large: u64) -> Vec<Hit> {
    let hits = Mutex::new(vec![]);
    let sink = |f: FileHits| {
        let path = f.path.to_path_buf();
        let of = |hit| Hit {
            path: path.clone(),
            hit,
        };
        hits.lock().unwrap().extend(f.hits.into_iter().map(of));
    };
    folder::search_with(q, open, &Cancel::default(), &sink, large).unwrap();
    let mut hits = hits.into_inner().unwrap();
    hits.sort_by(|a, b| (&a.path, a.range.start).cmp(&(&b.path, b.range.start)));
    hits
}

fn folder(root: &std::path::Path, q: Query, globs: &str, gitignore: bool, large: u64) -> Vec<Hit> {
    let mut q = folder_query(root, q);
    (q.include, q.respect_gitignore) = (globs.into(), gitignore);
    run_folder(&q, &[], large)
}

fn names(hits: &[Hit]) -> Vec<&str> {
    let mut v: Vec<_> = hits
        .iter()
        .map(|h| h.path.file_name().unwrap().to_str().unwrap())
        .collect();
    v.dedup();
    v
}

#[test]
fn folder_filters() {
    let dir = tempfile::tempdir().unwrap();
    let w = |p: &str, d: &[u8]| {
        let p = dir.path().join(p);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, d).unwrap();
    };
    w("a.rs", b"bir\r\nhedef bir\r\n");
    w("b.TOML", b"hedef");
    w("c.txt", b"hedef");
    w("ikili.rs", b"hedef\0hedef");
    w("bos.rs", b"");
    w("yok/d.rs", b"hedef");
    w(".gizli.rs", b"hedef");
    w(".git/e.rs", b"hedef");
    w(".gitignore", b"yok/\n");
    let q = || query("hedef", "");
    let run = |g: &str, ig| {
        let hits = folder(dir.path(), q(), g, ig, LARGE);
        names(&hits).join(" ")
    };
    const LARGE: u64 = 1 << 20;
    assert_eq!(run("", true), ".gizli.rs a.rs b.TOML c.txt");
    assert_eq!(run("*.rs; *.toml", true), ".gizli.rs a.rs b.TOML");
    assert_eq!(run("*.rs", false), ".gizli.rs a.rs d.rs");
    assert_eq!(run("!*.rs", true), "b.TOML c.txt");
    // Büyük dosya yolu aynı sonucu verir.
    let small = folder(dir.path(), q(), "a.rs", true, LARGE);
    let large = folder(dir.path(), q(), "a.rs", true, 0);
    for h in [&small[0], &large[0]] {
        assert_eq!((h.line, h.text.as_str()), (1, "hedef bir"));
        assert_eq!((h.highlight.clone(), h.range.clone()), (0..5, 5..10));
    }
    let both = |inc: &str, exc: &str| {
        let mut f = folder_query(dir.path(), q());
        (f.include, f.exclude, f.respect_gitignore) = (inc.into(), exc.into(), false);
        names(&run_folder(&f, &[], LARGE)).join(" ")
    };
    // Klasör adı içindekileri kapsar; `./` kökü gösterir, virgül `{}` içinde ayırmaz.
    w("src/yok/f.rs", b"hedef");
    assert_eq!(both("yok", ""), "f.rs d.rs");
    assert_eq!(both("./yok", ""), "d.rs");
    assert_eq!(both("src/yok/", ""), "f.rs");
    assert_eq!(both("*.{rs,toml}, *.txt", "yok, .g*"), "a.rs b.TOML c.txt");
    assert_eq!(both("", "./yok; *.t*"), ".gizli.rs a.rs f.rs");
    let mut bad = folder_query(dir.path(), q());
    bad.include = "{a".into();
    let e = search_folder(&bad, &[], &Cancel::default(), &|_| {}).unwrap_err();
    assert_eq!(e.to_string(), "geçersiz dosya süzgeci: {a");
    assert_eq!(e.message(false), "invalid file filter: {a");
}

#[test]
fn folder_offsets_and_excerpt() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("1bom.txt"), "\u{FEFF}x hedef").unwrap();
    fs::write(dir.path().join("2cr.txt"), "bir\riki\rhedef").unwrap();
    let long = format!("{}hedef{}", "ş".repeat(500), "ğ".repeat(500));
    fs::write(dir.path().join("3uzun.txt"), &long).unwrap();
    let hits = folder(dir.path(), query("hedef", ""), "", true, 1 << 20);
    assert_eq!((hits[0].range.clone(), hits[0].text.as_str()), (2..7, "x hedef"));
    assert_eq!((hits[1].line, hits[1].text.as_str()), (2, "hedef"));
    let h = &hits[2];
    assert_eq!(h.range, 1000..1005);
    assert_eq!(&h.text[h.highlight.clone()], "hedef");
    assert!(h.text.len() < 420 && h.text.starts_with("…ş") && h.text.ends_with("ğ…"));
    assert!(!h.text.contains('\u{FFFD}'));
}

#[test]
fn folder_decodes_legacy_encodings() {
    let dir = tempfile::tempdir().unwrap();
    let text = "bir\r\nTürkçe şarkı hedef\r\n";
    let utf16: Vec<u8> = [0xFEFF]
        .into_iter()
        .chain(text.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    let path = dir.path().join("a.txt");
    fs::write(&path, &utf16).unwrap();
    // BOM'suz UTF-16
    fs::write(dir.path().join("c.txt"), &utf16[2..]).unwrap();
    // Windows-1254: ü=FC ç=E7 ş=FE ı=FD
    fs::write(
        dir.path().join("b.txt"),
        b"bir\r\nT\xFCrk\xE7e \xFEark\xFD hedef\r\n",
    )
    .unwrap();
    let hits = folder(dir.path(), query("ŞARKI", ""), "", true, 1 << 20);
    assert_eq!(names(&hits), ["a.txt", "b.txt", "c.txt"]);
    assert!(hits.iter().all(|h| h.line == 1 && h.text == "Türkçe şarkı hedef"));
}

#[test]
fn folder_cancel_stops() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "a".repeat(10_000)).unwrap();
    let c = Cancel::default();
    let n = Mutex::new(0);
    let q = folder_query(dir.path(), query("a", ""));
    search_folder(&q, &[], &c, &|_| {
        *n.lock().unwrap() += 1;
        c.cancel();
    })
    .unwrap();
    assert_eq!(*n.lock().unwrap(), 1);
    let missing = FolderQuery {
        root: dir.path().join("yok"),
        ..q
    };
    let e = search_folder(&missing, &[], &Cancel::default(), &|_| panic!()).unwrap_err();
    assert_eq!(e, SearchError::MissingRoot(missing.root.clone()));
    assert!(e.message(false).starts_with("folder not found"));
    assert!(e.message(true).starts_with("klasör bulunamadı"));
}

#[test]
fn folder_uses_the_text_of_open_files() {
    let dir = tempfile::tempdir().unwrap();
    for (n, t) in [
        ("a.txt", "hedef"),
        ("b.txt", "hedef"),
        ("c.txt", "yok"),
        ("d.md", "hedef"),
    ] {
        fs::write(dir.path().join(n), t).unwrap();
    }
    let open = |n: &str, t: &str| OpenFile {
        path: dir
            .path()
            .join(if cfg!(windows) { n.to_uppercase() } else { n.into() }),
        text: Buffer::from_bytes(t.into()).snapshot(),
    };
    let open = [open("a.txt", "boş"), open("c.txt", "yeni\nhedef")];
    let mut q = folder_query(dir.path(), query("hedef", ""));
    let hits = run_folder(&q, &open, 1 << 20);
    assert_eq!(names(&hits), ["b.txt", "c.txt", "d.md"]);
    assert_eq!((hits[1].line, hits[1].range.clone()), (1, 5..10));
    // Yalnızca açık belgeler: klasör yürünmez, var olmasa da olur.
    q.open_only = true;
    assert_eq!(run_folder(&q, &open, 0).len(), 1);
    q.exclude = "c.*".into();
    assert_eq!(run_folder(&q, &open, 0).len(), 0);
}

#[test]
fn folder_lists_files_like_it_searches() {
    let dir = tempfile::tempdir().unwrap();
    for f in ["a.txt", ".gizli", "x/b.rs", "atla/c.rs", ".git/HEAD"] {
        let p = dir.path().join(f);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "").unwrap();
    }
    fs::write(dir.path().join(".gitignore"), "atla\n").unwrap();
    let list = |ignore| {
        let out = Mutex::new(vec![]);
        list_files(dir.path(), ignore, &Cancel::default(), &|v| {
            out.lock().unwrap().extend(v)
        })
        .unwrap();
        let mut v = out.into_inner().unwrap();
        v.sort();
        let name = |p: &std::path::PathBuf| p.file_name().unwrap().to_str().unwrap().to_owned();
        v.iter().map(name).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(list(true), ".gitignore .gizli a.txt b.rs");
    assert_eq!(list(false), ".gitignore .gizli a.txt c.rs b.rs");
}

#[test]
fn selected_matches_are_replaced() {
    let s = Buffer::from_bytes("foo1 foo2 FOO3".into()).snapshot();
    let m = matcher(r"foo(\d)", "r");
    let with = |text: &str, preserve_case| Replacement {
        text: text.into(),
        preserve_case,
    };
    let c = Cancel::default();
    let (r, places) = m
        .replace_ranges(&s, &[0..4, 10..14], &with("[$1]bar", true), &[7], &c)
        .unwrap();
    let mut b = Buffer::from_bytes(s.read(0..s.len()));
    b.edit(&r.edits, &[], &[], false).unwrap();
    let now = b.snapshot();
    assert_eq!(now.read(0..now.len()), b"[1]bar foo2 [3]BAR");
    assert_eq!((r.count, r.positions, places), (2, vec![9], vec![0..6, 12..18]));
    assert_eq!(m.preview("x foo7;", 2..6, &with("$1-$0", false)), "7-foo7");
    let kept = |found: &str, new: &str| {
        String::from_utf8(crate::replace::keep_case(found.as_bytes(), new.into())).unwrap()
    };
    for (found, new, out) in [
        ("FOO", "bar", "BAR"),
        ("foo", "BAR", "bar"),
        ("Foo", "barBaz", "BarBaz"),
        ("fooBar", "Baz", "baz"),
        ("Foo-BAR", "ab-cd", "Ab-CD"),
        ("foo_Bar", "x_y", "x_Y"),
        ("123", "aB", "aB"),
    ] {
        assert_eq!(kept(found, new), out, "{found}");
    }
}

/// Elle çalıştırılır; 5 milyon eşleşmede üretme ve uygulama süresi.
#[test]
#[ignore = "başarım ölçümü"]
fn replace_throughput() {
    for (name, line) in [
        ("yoğun", "bir hedef daha\n".to_string()),
        ("seyrek", format!("hedef{}\n", "x".repeat(300))),
    ] {
        for with in ["yeni", "$1$0"] {
            let mut b = Buffer::from_bytes(line.repeat(5_000_000).into_bytes());
            let s = b.snapshot();
            let t = std::time::Instant::now();
            let e = matcher("(h)edef", "rc")
                .replace_all(&s, 0..s.len(), with, &Cancel::default())
                .unwrap();
            let made = t.elapsed();
            let t = std::time::Instant::now();
            b.edit(&e, &[], &[], false).unwrap();
            println!(
                "{name} {with}: üretme {made:?}, uygulama {:?}, {} düzenleme",
                t.elapsed(),
                e.len()
            );
        }
    }
}
