//! Girinti çizgileri: her düzey ayrı renkte, imlecin bulunduğu blok belirgin.
use crate::nav;
use crate::paint::{Canvas, Painted};
use crate::{EditorTheme, EditorView};
use egui::{Color32, Stroke};
use rp_syntax::TokenKind;
use rp_text::Snapshot;
use std::ops::Range;

/// Bir satırın başında okunacak en fazla bayt.
const MAX_LEAD: usize = 512;
/// Boş satırların komşusunu ararken gidilecek en fazla satır.
const NEAR: usize = 200;
/// İmlecin bloğunun ucu tek yönde en fazla bu kadar satır aranır.
const SCOPE: usize = 2000;
/// Belgenin girinti adımı bu kadar satırdan anlaşılır.
const SAMPLE: usize = 400;

/// Düzeylerin sırayla kullandığı renkler; temanın kendi renkleridir.
const COLORS: [TokenKind; 6] = [
    TokenKind::Function,
    TokenKind::String,
    TokenKind::Number,
    TokenKind::Keyword,
    TokenKind::Type,
    TokenKind::Escape,
];

impl EditorTheme {
    /// Girinti düzeyinin rengi.
    pub fn guide(&self, level: usize) -> Color32 {
        self.token(COLORS[level % COLORS.len()])
    }
}

/// İmlecin bloğu: çizgisinin sütunu ve satırları.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Scope {
    col: usize,
    lines: Range<usize>,
}

/// (sürüm, bilinen satır sayısı, sekme genişliği)
type Key = (u64, usize, usize);

#[derive(Default)]
pub struct GuideCache {
    key: Option<Key>,
    unit: usize,
    scope: Option<(usize, Option<Scope>)>,
}

/// Satırın girintisi (sütun); yalnızca boşluk içeriyorsa `None`.
pub fn indent(s: &Snapshot, line: usize, tab: usize) -> Option<usize> {
    let r = nav::line_range(s, line);
    let lead = s.read(r.start..r.end.min(r.start + MAX_LEAD));
    let mut col = 0;
    for b in lead.iter() {
        match b {
            b' ' => col += 1,
            b'\t' => col = (col / tab + 1) * tab,
            _ => return Some(col),
        }
    }
    (r.len() > MAX_LEAD).then_some(col)
}

/// Belgenin girinti adımı: ardışık satırlarda en sık görülen artış. Ayardan farklı girintilenmiş
/// dosyada da çizgiler blokların başına denk gelir.
fn unit(s: &Snapshot, tab: usize) -> usize {
    let mut votes = [0usize; 9];
    let (mut tabs, mut before) = (0, 0);
    for line in 0..nav::known_lines(s).min(SAMPLE) {
        let Some(col) = indent(s, line, tab) else {
            continue;
        };
        if col > 0 && s.byte_at(nav::line_range(s, line).start) == Some(b'\t') {
            tabs += 1;
        } else if (2..votes.len()).contains(&col.saturating_sub(before)) {
            votes[col - before] += 1;
        }
        before = col;
    }
    let (step, n) = (2..votes.len())
        .map(|i| (i, votes[i]))
        .fold((tab, 0), |a, b| if b.1 > a.1 { b } else { a });
    if n > tabs { step } else { tab }
}

/// Boş satır, komşularından sığ olanın bloğundadır.
fn between(above: usize, below: usize) -> usize {
    above.min(below) + usize::from(above != below)
}

/// `lines` satırlarının girintileri; boş satırlar komşularına göre doldurulur.
fn indents(s: &Snapshot, lines: Range<usize>, tab: usize) -> Vec<usize> {
    let known = nav::known_lines(s);
    let own: Vec<_> = lines.clone().map(|l| indent(s, l, tab)).collect();
    let mut above = match own.first() {
        Some(None) => {
            let mut near = (0..lines.start).rev().take(NEAR);
            near.find_map(|l| indent(s, l, tab))
        }
        _ => None,
    };
    let last = match own.last() {
        Some(None) => (lines.end..known).take(NEAR).find_map(|l| indent(s, l, tab)),
        _ => None,
    };
    let mut out = Vec::with_capacity(own.len());
    for (i, col) in own.iter().enumerate() {
        out.push(col.unwrap_or_else(|| {
            let below = own[i..].iter().find_map(|c| *c).or(last);
            between(above.unwrap_or(0), below.unwrap_or(0))
        }));
        above = col.or(above);
    }
    out
}

/// İmlecin satırını saran blok. Bloğu açan ve kapatan satırda da o blok seçilir.
fn scope(s: &Snapshot, line: usize, unit: usize, tab: usize) -> Option<Scope> {
    let known = nav::known_lines(s);
    let up = || (0..line).rev().take(SCOPE);
    let down = || (line + 1..known).take(SCOPE);
    let own = indent(s, line, tab);
    let above = up().find_map(|l| indent(s, l, tab)).unwrap_or(0);
    let below = down().find_map(|l| indent(s, l, tab)).unwrap_or(0);
    let here = own.unwrap_or_else(|| between(above, below));
    let (opens, closes) = (own.is_some() && below > here, own.is_some() && above > here);
    let depth = if opens {
        below
    } else if closes {
        above
    } else {
        here
    };
    let col = depth.checked_sub(1)? / unit * unit;
    // Sondaki boş satırlar bloğa girmez.
    let reach = |lines: &mut dyn Iterator<Item = usize>| {
        let mut last = line;
        for l in lines {
            match indent(s, l, tab) {
                Some(c) if c <= col => break,
                Some(_) => last = l,
                None => {}
            }
        }
        last
    };
    let first = if opens { line + 1 } else { reach(&mut up()) };
    let last = if closes && !opens {
        line - 1
    } else {
        reach(&mut down())
    };
    Some(Scope {
        col,
        lines: first..last + 1,
    })
}

impl GuideCache {
    fn update(&mut self, s: &Snapshot, tab: usize, caret: usize) {
        let key = (s.revision(), nav::known_lines(s), tab);
        if self.key != Some(key) {
            self.key = Some(key);
            self.unit = unit(s, tab);
            self.scope = None;
        }
        if self.scope.as_ref().is_none_or(|(l, _)| *l != caret) {
            self.scope = Some((caret, scope(s, caret, self.unit, tab)));
        }
    }
}

impl EditorView {
    pub(crate) fn update_guides(&mut self, s: &Snapshot, tab: usize, caret: usize) {
        self.caches.guides.update(s, tab.max(1), caret);
    }
}

impl Canvas<'_> {
    pub fn guides(&self, rows: &[Painted], s: &Snapshot, cache: &GuideCache) {
        // Gizli satırlar yüzünden görünenler birkaç parçaya ayrılabilir.
        for part in rows.chunk_by(|a, b| b.row.line <= a.row.line + 1) {
            self.guides_of(part, s, cache);
        }
    }

    fn guides_of(&self, rows: &[Painted], s: &Snapshot, cache: &GuideCache) {
        let (Some(a), Some(b)) = (rows.first(), rows.last()) else {
            return;
        };
        let (first, unit) = (a.row.line, cache.unit.max(1));
        let cols = indents(s, first..b.row.line + 1, self.m.tab.max(1));
        let scope = cache.scope.as_ref().and_then(|(_, s)| s.as_ref());
        // Kaydırılan satırın devamı sıfırıncı sütundan başlar; çizgi yazının üstüne binerdi.
        for r in rows.iter().filter(|r| r.row.is_first()) {
            let line = r.row.line;
            for (level, col) in (0..cols[line - first]).step_by(unit).enumerate() {
                let x = self.text.left() + (col as f64 * self.m.cell - self.scroll_x) as f32;
                if x < self.text.left() - 1.0 || x > self.text.right() {
                    continue;
                }
                let active = scope.is_some_and(|s| s.col == col && s.lines.contains(&line));
                let (width, strength) = if active { (2.0, 1.0) } else { (1.0, 0.6) };
                let x = (x * self.m.ppp).round() / self.m.ppp + width / 2.0;
                let color = self.t.guide(level).gamma_multiply(strength);
                let y = r.y..=r.y + self.m.row_h;
                self.p.vline(x, y, Stroke::new(width, color));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rp_text::Buffer;

    fn snap(text: &str) -> Snapshot {
        Buffer::from_bytes(text.as_bytes().to_vec()).snapshot()
    }

    #[test]
    fn step_comes_from_the_document() {
        assert_eq!(unit(&snap("a\n  b\n    c\n  d\n"), 4), 2);
        assert_eq!(unit(&snap("a\n\tb\n\t\tc\n"), 8), 8);
        assert_eq!(unit(&snap("a\nb\n"), 4), 4);
        // Tek boşlukluk hizalama adım sayılmaz.
        assert_eq!(unit(&snap("/*\n * x\n */\nf\n    y\n"), 4), 4);
    }

    #[test]
    fn blank_lines_stay_inside_their_block() {
        let s = snap("f {\n\n    a\n\n    b\n   \n}\n");
        assert_eq!(indents(&s, 0..7, 4), [0, 1, 4, 4, 4, 1, 0]);
        // Komşular ekranın dışında olabilir.
        assert_eq!(indents(&s, 3..4, 4), [4]);
        assert_eq!(indents(&s, 1..2, 4), [1]);
    }

    #[test]
    fn scope_follows_the_caret() {
        let s = snap("f {\n    if x {\n        a\n\n        b\n    }\n    c\n}\n\nz\n");
        let at = |line| scope(&s, line, 4, 4).map(|s| (s.col, s.lines));
        for (line, want) in [
            // Bloğu açan ve kapatan satır da bloğu gösterir.
            (0, Some((0, 1..7))),
            (1, Some((4, 2..5))),
            (2, Some((4, 2..5))),
            (3, Some((4, 2..5))),
            (5, Some((4, 2..5))),
            (6, Some((0, 1..7))),
            (7, Some((0, 1..7))),
            (9, None),
        ] {
            assert_eq!(at(line), want, "{line}");
        }
    }

    #[test]
    fn giant_lines_are_read_briefly() {
        let s = snap(&" ".repeat(10_000));
        assert_eq!(indent(&s, 0, 4), Some(MAX_LEAD));
    }
}
