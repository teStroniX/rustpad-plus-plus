//! Crate içi testler: model karşılaştırması, indeks ilerlemesi, geri alma, dosya.

use crate::file::{open_with, save_with};
use crate::source::{BLOCK, Data, SourceHandle};
use crate::*;
use encoding_rs::{ISO_2022_JP, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1254};
use proptest::prelude::*;
use std::fs;
use std::path::PathBuf;

fn ed(range: std::ops::Range<usize>, insert: &[u8]) -> Edit {
    Edit {
        range,
        insert: insert.to_vec(),
    }
}
fn at(p: usize) -> [Selection; 1] {
    [Selection::caret(p)]
}
fn all(b: &Buffer) -> Vec<u8> {
    let s = b.snapshot();
    s.read(0..s.len())
}
fn splice(model: &[u8], edits: &[Edit]) -> Vec<u8> {
    let (mut out, mut pos) = (vec![], 0);
    for e in edits {
        out.extend_from_slice(&model[pos..e.range.start]);
        out.extend_from_slice(&e.insert);
        pos = e.range.end;
    }
    out.extend_from_slice(&model[pos..]);
    out
}

/// Görüntünün tüm sorgularını düz bayt modeliyle karşılaştırır.
fn check(s: &Snapshot, model: &[u8], probes: &[usize]) {
    s.check_tree();
    assert_eq!(s.len(), model.len());
    assert_eq!(s.read(0..usize::MAX), model);
    let mut starts = vec![0];
    starts.extend(memchr::memchr_iter(b'\n', model).map(|i| i + 1));
    assert_eq!(s.line_count(), starts.len());
    assert_eq!(s.line_start(starts.len()), None);
    for &p in probes {
        let p = p % (model.len() + 2);
        assert_eq!(s.byte_at(p), model.get(p).copied());
        assert_eq!(s.line_of(p), starts.partition_point(|&s| s <= p) - 1);
        let end = (p + 5000).min(model.len());
        let start = p.min(end);
        assert_eq!(s.read(p..p + 5000), &model[start..end]);
        assert!(s.chunks(p..p + 5000).all(|c| !c.is_empty()));
        let line = p % starts.len();
        assert_eq!(s.line_start(line), Some(starts[line]));
        let mut end = starts.get(line + 1).map_or(model.len(), |n| n - 1);
        if line + 1 < starts.len() && end > starts[line] && model[end - 1] == b'\r' {
            end -= 1;
        }
        assert_eq!(s.line_range(line), Some(starts[line]..end));
    }
}

#[derive(Clone, Debug)]
enum Step {
    Edit(Vec<(usize, usize, Vec<u8>)>, bool),
    Undo,
    Redo,
}

fn text(max: usize) -> impl Strategy<Value = Vec<u8>> {
    let byte = prop_oneof![
        3 => Just(b'\n'), 1 => Just(b'\r'), 6 => b'a'..=b'z', 2 => any::<u8>()
    ];
    prop::collection::vec(byte, 0..max)
}

fn step() -> impl Strategy<Value = Step> {
    let one = (0usize..400, 0usize..60, text(20));
    let wide = (0usize..100_000, 0usize..60_000, text(20));
    prop_oneof![
        6 => (prop::collection::vec(one, 1..6), any::<bool>()).prop_map(|(e, c)| Step::Edit(e, c)),
        1 => (prop::collection::vec(wide, 1..3), any::<bool>()).prop_map(|(e, c)| Step::Edit(e, c)),
        2 => Just(Step::Undo),
        1 => Just(Step::Redo),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]
    #[test]
    fn matches_model(
        seed in text(300), repeat in 0usize..200,
        steps in prop::collection::vec(step(), 1..60),
        probes in prop::collection::vec(any::<usize>(), 6),
    ) {
        let mut model = seed.repeat(repeat);
        let mut b = Buffer::from_bytes(model.clone());
        let mut kept: Vec<(Snapshot, Vec<u8>)> = vec![];
        for (n, s) in steps.into_iter().enumerate() {
            match s {
                Step::Edit(raw, coalesce) => {
                    let mut pos = 0;
                    let mut edits = vec![];
                    for (gap, del, ins) in raw {
                        let start = (pos + gap).min(model.len());
                        let end = (start + del).min(model.len());
                        edits.push(ed(start..end, &ins));
                        pos = end;
                    }
                    model = splice(&model, &edits);
                    b.edit(&edits, &[], &[], coalesce).unwrap();
                }
                // Birleştirme adım sınırını değiştirir; sonuç, dönen düzenlemelerle doğrulanır.
                Step::Undo => if let Some(o) = b.undo() { model = splice(&model, &o.edits); },
                Step::Redo => if let Some(o) = b.redo() { model = splice(&model, &o.edits); },
            }
            let snap = b.snapshot();
            check(&snap, &model, &probes);
            if n % 8 == 0 { kept.push((snap, model.clone())); }
        }
        while let Some(o) = b.undo() { model = splice(&model, &o.edits); }
        prop_assert_eq!(&model, &seed.repeat(repeat));
        prop_assert!(!b.is_dirty());
        check(&b.snapshot(), &model, &probes);
        for (s, m) in &kept { check(s, m, &probes); }
    }
}

#[test]
fn bulk_edit_and_undo() {
    let data = b"foo,bar\n".repeat(200_000);
    let mut b = Buffer::from_bytes(data.clone());
    let edits: Vec<_> = (0..200_000).map(|i| ed(i * 8..i * 8 + 3, b"x\ny")).collect();
    b.edit(&edits, &[], &[], false).unwrap();
    check(&b.snapshot(), &splice(&data, &edits), &[1, 77_777, 1_599_998]);
    let after = all(&b);
    let u = b.undo().unwrap();
    assert_eq!(all(&b), data);
    assert!(splice(&after, &u.edits) == data);
    let r = b.redo().unwrap();
    assert!(r.edits == edits && all(&b) == after);
    // Parçalı ağaç üzerinde, farklı boylarda ve aralıklarda ikinci toplu düzenleme.
    let more: Vec<_> = (0..150_000)
        .map(|i| {
            let p = i * 10 + i % 7;
            ed(p..p + i % 4, &b"\nuzun metin"[..i % 11])
        })
        .collect();
    b.edit(&more, &[], &[], false).unwrap();
    let want = splice(&after, &more);
    check(&b.snapshot(), &want, &[5, 700_001, 1_400_000]);
    let u = b.undo().unwrap();
    assert!(splice(&want, &u.edits) == after && all(&b) == after);
    assert!(b.redo().unwrap().edits == more);
    // Aynı noktaya yığılmış eklemeler (yaprak bölünemez).
    let stacked: Vec<_> = (0..100_000).map(|i| ed(3..3, &[b'a' + (i % 26) as u8])).collect();
    b.edit(&stacked, &[], &[], false).unwrap();
    assert!(all(&b) == splice(&want, &stacked));
    let u = b.undo().unwrap();
    assert!(u.edits.len() == 100_000 && all(&b) == want);
}

#[test]
fn typing_stays_compact() {
    let mut b = Buffer::from_bytes(b"ab".to_vec());
    for i in 0..50_000 {
        b.edit(&[ed(1 + i..1 + i, b"x")], &at(1 + i), &at(2 + i), true)
            .unwrap();
    }
    // 50 KB yazma en çok birkaç kova sınırında bölünür.
    assert!(b.snapshot().chunks(0..usize::MAX).count() < 10);
    let u = b.undo().unwrap();
    assert_eq!(u.edits, [ed(1..50_001, b"")]);
    assert_eq!(u.selections, at(1));
    assert!(!b.can_undo());
}

#[test]
fn coalescing_rules() {
    let undo_steps = |b: &mut Buffer| std::iter::from_fn(|| b.undo()).count();
    let typed =
        |b: &mut Buffer, p: usize, s: &[u8]| b.edit(&[ed(p..p, s)], &at(p), &at(p + s.len()), true).unwrap();
    let del = |b: &mut Buffer, r: std::ops::Range<usize>, before: usize| {
        b.edit(&[ed(r.clone(), b"")], &at(before), &at(r.start), true)
            .unwrap()
    };
    // Satır sonu ayrı adımdır.
    let mut b = Buffer::default();
    for (i, c) in b"ab\ncd".iter().enumerate() {
        typed(&mut b, i, &[*c]);
    }
    assert_eq!(undo_steps(&mut b), 3);
    // İmleç sıçraması.
    let mut b = Buffer::from_bytes(b"0123456789".to_vec());
    typed(&mut b, 1, b"a");
    typed(&mut b, 2, b"b");
    typed(&mut b, 0, b"c");
    assert_eq!(undo_steps(&mut b), 2);
    // Geri silme ve ileri silme ayrı ayrı birleşir.
    del(&mut b, 8..9, 9);
    del(&mut b, 7..8, 8);
    del(&mut b, 6..7, 7);
    assert_eq!(b.undo().unwrap().edits, [ed(6..6, b"678")]);
    del(&mut b, 2..3, 2);
    del(&mut b, 2..3, 2);
    assert_eq!(b.undo().unwrap().edits, [ed(2..2, b"23")]);
    assert_eq!(all(&b), b"0123456789");
    // Geri alma sonrası yeni yazma önceki adıma katılmaz.
    typed(&mut b, 0, b"a");
    typed(&mut b, 1, b"\n");
    b.undo().unwrap();
    typed(&mut b, 1, b"b");
    assert_eq!(undo_steps(&mut b), 2);
    // coalesce=false (yapıştırma) adımına yazma katılmaz.
    b.edit(&[ed(0..0, b"p")], &at(0), &at(1), false).unwrap();
    typed(&mut b, 1, b"q");
    assert_eq!(undo_steps(&mut b), 2);
}

/// Çok imleçli editör modeli: imleçler sıralı ve ayrıktır.
struct Carets {
    b: Buffer,
    model: Vec<u8>,
    carets: Vec<usize>,
}

#[derive(Clone, Debug)]
enum Key {
    Type(Vec<u8>),
    Backspace,
    Delete,
    Undo,
    Redo,
    Save,
    Move(Vec<usize>),
}

impl Carets {
    fn new(model: &[u8], carets: &[usize]) -> Self {
        let mut s = Self {
            b: Buffer::from_bytes(model.to_vec()),
            model: model.to_vec(),
            carets: vec![],
        };
        s.place(carets);
        s
    }
    fn place(&mut self, carets: &[usize]) {
        self.carets = carets.iter().map(|c| c % (self.model.len() + 1)).collect();
        self.carets.sort_unstable();
        self.carets.dedup();
    }
    fn sels(&self) -> Vec<Selection> {
        self.carets.iter().map(|&c| Selection::caret(c)).collect()
    }
    fn replay(&mut self, o: Option<UndoOutcome>) -> bool {
        let Some(o) = o else { return false };
        let mut last = 0;
        for e in &o.edits {
            assert!(last <= e.range.start && e.range.start <= e.range.end);
            last = e.range.end;
        }
        assert!(last <= self.model.len());
        self.model = splice(&self.model, &o.edits);
        self.carets = o.selections.iter().map(|s| s.head).collect();
        true
    }
    fn key(&mut self, k: &Key) {
        let len = self.model.len();
        let edits: Vec<Edit> = match k {
            Key::Type(t) => self.carets.iter().map(|&c| ed(c..c, t)).collect(),
            Key::Backspace => {
                let on = self.carets.iter().filter(|c| **c > 0);
                on.map(|&c| ed(c - 1..c, b"")).collect()
            }
            Key::Delete => {
                let on = self.carets.iter().filter(|c| **c < len);
                on.map(|&c| ed(c..c + 1, b"")).collect()
            }
            Key::Undo => {
                let o = self.b.undo();
                self.replay(o);
                return;
            }
            Key::Redo => {
                let o = self.b.redo();
                self.replay(o);
                return;
            }
            Key::Save => return self.b.mark_saved(self.b.snapshot().revision()),
            Key::Move(c) => return self.place(c),
        };
        let before = self.sels();
        // İmleç, kendisine kadar olan düzenlemeler kadar kayar.
        for c in &mut self.carets {
            let upto = edits.iter().filter(|e| e.range.end <= *c);
            let (add, del) = upto.fold((0, 0), |(a, d), e| (a + e.insert.len(), d + e.range.len()));
            *c = *c + add - del;
        }
        self.carets.dedup();
        self.b.edit(&edits, &before, &self.sels(), true).unwrap();
        self.model = splice(&self.model, &edits);
    }
}

fn key() -> impl Strategy<Value = Vec<Key>> {
    let letters = prop::collection::vec(b'a'..=b'z', 1..4);
    let one = prop_oneof![
        6 => letters.prop_map(Key::Type),
        1 => Just(Key::Type(b"\n".to_vec())),
        5 => Just(Key::Backspace),
        5 => Just(Key::Delete),
        4 => Just(Key::Undo),
        3 => Just(Key::Redo),
        1 => Just(Key::Save),
        2 => prop::collection::vec(any::<usize>(), 1..12).prop_map(Key::Move),
    ];
    // Aynı tuş art arda basılır ki birleştirme gerçekten çalışsın.
    (one, 1usize..6).prop_map(|(k, n)| vec![k; n])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]
    #[test]
    fn multi_caret_runs_match_model(
        seed in text(200),
        carets in prop::collection::vec(any::<usize>(), 1..12),
        runs in prop::collection::vec(key(), 1..30),
    ) {
        let mut s = Carets::new(&seed, &carets);
        let mut saved = seed.clone();
        for k in runs.iter().flatten() {
            s.key(k);
            if matches!(k, Key::Save) { saved = s.model.clone(); }
            prop_assert_eq!(&all(&s.b), &s.model);
            prop_assert!(s.b.is_dirty() || s.model == saved);
        }
        let end = s.model.clone();
        // Bu noktadan geriye ve sonra en ileriye: ara adımlar da modelle aynı kalmalı.
        let mut back = vec![end];
        while { let o = s.b.undo(); s.replay(o) } {
            prop_assert_eq!(&all(&s.b), &s.model);
            back.push(s.model.clone());
        }
        prop_assert_eq!(&s.model, &seed);
        while let Some(want) = back.pop() {
            prop_assert_eq!(&s.model, &want);
            if !back.is_empty() { let o = s.b.redo(); prop_assert!(s.replay(o)); }
        }
    }
}

#[test]
fn multi_caret_coalescing_rules() {
    let steps = |s: &Carets| s.b.undo_len();
    let ty = |t: &str| Key::Type(t.as_bytes().to_vec());
    let base = b"abcdef\nabcdef\nabcdef";
    let mut s = Carets::new(base, &[3, 10, 17]);
    for t in ["x", "yz", "w"] {
        s.key(&ty(t));
    }
    assert_eq!(s.model, b"abcxyzwdef\nabcxyzwdef\nabcxyzwdef");
    assert_eq!(steps(&s), 1);
    // Dönen aralıklar işlem öncesi koordinatlardadır.
    let u = s.b.undo().unwrap();
    assert_eq!(u.edits, [ed(3..7, b""), ed(14..18, b""), ed(25..29, b"")]);
    assert_eq!(u.selections, [at(3), at(10), at(17)].concat());
    assert_eq!(all(&s.b), base);
    let r = s.b.redo().unwrap();
    assert_eq!(
        r.edits,
        [ed(3..3, b"xyzw"), ed(10..10, b"xyzw"), ed(17..17, b"xyzw")]
    );

    for (k, want) in [
        (
            Key::Backspace,
            [ed(1..1, b"bc"), ed(6..6, b"bc"), ed(11..11, b"bc")],
        ),
        (Key::Delete, [ed(3..3, b"de"), ed(8..8, b"de"), ed(13..13, b"de")]),
    ] {
        let mut s = Carets::new(base, &[3, 10, 17]);
        s.key(&k);
        s.key(&k);
        assert_eq!(steps(&s), 1, "{k:?}");
        assert_eq!(s.b.undo().unwrap().edits, want);
        assert_eq!(all(&s.b), base);
    }

    // Bölen durumlar: satır sonu, sıçrama, imleç sayısı, yön, kaydetme, geri alma.
    for (keys, want) in [
        (vec![ty("a"), ty("\n"), ty("b")], 3),
        (vec![ty("a"), Key::Move(vec![2, 9, 16]), ty("b")], 2),
        (vec![ty("a"), Key::Move(vec![4, 11]), ty("b")], 2),
        (vec![ty("a"), Key::Backspace], 2),
        (vec![Key::Backspace, Key::Backspace, Key::Delete], 2),
        (vec![ty("a"), Key::Save, ty("b"), ty("c")], 2),
        (vec![ty("a"), ty("\n"), Key::Undo, ty("b")], 2),
    ] {
        let mut s = Carets::new(base, &[3, 10, 17]);
        keys.iter().for_each(|k| s.key(k));
        assert_eq!(steps(&s), want, "{keys:?}");
    }
    let mut s = Carets::new(base, &[3, 10, 17]);
    [ty("a"), Key::Save, ty("b"), ty("c"), Key::Undo]
        .iter()
        .for_each(|k| s.key(k));
    assert!(!s.b.is_dirty());
}

#[test]
fn dirty_across_save_while_typing() {
    let mut b = Buffer::default();
    let typed = |b: &mut Buffer, p: usize| b.edit(&[ed(p..p, b"x")], &at(p), &at(p + 1), true).unwrap();
    typed(&mut b, 0);
    typed(&mut b, 1);
    b.mark_saved(b.snapshot().revision());
    assert!(!b.is_dirty());
    typed(&mut b, 2);
    typed(&mut b, 3);
    assert!(b.is_dirty());
    b.undo().unwrap();
    assert_eq!(all(&b), b"xx");
    assert!(!b.is_dirty());
    b.undo().unwrap();
    assert!(b.is_dirty() && all(&b).is_empty());
    b.redo().unwrap();
    assert!(!b.is_dirty());
}

#[test]
fn invalid_edits() {
    let mut b = Buffer::from_bytes(b"abcd".to_vec());
    #[allow(clippy::reversed_empty_ranges)]
    for edits in [
        vec![ed(3..5, b"")],
        vec![ed(3..2, b"")],
        vec![ed(1..3, b""), ed(2..4, b"")],
        vec![ed(2..2, b""), ed(1..1, b"")],
    ] {
        assert_eq!(b.edit(&edits, &[], &[], false), Err(EditError::InvalidEdits));
    }
    assert!(!b.is_dirty() && !b.can_undo());
}

#[test]
fn partial_index_serves_known_prefix() {
    let data = b"0123456789abcde\n".repeat(BLOCK / 4); // 4 blok, her biri 1024 satır
    let src = SourceHandle::partial(Data::Mem(data.clone()), 1);
    let mut b = Buffer::from_source(src);
    let s = b.snapshot();
    assert!(!s.index_ready() && s.index_progress() == 0.25);
    assert_eq!(s.line_count(), 1025);
    assert_eq!(s.line_start(1024), Some(BLOCK));
    assert_eq!(s.line_start(1025), None);
    assert_eq!(s.line_range(1023), Some(BLOCK - 16..BLOCK - 1));
    assert_eq!(s.line_range(1024), Some(BLOCK..BLOCK));
    assert_eq!(s.line_of(BLOCK - 1), 1023);
    assert_eq!(s.line_of(data.len()), 1024);
    assert_eq!(s.read(0..usize::MAX), data);
    assert_eq!(
        b.edit(&[ed(0..0, b"x")], &[], &[], false),
        Err(EditError::NotReady)
    );
    // Önceden alınmış görüntü ilerlemeyi görür.
    s.finish_index();
    assert!(s.index_ready() && s.index_progress() == 1.0);
    check(&s, &data, &[0, BLOCK, BLOCK * 3 + 7, data.len()]);
    b.edit(&[ed(0..0, b"x")], &[], &[], false).unwrap();
}

#[test]
fn parallel_index_matches_and_cancels() {
    let mut data = vec![b'x'; 40 << 20];
    for i in (0..data.len()).step_by(7919) {
        data[i] = b'\n';
    }
    let src = SourceHandle::background(Data::Mem(data.clone()));
    let b = Buffer::from_source(src);
    let s = b.snapshot();
    let mut last = 0.0;
    while !s.index_ready() {
        assert!(s.index_progress() >= last);
        last = s.index_progress();
        std::thread::yield_now();
    }
    check(&s, &data, &[1, 7919, 20 << 20, (40 << 20) - 1]);

    let src = SourceHandle::background(Data::Mem(data));
    let weak = src.weak();
    drop(Buffer::from_source(src));
    let t = std::time::Instant::now();
    while weak.upgrade().is_some() {
        assert!(t.elapsed().as_secs() < 5, "indeksleyici durmadı");
        std::thread::yield_now();
    }
}

#[test]
fn threads() {
    fn send_sync<T: Send + Sync>() {}
    fn send<T: Send>() {}
    send_sync::<Snapshot>();
    send::<Buffer>();
}

// --- Dosya ---

struct Dir(tempfile::TempDir);
impl Dir {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }
    fn file(&self, data: &[u8]) -> PathBuf {
        let p = self.0.path().join("dosya.txt");
        fs::write(&p, data).unwrap();
        p
    }
    fn names(&self) -> usize {
        fs::read_dir(self.0.path()).unwrap().count()
    }
}

/// Hem belleğe okuyarak hem eşleyerek açar; bellek içeriğini ve kaydet/aç eşitliğini doğrular.
fn round_trip(raw: &[u8], memory: &[u8], format: FileFormat) {
    for limit in [u64::MAX, 0] {
        let d = Dir::new();
        let p = d.file(raw);
        let f = open_with(&p, None, limit).unwrap();
        assert_eq!(f.format, format, "sınır {limit}");
        assert!(!f.lossy);
        assert_eq!(all(&f.buffer), memory);
        let stamp = save(&f.buffer.snapshot(), &p, &f.format).unwrap();
        assert_eq!(fs::read(&p).unwrap(), raw);
        assert_eq!(stamp, FileStamp::of(&p).unwrap());
        drop(f);
        assert_eq!(d.names(), 1);
    }
}
fn fmt(encoding: Encoding, bom: bool, eol: Eol) -> FileFormat {
    FileFormat { encoding, bom, eol }
}
fn utf16(s: &str, big: bool) -> Vec<u8> {
    s.encode_utf16()
        .flat_map(|u| if big { u.to_be_bytes() } else { u.to_le_bytes() })
        .collect()
}
const TR: &str = "Şu çılgın Türkler\r\nIğdır'ın ışıkları, öğle güneşi 😀\r\n";

#[test]
fn unicode_round_trips() {
    let m = TR.as_bytes();
    round_trip(m, m, fmt(UTF_8, false, Eol::CrLf));
    round_trip(&[b"\xEF\xBB\xBF", m].concat(), m, fmt(UTF_8, true, Eol::CrLf));
    let le = utf16(TR, false);
    let be = utf16(TR, true);
    round_trip(
        &[b"\xFF\xFE", &le[..]].concat(),
        m,
        fmt(UTF_16LE, true, Eol::CrLf),
    );
    round_trip(
        &[b"\xFE\xFF", &be[..]].concat(),
        m,
        fmt(UTF_16BE, true, Eol::CrLf),
    );
    round_trip(&le, m, fmt(UTF_16LE, false, Eol::CrLf));
    round_trip(&be, m, fmt(UTF_16BE, false, Eol::CrLf));
    round_trip(b"", b"", FileFormat::default());
    round_trip(b"\xFF\xFE", b"", fmt(UTF_16LE, true, Eol::NATIVE));
    // Eşsiz vekil kaybolmaz.
    let lone = b"\xFF\xFEa\0\x00\xD8b\0\x01\xDC";
    round_trip(
        lone,
        b"a\xED\xA0\x80b\xED\xB0\x81",
        fmt(UTF_16LE, true, Eol::NATIVE),
    );
}

#[test]
fn eol_round_trips() {
    round_trip(b"a\nb\n", b"a\nb\n", fmt(UTF_8, false, Eol::Lf));
    // Karışık satır sonları ve tek CR'ler aynen kalır.
    let mixed = b"a\r\nb\nc\rd\r\n";
    round_trip(mixed, mixed, fmt(UTF_8, false, Eol::CrLf));
    round_trip(b"a\rb\r\rc", b"a\nb\n\nc", fmt(UTF_8, false, Eol::Cr));
    round_trip(
        &[b"\xFF\xFE", &utf16("a\rb", false)[..]].concat(),
        b"a\nb",
        fmt(UTF_16LE, true, Eol::Cr),
    );
    // İlk 1 MB'ta yalnızca CR, sonra LF: CR-only sayılmamalı.
    let mut late = b"abc\r".repeat(600_000);
    late.push(b'\n');
    round_trip(&late, &late, fmt(UTF_8, false, Eol::Lf));
}

#[test]
fn legacy_and_broken_round_trips() {
    let tr = TR.replace(" 😀", "");
    let (raw, _, bad) = WINDOWS_1254.encode(&tr);
    assert!(!bad);
    round_trip(&raw, tr.as_bytes(), fmt(WINDOWS_1254, false, Eol::CrLf));
    // Çoğu UTF-8 olan dosyadaki bozuk baytlar.
    let broken = [TR.as_bytes(), b"\xFF\xC3(\x80 son\n", TR.as_bytes(), b"\xE2\x82"].concat();
    round_trip(&broken, &broken, fmt(UTF_8, false, Eol::CrLf));
    // İkili içerik.
    let bin: Vec<u8> = (0..=255u8).cycle().take(5000).collect();
    round_trip(&bin, &bin, fmt(UTF_8, false, Eol::Lf));
}

#[test]
fn window_boundaries_and_explicit_encoding() {
    // 1 MB'lık kaydetme pencerelerinin sınırına çok baytlı karakter ve CR denk gelir.
    let text = "aşğ€\n".repeat(300_000);
    for (enc, eol) in [
        (UTF_16LE, Eol::Lf),
        (UTF_16BE, Eol::Cr),
        (UTF_8, Eol::Cr),
        (WINDOWS_1254, Eol::Cr),
    ] {
        let d = Dir::new();
        let p = d.0.path().join("x");
        let b = Buffer::from_bytes(text.replace('\n', "\r\n").into_bytes());
        let format = fmt(enc, false, eol);
        save(&b.snapshot(), &p, &format).unwrap();
        for limit in [u64::MAX, 0] {
            let f = open_with(&p, Some(enc), limit).unwrap();
            let want = if eol == Eol::Cr {
                text.clone()
            } else {
                text.replace('\n', "\r\n")
            };
            assert!(all(&f.buffer) == want.as_bytes(), "{} {eol:?}", enc.name());
        }
    }
    // Açıkça istenen kodlama algılamayı ezer; ISO-2022-JP durumlu kodlamadır.
    let d = Dir::new();
    let p = d.0.path().join("jp");
    let b = Buffer::from_bytes("日本\nx語".into());
    save(&b.snapshot(), &p, &fmt(ISO_2022_JP, false, Eol::Lf)).unwrap();
    let f = open(&p, Some(ISO_2022_JP)).unwrap();
    assert_eq!(all(&f.buffer), "日本\nx語".as_bytes());
}

#[test]
fn unencodable_leaves_target_untouched() {
    let d = Dir::new();
    let p = d.file(b"asil");
    for (text, enc, at) in [
        ("ab😀".as_bytes(), WINDOWS_1254, 2),
        (b"abc\xFFd", WINDOWS_1254, 3),
        (b"ab\xFFd", UTF_16LE, 2),
        (b"a\nb\n\xE2\x82", UTF_16BE, 4),
    ] {
        for eol in [Eol::Lf, Eol::Cr] {
            let b = Buffer::from_bytes(text.to_vec());
            let e = save(&b.snapshot(), &p, &fmt(enc, false, eol)).unwrap_err();
            assert!(
                matches!(e, FileError::Unencodable { offset, encoding } if offset == at && encoding == enc.name()),
                "{e}"
            );
        }
    }
    assert_eq!(fs::read(&p).unwrap(), b"asil");
    assert_eq!(d.names(), 1);
}

fn ready(b: &Buffer) {
    while !b.snapshot().index_ready() {
        std::thread::yield_now();
    }
}

#[test]
fn save_over_own_mapping() {
    let d = Dir::new();
    let data = "satır bir\n".repeat(300_000).into_bytes();
    let p = d.file(&data);
    let mut f = open_with(&p, None, 0).unwrap();
    ready(&f.buffer);
    let mut want = data.clone();
    for i in 0..3 {
        let pos = 1_000_000 * i;
        let edits = [ed(pos..pos + 10, b"degisti")];
        f.buffer.edit(&edits, &[], &[], false).unwrap();
        want = splice(&want, &edits);
        let s = f.buffer.snapshot();
        save(&s, &p, &f.format).unwrap();
        f.buffer.mark_saved(s.revision());
        assert!(fs::read(&p).unwrap() == want);
        assert_eq!(d.names(), 1);
    }
    while f.buffer.undo().is_some() {}
    assert!(all(&f.buffer) == data && f.buffer.is_dirty());
    save(&f.buffer.snapshot(), &p, &f.format).unwrap();
    assert!(fs::read(&p).unwrap() == data);
    drop(f);
    assert_eq!(d.names(), 1);
}

#[test]
fn save_errors_keep_original() {
    let d = Dir::new();
    let s = Buffer::from_bytes(b"yeni".to_vec()).snapshot();
    let f = FileFormat::default();
    let missing = d.0.path().join("yok").join("a.txt");
    assert!(matches!(save(&s, &missing, &f), Err(FileError::Io(_))));
    assert!(matches!(save(&s, d.0.path(), &f), Err(FileError::Io(_))));
    assert!(open(&missing, None).is_err());

    let p = d.file(b"asil");
    let mut perm = fs::metadata(&p).unwrap().permissions();
    perm.set_readonly(true);
    fs::set_permissions(&p, perm.clone()).unwrap();
    assert!(matches!(save(&s, &p, &f), Err(FileError::Io(_))));
    assert_eq!(fs::read(&p).unwrap(), b"asil");
    #[allow(clippy::permissions_set_readonly_false)]
    perm.set_readonly(false);
    fs::set_permissions(&p, perm).unwrap();
    assert_eq!(d.names(), 1);
}

#[cfg(windows)]
#[test]
fn windows_metadata_and_links() {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::process::Command;
    let d = Dir::new();
    let p = d.file(b"asil");
    let acl = || {
        let o = Command::new("icacls").arg(&p).output().unwrap();
        assert!(o.status.success());
        o.stdout
    };
    let run = |c: &mut Command| assert!(c.output().unwrap().status.success());
    // Devralma kapatılır, Herkes'e okuma verilir; dosya gizlenir.
    run(Command::new("icacls")
        .arg(&p)
        .args(["/inheritance:d", "/grant", "*S-1-1-0:(R)"]));
    run(Command::new("attrib").arg("+H").arg(&p));
    let (before, created) = (acl(), fs::metadata(&p).unwrap().creation_time());
    let s = Buffer::from_bytes(b"yeni".to_vec()).snapshot();
    let f = FileFormat::default();
    save(&s, &p, &f).unwrap();
    assert_eq!(fs::read(&p).unwrap(), b"yeni");
    assert_eq!(acl(), before);
    let m = fs::metadata(&p).unwrap();
    assert_eq!(m.creation_time(), created);
    assert_eq!(m.file_attributes() & 2, 2);

    // Paylaşımsız açık dosya: hata, içerik yerinde.
    let lock = fs::OpenOptions::new().read(true).share_mode(1).open(&p).unwrap();
    assert!(save(&Buffer::default().snapshot(), &p, &f).is_err());
    drop(lock);
    assert_eq!(fs::read(&p).unwrap(), b"yeni");
    assert_eq!(d.names(), 1);

    // Sembolik bağ ayrıcalık ister; kurulamıyorsa atlanır.
    let link = d.0.path().join("bag");
    if std::os::windows::fs::symlink_file("dosya.txt", &link).is_ok() {
        save(&Buffer::from_bytes(b"bag".to_vec()).snapshot(), &link, &f).unwrap();
        assert!(link.is_symlink());
        assert_eq!(fs::read(&p).unwrap(), b"bag");
    } else {
        eprintln!("sembolik bağ kurulamadı, denetlenmedi");
    }
}

/// Sorguların içerik dizinle uyuşmasa da sınırlar içinde ve kendi içinde tutarlı olduğunu denetler.
fn check_sane(s: &Snapshot, len: usize) {
    assert_eq!(s.len(), len);
    let lines = s.line_count();
    let mut prev = 0;
    for l in (0..lines).step_by(lines / 500 + 1) {
        let start = s.line_start(l).unwrap();
        let r = s.line_range(l).unwrap();
        assert!(prev <= start && r.start == start && r.start <= r.end && r.end <= len);
        prev = start;
    }
    for p in (0..=len).step_by(len / 700 + 1) {
        let l = s.line_of(p);
        assert!(l < lines && s.line_start(l).unwrap() <= p);
        assert!(s.line_start(l + 1).is_none_or(|n| n > p));
        assert_eq!(s.byte_at(p).is_some(), p < len);
        assert_eq!(s.read(p..p + 100).len(), 100.min(len - p));
    }
    assert_eq!(s.line_start(lines), None);
}

#[test]
fn mapped_file_rewritten_in_place() {
    use std::io::{Seek, Write};
    let len = BLOCK * 5 + 123;
    let make = |every: usize| -> Vec<u8> {
        (0..len)
            .map(|i| if i % every == every - 1 { b'\n' } else { b'a' })
            .collect()
    };
    let rewrite = |p: &PathBuf, data: &[u8]| {
        let mut f = fs::OpenOptions::new().write(true).open(p).unwrap();
        f.rewind().unwrap();
        f.write_all(data).unwrap();
    };
    for (first, then) in [
        (10, len + 1),
        (len + 1, 1),
        (10, 7),
        (7, 10),
        (1, len + 1),
        (300, 40_000),
    ] {
        let d = Dir::new();
        let p = d.file(&make(first));
        let mut f = open_with(&p, None, 0).unwrap();
        ready(&f.buffer);
        let whole = f.buffer.snapshot();
        let mut size = len;
        for i in 0..40 {
            let at = i * 2003;
            f.buffer
                .edit(&[ed(at..at + 3, b"q\nrs")], &[], &[], false)
                .unwrap();
            size += 1;
        }
        let edited = f.buffer.snapshot();
        rewrite(&p, &make(then));
        check_sane(&whole, len);
        check_sane(&edited, size);
        // Değişen içerik üzerinde parçalar yeniden bölünür.
        for i in 0..40 {
            let at = i * 1999 + 500;
            f.buffer.edit(&[ed(at..at + 90, b"\n")], &[], &[], false).unwrap();
            size -= 89;
        }
        check_sane(&f.buffer.snapshot(), size);
        rewrite(&p, &make(first));
        check_sane(&f.buffer.snapshot(), size);
        while f.buffer.undo().is_some() {}
        while f.buffer.redo().is_some() {}
        assert_eq!(f.buffer.snapshot().len(), size);
    }
}

#[test]
fn mapped_file_rewritten_during_queries() {
    use std::io::{Seek, Write};
    use std::sync::atomic::{AtomicBool, Ordering};
    let len = BLOCK * 4;
    let d = Dir::new();
    let p = d.file(&b"abc\n".repeat(len / 4));
    let mut f = open_with(&p, None, 0).unwrap();
    ready(&f.buffer);
    let stop = AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut w = fs::OpenOptions::new().write(true).open(&p).unwrap();
            let sets = [vec![b'\n'; len], vec![b'x'; len], b"ab\r\n".repeat(len / 4)];
            for data in sets.iter().cycle() {
                w.rewind().unwrap();
                w.write_all(data).unwrap();
                if stop.load(Ordering::Relaxed) {
                    break;
                }
            }
        });
        let _stop = StopOnDrop(&stop);
        for i in 0..3000 {
            let at = i * 7919 % (len - 100);
            if i % 3 == 0 {
                f.buffer
                    .edit(&[ed(at..at + 40, &[b'z'; 40])], &[], &[], false)
                    .unwrap();
            }
            let s = f.buffer.snapshot();
            assert!(s.line_of(at) < s.line_count());
            let r = s.line_range(at % s.line_count()).unwrap();
            assert!(r.start <= r.end && r.end <= s.len());
        }
    });
}

struct StopOnDrop<'a>(&'a std::sync::atomic::AtomicBool);
impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

#[test]
fn error_messages() {
    let d = Dir::new();
    let missing = open(&d.0.path().join("yok"), None).err().unwrap();
    assert_eq!(missing.message(true), "dosya veya klasör bulunamadı");
    assert_eq!(missing.message(false), "the file or folder was not found");
    let io = |c| FileError::Io(std::io::Error::from_raw_os_error(c));
    #[cfg(windows)]
    for (code, tr, en) in [
        (5, "erişim engellendi", "access denied"),
        (32, "başka bir program", "in use by another program"),
        (112, "yeterli yer yok", "not enough disk space"),
    ] {
        assert!(io(code).message(true).contains(tr), "{code}");
        assert!(io(code).message(false).contains(en), "{code}");
    }
    let un = FileError::Unencodable {
        encoding: "windows-1254",
        offset: 7,
    };
    for e in [missing, io(1), un, FileError::Changed] {
        assert_eq!(e.message(true), e.to_string());
        assert_ne!(e.message(true), e.message(false));
    }
}

#[test]
fn save_checked_detects_external_change() {
    let d = Dir::new();
    let f = FileFormat::default();
    let s = Buffer::from_bytes(b"yeni".to_vec()).snapshot();
    let p = d.file(b"asil");
    let stamp = FileStamp::of(&p).unwrap();

    // Kaydetme sürerken değişti.
    let e = save_with(&s, &p, &f, Some(stamp), || fs::write(&p, b"baskasi").unwrap());
    assert!(matches!(e, Err(FileError::Changed)));
    assert_eq!(fs::read(&p).unwrap(), b"baskasi");
    // Başlamadan önce değişmişti.
    let e = save_checked(&s, &p, &f, Some(stamp));
    assert!(matches!(e, Err(FileError::Changed)));
    assert_eq!(fs::read(&p).unwrap(), b"baskasi");
    assert_eq!(d.names(), 1);

    // Güncel damga ve denetimsiz kayıt geçer; dönen damga sonraki kayda uyar.
    let stamp = save_checked(&s, &p, &f, FileStamp::of(&p).ok()).unwrap();
    let stamp = save_checked(&s, &p, &f, Some(stamp)).unwrap();
    fs::write(&p, b"baskasi").unwrap();
    save_checked(&s, &p, &f, None).unwrap();
    assert_eq!(fs::read(&p).unwrap(), b"yeni");
    // Silinmiş hedef yeniden oluşturulur.
    fs::remove_file(&p).unwrap();
    save_checked(&s, &p, &f, Some(stamp)).unwrap();
    let e = save_with(&s, &p, &f, FileStamp::of(&p).ok(), || {
        fs::remove_file(&p).unwrap()
    });
    assert!(e.is_ok());
    assert_eq!(fs::read(&p).unwrap(), b"yeni");
    assert_eq!(d.names(), 1);
}

/// `lossy`, düzenlemeden kaydetmenin gerçek sonucuyla aynı şeyi söylemeli.
fn check_lossy(raw: &[u8], enc: Encoding) -> bool {
    let d = Dir::new();
    let p = d.file(raw);
    let mut result = None;
    for limit in [u64::MAX, 0] {
        let f = open_with(&p, Some(enc), limit).unwrap();
        let out = d.0.path().join("cikti");
        let same = save(&f.buffer.snapshot(), &out, &f.format).is_ok() && fs::read(&out).unwrap() == raw;
        assert_eq!(
            f.lossy,
            !same,
            "{} {:02X?}",
            enc.name(),
            &raw[..raw.len().min(40)]
        );
        assert!(result.is_none_or(|r| r == f.lossy));
        result = Some(f.lossy);
    }
    result.unwrap()
}

#[test]
fn lossy_known_cases() {
    use encoding_rs::*;
    for (enc, text) in [
        (SHIFT_JIS, "日本語テキスト ｶﾅ abc\r\n"),
        (EUC_JP, "日本語テキスト abc\n"),
        (GBK, "简体中文 abc\n"),
        (GB18030, "简体中文 😀 abc\r"),
        (BIG5, "繁體中文 abc\n"),
        (EUC_KR, "한국어 abc\n"),
        (ISO_2022_JP, "日本 abc 語\n"),
    ] {
        // Çözücünün 1 MB'lık tamponunu aşan metin.
        let text = text.repeat(50_000);
        let (raw, _, bad) = enc.encode(&text);
        assert!(!bad && !check_lossy(&raw, enc), "{}", enc.name());
        let mut broken = raw.into_owned();
        broken.push(0xFF);
        assert!(check_lossy(&broken, enc), "{}", enc.name());
    }
    // NEC ve IBM ek alanlarında aynı karakterin iki kodu: ≒ (81E0, 8790).
    assert!(!check_lossy(b"a\x81\xE0b", SHIFT_JIS));
    assert!(check_lossy(b"a\x87\x90b", SHIFT_JIS));
    // Tek kalan UTF-16 baytı, yanlış elle seçilen kodlama.
    assert!(check_lossy(b"a\0b", UTF_16LE));
    assert!(check_lossy(b"kap\xFD ta\xFE", GBK));
    assert!(!check_lossy(b"a\xFFb", UTF_8));
    let d = Dir::new();
    assert!(open_with(&d.file(b"\xFF\xFEa\0b"), None, 0).unwrap().lossy);
    // Tek baytlı kodlamaların birebir olduğu varsayımı: 256 baytın hepsi.
    for enc in [
        IBM866,
        ISO_8859_2,
        ISO_8859_3,
        ISO_8859_4,
        ISO_8859_5,
        ISO_8859_6,
        ISO_8859_7,
        ISO_8859_8,
        ISO_8859_8_I,
        ISO_8859_10,
        ISO_8859_13,
        ISO_8859_14,
        ISO_8859_15,
        ISO_8859_16,
        KOI8_R,
        KOI8_U,
        MACINTOSH,
        WINDOWS_874,
        WINDOWS_1250,
        WINDOWS_1251,
        WINDOWS_1252,
        WINDOWS_1253,
        WINDOWS_1254,
        WINDOWS_1255,
        WINDOWS_1256,
        WINDOWS_1257,
        WINDOWS_1258,
        X_MAC_CYRILLIC,
        X_USER_DEFINED,
    ] {
        assert!(enc.is_single_byte());
        for b in 0..=255u8 {
            let raw = [b];
            let (text, bad) = enc.decode_without_bom_handling(&raw);
            assert!(bad || enc.encode(&text).0[..] == raw, "{} {b:02X}", enc.name());
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]
    #[test]
    fn lossy_matches_real_save(
        raw in prop::collection::vec(prop_oneof![3 => 0x81u8..=0xFE, 2 => 0x20u8..0x7F, 1 => any::<u8>()], 0..12),
        enc in prop::sample::select(vec![
            encoding_rs::SHIFT_JIS, encoding_rs::EUC_JP, encoding_rs::GBK, encoding_rs::GB18030,
            encoding_rs::BIG5, encoding_rs::EUC_KR, ISO_2022_JP, UTF_16LE, UTF_16BE,
            WINDOWS_1254, encoding_rs::WINDOWS_1253, UTF_8,
        ]),
    ) {
        check_lossy(&raw, enc);
    }
}

/// Tüm iki baytlı diziler: denetleyicinin kararı gerçek kodlayıcıyla aynı mı?
#[test]
fn verifier_matches_encoder_for_all_pairs() {
    use crate::encoding::Verifier;
    for enc in [
        encoding_rs::SHIFT_JIS,
        encoding_rs::EUC_JP,
        encoding_rs::GBK,
        encoding_rs::GB18030,
        encoding_rs::BIG5,
        encoding_rs::EUC_KR,
    ] {
        for lead in 0x81..=0xFEu8 {
            for trail in 0x40..=0xFEu8 {
                let raw = [lead, trail];
                let (text, bad) = enc.decode_without_bom_handling(&raw);
                if bad {
                    continue;
                }
                let (back, _, unmapped) = enc.encode(&text);
                let mut v = Verifier::new(&raw, enc);
                v.feed(text.as_bytes());
                assert_eq!(
                    v.finish(),
                    !unmapped && back[..] == raw,
                    "{} {raw:02X?}",
                    enc.name()
                );
            }
        }
    }
}

/// Düzenlemeleri sondan başa uygular.
fn applied(text: &[u8], edits: &[Edit]) -> Vec<u8> {
    let mut out = text.to_vec();
    for e in edits.iter().rev() {
        out.splice(e.range.clone(), e.insert.iter().copied());
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]
    /// Birleşen adımlar tek seferde geri alınır, yinelenir ve bildirdikleri düzenlemeler doğrudur.
    #[test]
    fn joined_steps_undo_together(
        text in "[a-d\n]{0,40}",
        steps in prop::collection::vec(
            prop::collection::vec((0usize..60, 0usize..6, "[x-z]{0,4}"), 1..4), 1..9),
    ) {
        let mut b = Buffer::from_bytes(text.clone().into_bytes());
        b.edit(&[Edit { range: 0..0, insert: b"ilk".to_vec() }], &[], &[], true).unwrap();
        let before = b.snapshot().read(0..999);
        let mark = b.seal();
        for step in steps {
            let len = b.snapshot().len();
            let mut spots: Vec<_> = step.into_iter().map(|(at, n, s)| (at % (len + 1), n, s)).collect();
            spots.sort();
            let mut edits: Vec<Edit> = vec![];
            for (at, n, s) in spots {
                let at = at.max(edits.last().map_or(0, |e| e.range.end + 1));
                if at <= len {
                    edits.push(Edit { range: at..(at + n).min(len), insert: s.into_bytes() });
                }
            }
            b.edit(&edits, &[], &[], true).unwrap();
        }
        let after = b.snapshot().read(0..999);
        b.join_steps(mark);
        if before != after {
            let u = b.undo().unwrap();
            prop_assert_eq!(b.snapshot().read(0..999), before.clone());
            prop_assert_eq!(applied(&after, &u.edits), before.clone());
            let r = b.redo().unwrap();
            prop_assert_eq!(b.snapshot().read(0..999), after.clone());
            prop_assert_eq!(applied(&before, &r.edits), after);
            b.undo();
        }
    }
}
