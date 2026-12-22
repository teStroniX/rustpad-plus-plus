//! İki belgenin satır farkı ve değişen satırların içindeki farklar.
mod lines;
mod pair;

use imara_diff::{Algorithm, Diff, InternedInput};
use rp_text::Snapshot;
use std::hash::{BuildHasher, RandomState};
use std::ops::Range;

/// Bundan uzun satırların içi karşılaştırılmaz.
const MAX_LINE: usize = 4096;
/// Bir karşılaştırmada satır içi farkı aranacak en fazla metin (bayt).
const INNER_BUDGET: usize = 8 << 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// ASCII boşluk ve sekmeler karşılaştırmaya girmez.
    pub ignore_space: bool,
}

/// Farklı satır aralıkları (0 tabanlı). Biri boş olabilir; o zaman satırlar yalnız öbür taraftadır.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub left: Range<usize>,
    pub right: Range<usize>,
}

/// Satır numarası ve satır başına göre değişen bayt aralığı.
pub type Inner = (usize, Range<usize>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comparison {
    /// Sıralı; aralarında her zaman en az bir ortak satır vardır.
    pub hunks: Vec<Hunk>,
    /// Farkların ekrandaki dizilişi: benzer satırlar karşı karşıya gelsin diye bölünmüş hâli.
    /// Her parçada satırlar baştan sırayla eşleşir, artanın karşısı boştur.
    pub parts: Vec<Hunk>,
    /// Sol ve sağ; sıralı.
    pub inner: [Vec<Inner>; 2],
    /// Satırların en az birinde satır sonu türü farklı. Yalnızca hiç fark yoksa anlamlıdır.
    pub eol_differs: bool,
}

/// Satır sonu türü (CRLF/LF) fark sayılmaz. İki belgenin de indeksi hazır olmalıdır.
pub fn compare(left: &Snapshot, right: &Snapshot, o: Options) -> Comparison {
    // Metin yerine 64 bitlik özet tutulur: bellek satır sayısıyla sınırlı kalır.
    let state = RandomState::new();
    let ((a, ends_a), (b, ends_b)) = std::thread::scope(|t| {
        let a = t.spawn(|| line_hashes(left, o, &state));
        let b = line_hashes(right, o, &state);
        (a.join().expect("satır özetleri"), b)
    });
    let mut input = InternedInput::default();
    input.update_before(a.into_iter());
    input.update_after(b.into_iter());
    let hunks = lines::diff(&input);
    let parts = pair::parts(left, right, &hunks);
    let inner = inner(left, right, &parts, o);
    Comparison {
        hunks,
        parts,
        inner,
        eol_differs: ends_a != ends_b,
    }
}

/// Satır özetleri ve satır sonlarının (CR var/yok) sıralı özeti.
fn line_hashes(s: &Snapshot, o: Options, state: &RandomState) -> (Vec<u64>, u64) {
    let mut out = Vec::with_capacity(s.line_count());
    let mut squeezed: Vec<u8> = vec![];
    let mut ends = 1u64;
    let mut push = |line: &[u8]| {
        let cr = line.last() == Some(&b'\r');
        ends = ends.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (cr as u64 + 1);
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        out.push(if o.ignore_space {
            squeezed.clear();
            squeezed.extend(line.iter().filter(|b| !is_space(**b)));
            state.hash_one(&squeezed[..])
        } else {
            state.hash_one(line)
        });
    };
    // Parça sınırına denk gelen satır burada birleştirilir.
    let mut carry: Vec<u8> = vec![];
    for c in s.chunks(0..s.len()) {
        let mut from = 0;
        for i in memchr::memchr_iter(b'\n', c) {
            if carry.is_empty() {
                push(&c[from..i]);
            } else {
                carry.extend_from_slice(&c[from..i]);
                push(&carry);
                carry.clear();
            }
            from = i + 1;
        }
        carry.extend_from_slice(&c[from..]);
    }
    push(&carry);
    (out, ends)
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r')
}

/// Karşılıklı satırların içindeki farklar.
fn inner(left: &Snapshot, right: &Snapshot, parts: &[Hunk], o: Options) -> [Vec<Inner>; 2] {
    let mut out = [vec![], vec![]];
    let mut budget = INNER_BUDGET;
    for h in parts {
        for (l, r) in h.left.clone().zip(h.right.clone()) {
            let (Some(a), Some(b)) = (left.line_range(l), right.line_range(r)) else {
                continue;
            };
            if a.len().max(b.len()) > MAX_LINE {
                continue;
            }
            let Some(rest) = budget.checked_sub(a.len() + b.len()) else {
                return out;
            };
            budget = rest;
            let [x, y] = line_diff(&left.read(a), &right.read(b), o);
            out[0].extend(x.into_iter().map(|w| (l, w)));
            out[1].extend(y.into_iter().map(|w| (r, w)));
        }
    }
    out
}

/// Sözcükler bütün, diğer karakterler tek tek.
fn tokens(line: &[u8], o: Options) -> Vec<Range<usize>> {
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80;
    let mut out = vec![];
    let mut i = 0;
    while i < line.len() {
        let start = i;
        i += 1;
        if word(line[start]) {
            while i < line.len() && word(line[i]) {
                i += 1;
            }
        }
        if !(o.ignore_space && is_space(line[start])) {
            out.push(start..i);
        }
    }
    out
}

/// Satırlar neredeyse tümüyle farklıysa boştur; o zaman satırın tamamı değişmiştir.
fn line_diff(a: &[u8], b: &[u8], o: Options) -> [Vec<Range<usize>>; 2] {
    let (ta, tb) = (tokens(a, o), tokens(b, o));
    let mut input = InternedInput::default();
    input.update_before(ta.iter().map(|r| &a[r.clone()]));
    input.update_after(tb.iter().map(|r| &b[r.clone()]));
    let mut d = Diff::compute(Algorithm::Myers, &input);
    d.postprocess_no_heuristic(&input);
    let solid = |line: &[u8], r: &Range<usize>| if is_space(line[r.start]) { 0 } else { r.len() };
    let total = |line: &[u8], t: &[Range<usize>]| t.iter().map(|r| solid(line, r)).sum::<usize>();
    let same: usize = (ta.iter().enumerate())
        .filter(|(i, _)| !d.is_removed(*i as u32))
        .map(|(_, r)| solid(a, r))
        .sum();
    if same * 4 < total(a, &ta).max(total(b, &tb)) {
        return Default::default();
    }
    let mut out = [vec![], vec![]];
    let span = |t: &[Range<usize>], r: Range<u32>| {
        (!r.is_empty()).then(|| t[r.start as usize].start..t[r.end as usize - 1].end)
    };
    for h in d.hunks() {
        out[0].extend(span(&ta, h.before));
        out[1].extend(span(&tb, h.after));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use rp_text::{Buffer, Edit};

    fn snap(t: &str) -> Snapshot {
        Buffer::from_bytes(t.into()).snapshot()
    }
    fn diff(a: &str, b: &str, o: Options) -> Comparison {
        compare(&snap(a), &snap(b), o)
    }
    fn hunks(a: &str, b: &str) -> Vec<(Range<usize>, Range<usize>)> {
        let d = diff(a, b, Options::default());
        d.hunks.into_iter().map(|h| (h.left, h.right)).collect()
    }
    const SPACE: Options = Options { ignore_space: true };

    #[test]
    fn finds_added_removed_and_changed_lines() {
        assert_eq!(hunks("a\nb\nc", "a\nb\nc"), []);
        assert_eq!(hunks("a\nc", "a\nb\nc"), [(1..1, 1..2)]);
        assert_eq!(hunks("a\nb\nc", "a\nc"), [(1..2, 1..1)]);
        assert_eq!(hunks("a\nb\nc\nd", "a\nx\ny\nc\n"), [(1..2, 1..3), (3..4, 4..5)]);
        assert_eq!(hunks("", "a"), [(0..1, 0..1)]);
        assert_eq!(hunks("", ""), []);
    }

    #[test]
    fn repeated_lines_slide_down_and_merge() {
        // Eklenen işlev, kapanış ayracıyla birlikte gösterilir.
        assert_eq!(hunks("a {\n}\nson", "a {\n}\nb {\n}\nson"), [(2..2, 2..4)]);
        assert_eq!(hunks("x\nx\ny", "x\nx\nx\nx\ny"), [(2..2, 2..4)]);
    }

    #[test]
    fn line_endings_do_not_count() {
        assert_eq!(hunks("a\r\nb\r\n", "a\nb\n"), []);
        assert_eq!(hunks("a\nb", "a\nb\n"), [(2..2, 2..3)]);
    }

    #[test]
    fn mixed_line_endings_are_noticed() {
        let eol = |a, b| diff(a, b, Options::default()).eol_differs;
        assert!(eol("a\nb\nc\r\n", "a\nb\nc\n"));
        assert!(eol("a\r\nb\n", "a\nb\r\n"));
        assert!(!eol("a\r\nb\n", "a\r\nb\n"));
    }

    #[test]
    fn whitespace_can_be_ignored() {
        assert_eq!(diff("if (a) b", "if(a)\t b", SPACE).hunks, []);
        assert_eq!(diff("a b", "a  b", Options::default()).hunks.len(), 1);
        let d = diff("x = 1;", "x=2;", SPACE);
        assert_eq!(d.inner, [vec![(0, 4..5)], vec![(0, 2..3)]]);
    }

    #[test]
    fn marks_the_changed_words() {
        let d = diff(
            "ortak\nşu fiyat 100 TL",
            "ortak\nşu fiyat 250 TL",
            Options::default(),
        );
        assert_eq!(d.inner, [vec![(1, 10..13)], vec![(1, 10..13)]]);
        let d = diff("a b c", "a c", Options::default());
        assert_eq!(d.inner[1], []);
        assert_eq!(d.inner[0].len(), 1);
        // Benzemeyen satırlarda tek tük ortak harf işaretlenmez.
        let d = diff("tamamen başka", "hiç ilgisi yok", Options::default());
        assert_eq!(d.inner, [vec![], vec![]]);
    }

    fn parts(a: &str, b: &str) -> Vec<(Range<usize>, Range<usize>)> {
        let d = diff(a, b, Options::default());
        assert_eq!(d.hunks.len(), 1);
        d.parts.into_iter().map(|h| (h.left, h.right)).collect()
    }

    #[test]
    fn similar_lines_face_each_other() {
        let date = "DECLARE @TARIH SMALLDATETIME, @BASTARIH SMALLDATETIME, @GUN INT";
        let sql = "DECLARE @SQLString NVARCHAR(4000),@X_CURSOR CURSOR, @GOREVNO VARCHAR(30)";
        let sql2 = &sql.replace("DECLARE", "DECLARE ");
        assert_eq!(
            parts(&format!("{date}\n{sql}"), sql2),
            [(0..1, 0..0), (1..2, 0..1)]
        );
        assert_eq!(
            parts(sql2, &format!("{date}\n{sql}")),
            [(0..0, 0..1), (0..1, 1..2)]
        );
        // Satır içi fark da benzeriyle hesaplanır: yalnızca fazladan boşluk.
        let d = diff(&format!("{date}\n{sql}"), sql2, Options::default());
        assert_eq!(d.inner, [vec![], vec![(0, 8..9)]]);
        // Benzer çiftin iki yanındaki satırlar.
        let (a, b) = (format!("eski not\n{sql}\nson"), format!("{sql2}\nyeni bir\niki"));
        assert_eq!(parts(&a, &b), [(0..1, 0..0), (1..3, 0..3)]);
    }

    #[test]
    fn unrelated_or_equally_similar_lines_pair_in_order() {
        assert_eq!(parts("elma\narmut", "kiraz\nnar\nayva"), [(0..2, 0..3)]);
        assert_eq!(parts("tutar = 10", "tutar = 20\ntutar = 30"), [(0..1, 0..2)]);
        // Kısa ayraç, anlamlı satırın eşleşmesini bozmaz.
        let call = "    hesapla(fiyat, adet, oran)";
        let a = format!("{call}\n }}");
        let b = format!("  }}\n{call};");
        assert_eq!(parts(&a, &b), [(0..0, 0..1), (0..2, 1..2)]);
    }

    #[test]
    fn pieces_of_an_edited_document_are_joined() {
        let mut b = Buffer::from_bytes("bir\niki\nüç".into());
        let edit = |r: Range<usize>, t: &str| Edit {
            range: r,
            insert: t.into(),
        };
        b.edit(&[edit(5..6, "K"), edit(7..7, "\r")], &[], &[], false)
            .unwrap();
        let d = compare(&b.snapshot(), &snap("bir\niKi\nüç"), Options::default());
        assert_eq!(d.hunks, []);
    }

    /// Farklar dışındaki satırlar birebir aynıdır ve iki tarafta aynı sayıdadır.
    fn check(a: &str, b: &str, o: Options) {
        let d = diff(a, b, o);
        let norm = |l: &str| {
            let l = l.strip_suffix('\r').unwrap_or(l);
            if o.ignore_space {
                l.replace([' ', '\t', '\r'], "")
            } else {
                l.into()
            }
        };
        let (x, y): (Vec<_>, Vec<_>) = (
            a.split('\n').map(norm).collect(),
            b.split('\n').map(norm).collect(),
        );
        let (mut i, mut j) = (0, 0);
        for h in &d.hunks {
            assert!(!h.left.is_empty() || !h.right.is_empty());
            assert!(i == 0 && j == 0 || h.left.start > i, "bitişik farklar");
            assert_eq!(x[i..h.left.start], y[j..h.right.start]);
            (i, j) = (h.left.end, h.right.end);
        }
        assert_eq!(x[i..], y[j..]);
        // Parçalar farkları sırayla, eksiksiz kaplar.
        let mut parts = d.parts.iter();
        for h in &d.hunks {
            let (mut l, mut r) = (h.left.start, h.right.start);
            while (l, r) != (h.left.end, h.right.end) {
                let p = parts.next().expect("eksik parça");
                assert!(!p.left.is_empty() || !p.right.is_empty());
                assert_eq!((l, r), (p.left.start, p.right.start));
                (l, r) = (p.left.end, p.right.end);
                assert!(l <= h.left.end && r <= h.right.end);
            }
        }
        assert!(parts.next().is_none());
        for (side, lines) in [a, b].iter().zip(&d.inner) {
            let text: Vec<_> = side.split('\n').collect();
            for (l, r) in lines {
                assert!(text[*l].get(r.clone()).is_some_and(|t| !t.is_empty()));
            }
        }
    }

    proptest! {
        #[test]
        fn unchanged_lines_match(a in "[ab \nç\r]{0,60}", b in "[ab \nç\r]{0,60}", s: bool) {
            check(&a, &b, Options { ignore_space: s });
        }
    }

    proptest! {
        /// Çok yinelenen uzun içerik kayan pencereyle karşılaştırılır.
        #[test]
        fn repetitive_text_matches(a in "([ab]\n){0,150}", b in "([ab]\n){0,150}", s: bool) {
            check(&a, &b, Options { ignore_space: s });
        }
    }

    /// Ölçüm: `cargo test --release -p rp-diff -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn speed() {
        let line = |i: usize| {
            format!(
                "2026-12-22 10:00:00 INFO istek {i} kullanıcı={} süre=12ms\n",
                i % 977
            )
        };
        let a: String = (0..2_000_000).map(line).collect();
        let few: String = (0..2_000_000)
            .filter(|i| i % 5000 != 7)
            .map(|i| {
                if i % 3000 == 1 {
                    line(i).replace("12ms", "13ms")
                } else {
                    line(i)
                }
            })
            .collect();
        let all: String = (0..2_000_000).map(|i| line(i).replace("INFO", "WARN")).collect();
        let shuffled: String = (0..2_000_000).map(|i| line(i * 7_919 % 2_000_000)).collect();
        let many: String = (0..2_000_000).filter(|i| i % 40 != 7).map(line).collect();
        let half: String = (0..2_000_000)
            .map(|i| line(if i % 2 == 0 { i } else { i + 5_000_000 }))
            .collect();
        let noise = |seed: u64| -> String {
            let mut x = seed;
            let mut next = || {
                x = x
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                (x >> 40) % 50
            };
            (0..300_000).map(|_| format!("durum {}\n", next())).collect()
        };
        println!("{} MB", a.len() >> 20);
        let a = snap(&a);
        for (name, b) in [
            ("az fark", few),
            ("hepsi farklı", all),
            ("karışık", shuffled),
            ("çok fark", many),
            ("yarısı farklı", half),
        ] {
            let b = snap(&b);
            let t = std::time::Instant::now();
            let d = compare(&a, &b, Options::default());
            println!("{name}: {:?}, {} fark", t.elapsed(), d.hunks.len());
        }
        // Benzer satırlı, uzunluğu farklı bloklar: eşleştirmenin en pahalı hâli.
        let blocks = |k: usize, extra: usize| -> String {
            let block = |b: usize| -> String {
                let rows = (0..400 + extra).map(|i| line(b * 1000 + i * 3 + k));
                rows.chain([format!("== blok {b}\n")]).collect()
            };
            (0..300).map(block).collect()
        };
        let (x, y) = (snap(&blocks(0, 0)), snap(&blocks(1, 50)));
        let t = std::time::Instant::now();
        let d = compare(&x, &y, Options::default());
        println!("benzer bloklar: {:?}, {} parça", t.elapsed(), d.parts.len());
        let (x, y) = (snap(&noise(1)), snap(&noise(2)));
        let t = std::time::Instant::now();
        let d = compare(&x, &y, Options::default());
        println!(
            "300 bin rastgele tekrar: {:?}, {} fark",
            t.elapsed(),
            d.hunks.len()
        );
    }
}
