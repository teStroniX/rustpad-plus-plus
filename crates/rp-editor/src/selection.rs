//! Seçim kümesinin düzenlenmesi: sıralı, çakışmasız, birincili belli.
use rp_text::Selection;

/// Sıralar ve birleştirir. `primary` girdideki birincilin sırasıdır; yenisini döner.
/// `goals` boşsa yok sayılır, değilse seçimlerle birlikte taşınır.
pub fn normalize(sels: &mut Vec<Selection>, goals: &mut Vec<f64>, primary: usize) -> usize {
    if goals.len() != sels.len() {
        goals.clear();
    }
    let key = |s: &Selection| (s.range().start, s.range().end);
    let apart = |a: &Selection, b: &Selection| {
        let (a, b) = (a.range(), b.range());
        a.end < b.start || (a.end == b.start && !a.is_empty() && !b.is_empty())
    };
    if sels
        .windows(2)
        .all(|w| key(&w[0]) <= key(&w[1]) && apart(&w[0], &w[1]))
    {
        return primary;
    }
    let mut idx: Vec<usize> = (0..sels.len()).collect();
    idx.sort_by_key(|i| key(&sels[*i]));
    let mut out: Vec<Selection> = Vec::with_capacity(sels.len());
    let mut g = Vec::with_capacity(goals.len());
    let mut new_primary = 0;
    for i in idx {
        let s = sels[i];
        if let Some(last) = out.last_mut().filter(|l| !apart(l, &s)) {
            let (a, b) = (last.range(), s.range());
            let end = a.end.max(b.end);
            // Yön, birincilin ya da boş olmayanın yönüdür.
            let lead = if i == primary || last.is_empty() { s } else { *last };
            *last = if lead.head < lead.anchor {
                Selection {
                    anchor: end,
                    head: a.start,
                }
            } else {
                Selection {
                    anchor: a.start,
                    head: end,
                }
            };
        } else {
            out.push(s);
            g.extend(goals.get(i));
        }
        if i == primary {
            new_primary = out.len() - 1;
        }
    }
    *sels = out;
    *goals = g;
    new_primary
}

/// Geri alma geçmişi için: birincil sona alınır ("son eklenen birincildir").
pub fn primary_last(sels: &[Selection], primary: usize) -> Vec<Selection> {
    let mut v = sels.to_vec();
    if primary < v.len() {
        let p = v.remove(primary);
        v.push(p);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn s(anchor: usize, head: usize) -> Selection {
        Selection { anchor, head }
    }

    #[test]
    fn table() {
        for (mut v, primary, want, wp) in [
            (vec![s(5, 5), s(1, 1)], 1, vec![s(1, 1), s(5, 5)], 0),
            (vec![s(1, 1), s(1, 1)], 1, vec![s(1, 1)], 0),
            (vec![s(0, 4), s(6, 3)], 1, vec![s(6, 0)], 0),
            (vec![s(0, 3), s(3, 5)], 1, vec![s(0, 3), s(3, 5)], 1),
            (vec![s(3, 0), s(3, 3)], 0, vec![s(3, 0)], 0),
        ] {
            let p = normalize(&mut v, &mut vec![], primary);
            assert_eq!((v, p), (want, wp));
        }
    }

    proptest! {
        #[test]
        fn always_sorted_and_disjoint(raw in prop::collection::vec((0usize..40, 0usize..40), 1..12)) {
            let mut v: Vec<_> = raw.iter().map(|(a, h)| s(*a, *h)).collect();
            let last = *v.last().unwrap();
            let n = v.len() - 1;
            let p = normalize(&mut v, &mut vec![], n);
            for w in v.windows(2) {
                prop_assert!(w[0].range().end <= w[1].range().start && w[0] != w[1]);
            }
            let r = v[p].range();
            prop_assert!(r.start <= last.range().start && last.range().end <= r.end);
        }
    }
}
