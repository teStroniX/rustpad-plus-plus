//! Bulanık eşleme: harfler sırayla geçmeli; ardışık ve sözcük başı eşleşmeler öne çıkar.

/// Türkçe harfleri ASCII karşılığına indirger; "satir" yazınca "Satır" bulunur.
fn fold(c: char) -> char {
    match c {
        'ı' | 'I' | 'İ' => 'i',
        'ş' | 'Ş' => 's',
        'ç' | 'Ç' => 'c',
        'ğ' | 'Ğ' => 'g',
        'ü' | 'Ü' => 'u',
        'ö' | 'Ö' => 'o',
        _ => c.to_lowercase().next().unwrap_or(c),
    }
}

/// Eşleşme yoksa `None`; büyük puan daha iyi. Boş sorgu her şeye 0 verir.
pub fn score(query: &str, text: &str) -> Option<i32> {
    let q: Vec<char> = query.chars().filter(|c| !c.is_whitespace()).map(fold).collect();
    if q.is_empty() {
        return Some(0);
    }
    let raw: Vec<char> = text.chars().collect();
    let t: Vec<char> = raw.iter().copied().map(fold).collect();
    let boundary = |i: usize| {
        i == 0 || !raw[i - 1].is_alphanumeric() || (raw[i].is_uppercase() && raw[i - 1].is_lowercase())
    };
    // best[i]: son harfi t[i] ile eşleşen en iyi puan.
    let mut best: Vec<Option<i32>> = vec![None; t.len()];
    for (qi, &qc) in q.iter().enumerate() {
        let mut next = vec![None; t.len()];
        let mut reach: Option<i32> = (qi == 0).then_some(0);
        for i in 0..t.len() {
            if t[i] == qc {
                let bonus = if boundary(i) { 10 } else { 1 };
                let gap = reach.map(|r| r + bonus);
                let run = (qi > 0 && i > 0)
                    .then(|| best[i - 1])
                    .flatten()
                    .map(|b| b + 8 + bonus);
                next[i] = gap.max(run);
            }
            if qi > 0
                && let Some(b) = best[i]
            {
                reach = Some(reach.map_or(b, |r| r.max(b)));
            }
        }
        best = next;
    }
    let top = best.into_iter().flatten().max()?;
    Some(top * 4 - t.len().min(60) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rank<'a>(q: &str, items: &[&'a str]) -> Vec<&'a str> {
        let mut v: Vec<_> = items
            .iter()
            .filter_map(|i| score(q, i).map(|s| (-s, *i)))
            .collect();
        v.sort_by_key(|x| x.0);
        v.into_iter().map(|x| x.1).collect()
    }

    #[test]
    fn subsequence_only() {
        assert!(score("kyt", "Kaydet").is_some());
        assert!(score("tyk", "Kaydet").is_none());
        assert!(score("kaydett", "Kaydet").is_none());
        assert_eq!(score(" ", "x"), Some(0));
    }

    #[test]
    fn turkish_letters_fold() {
        assert!(score("satir", "Satırı çoğalt").is_some());
        assert!(score("ISIK", "ışık").is_some());
        assert!(score("cogalt", "Satırı ÇOĞALT").is_some());
    }

    #[test]
    fn ranking() {
        assert_eq!(
            rank("save", &["Unsaved vectors", "Save", "Save all"])[..2],
            ["Save", "Save all"]
        );
        assert_eq!(
            rank("sa", &["Close as", "Save as", "Sort ascending"])[0],
            "Save as"
        );
    }
}
