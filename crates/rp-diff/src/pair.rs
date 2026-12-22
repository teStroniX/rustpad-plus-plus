//! Değişen bir blokta hangi satırın hangisinin karşısında duracağı.
use crate::{Hunk, MAX_LINE, Options, tokens};
use rp_text::Snapshot;
use std::hash::{BuildHasher, RandomState};
use std::ops::Range;

/// Daha uzun bloklarda satırlar sırayla eşleşir.
const MAX_LINES: usize = 4000;
/// Bir karşılaştırmada benzerlik için en fazla iş; birimi bir sözcük karşılaştırması.
const BUDGET: usize = 60_000_000;
/// Bir satırı ve bir sözcüğü okuyup özetlemenin aynı birimle yaklaşık bedeli.
const READ_LINE: usize = 100;
const READ_WORD: usize = 16;
/// Benzerlik ve puan ölçeği.
const ONE: u64 = 1024;

/// Satırın sözcükleri sıradan bağımsız: (özet, ağırlık), özete göre sıralı.
struct Bag {
    words: Vec<(u64, u32)>,
    total: u64,
}

fn bag(line: &[u8], state: &RandomState) -> Bag {
    let words = tokens(line, Options { ignore_space: true }).into_iter();
    let mut words: Vec<_> = words
        .map(|r| (state.hash_one(&line[r.clone()]), r.len() as u32))
        .collect();
    words.sort_unstable();
    let total = words.iter().map(|w| w.1 as u64).sum();
    Bag { words, total }
}

/// Eşleşmenin değeri; benzemeyen satırlarda 0. Kısa satırlar (`}` gibi) az puan alır, yoksa
/// anlamlı satırların eşleşmesini bozarlar.
fn score(a: &Bag, b: &Bag) -> u32 {
    let sum = a.total + b.total;
    if sum == 0 {
        return 1;
    }
    let similar = |common: u64| 2 * common * ONE / sum;
    let least = ONE / 2;
    if similar(a.total.min(b.total)) < least {
        return 0;
    }
    let (mut i, mut j, mut common) = (0, 0, 0);
    while let (Some(x), Some(y)) = (a.words.get(i), b.words.get(j)) {
        match x.0.cmp(&y.0) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                common += x.1 as u64;
                (i, j) = (i + 1, j + 1);
            }
        }
    }
    let s = similar(common);
    if s < least {
        return 0;
    }
    // Kare: bir çok benzer çift, iki az benzer çiftten iyidir.
    (s * s / ONE * a.total.min(b.total).min(16) / 16).max(1) as u32
}

/// Toplam puanı en yüksek, sırası bozulmayan eşleşme. Eşitlikte üstteki satırlar eşleşir.
fn best(a: &[Bag], b: &[Bag]) -> Vec<(usize, usize)> {
    let w = b.len() + 1;
    let scores: Vec<u32> = a
        .iter()
        .flat_map(|x| b.iter().map(move |y| score(x, y)))
        .collect();
    // sum[i][j]: i ve j'den sonraki satırların en iyi toplamı.
    let mut sum = vec![0u32; (a.len() + 1) * w];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            let s = scores[i * b.len() + j];
            let skip = sum[(i + 1) * w + j].max(sum[i * w + j + 1]);
            sum[i * w + j] = if s > 0 {
                skip.max(s + sum[(i + 1) * w + j + 1])
            } else {
                skip
            };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, vec![]);
    while i < a.len() && j < b.len() {
        let s = scores[i * b.len() + j];
        if s > 0 && sum[i * w + j] == s + sum[(i + 1) * w + j + 1] {
            out.push((i, j));
            (i, j) = (i + 1, j + 1);
        } else if sum[i * w + j] == sum[(i + 1) * w + j] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// Farkları, benzer satırlar karşı karşıya gelecek biçimde böler: her parçada satırlar baştan
/// sırayla eşleşir, artanın karşısı boştur.
pub fn parts(left: &Snapshot, right: &Snapshot, hunks: &[Hunk]) -> Vec<Hunk> {
    let state = RandomState::new();
    let mut budget = BUDGET;
    let mut out = Vec::with_capacity(hunks.len());
    for h in hunks {
        let (n, m) = (h.left.len(), h.right.len());
        // Bütçeye sığmayacağı belli olan blok hiç okunmaz.
        let least = (n + m) * READ_LINE + n * m * 4;
        if n == 0 || m == 0 || n * m == 1 || n + m > MAX_LINES || budget < least {
            out.push(h.clone());
            continue;
        }
        let bags = |s: &Snapshot, lines: &Range<usize>| -> Vec<Bag> {
            let line = |l| {
                let r = s.line_range(l).unwrap_or(0..0);
                bag(&s.read(r.start..r.end.min(r.start + MAX_LINE)), &state)
            };
            lines.clone().map(line).collect()
        };
        let (a, b) = (bags(left, &h.left), bags(right, &h.right));
        let words = |b: &[Bag]| b.iter().map(|b| b.words.len()).sum::<usize>();
        let (x, y) = (words(&a), words(&b));
        budget = budget.saturating_sub((n + m) * READ_LINE + (x + y) * READ_WORD);
        let Some(rest) = budget.checked_sub(x * m + y * n + n * m) else {
            out.push(h.clone());
            continue;
        };
        budget = rest;
        let mut from = (h.left.start, h.right.start);
        for (i, j) in best(&a, &b) {
            let at = (h.left.start + i, h.right.start + j);
            if at.0 - from.0 != at.1 - from.1 {
                out.push(Hunk {
                    left: from.0..at.0,
                    right: from.1..at.1,
                });
                from = at;
            }
        }
        out.push(Hunk {
            left: from.0..h.left.end,
            right: from.1..h.right.end,
        });
    }
    out
}
