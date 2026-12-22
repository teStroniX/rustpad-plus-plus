//! Satır içi boşluk, yorum ve satır sonu işlemleri.
use crate::lines::{Outcome, indent_len, is_blank, is_space, line_scopes, scopes, touched, visit};
use crate::map::Small;
use rp_text::{Eol, Selection, Snapshot};

pub(crate) fn trim(s: &Snapshot, sels: &[Selection], leading: bool) -> Outcome {
    let mut edits = Small::default();
    for scope in scopes(s, sels) {
        visit(s, scope, &mut |start, line, _| {
            let r = if leading {
                start..start + indent_len(line)
            } else {
                let n = line.iter().rev().take_while(|&&b| is_space(b)).count();
                start + line.len() - n..start + line.len()
            };
            if !r.is_empty() {
                edits.delete(r);
            }
        });
    }
    edits.finish(s, sels, false)
}

/// Sütun, karakter sayısıdır; geniş karakterler tek sütun sayılır.
pub(crate) fn tabs_to_spaces(s: &Snapshot, sels: &[Selection], width: usize) -> Outcome {
    let mut edits = Small::default();
    for scope in scopes(s, sels) {
        visit(s, scope, &mut |start, line, _| {
            let mut col = 0;
            for (i, &b) in line.iter().enumerate() {
                if b == b'\t' {
                    let n = width - col % width;
                    col += n;
                    edits.replace(start + i..start + i + 1, |t| t.resize(t.len() + n, b' '));
                } else if b & 0xC0 != 0x80 {
                    col += 1;
                }
            }
        });
    }
    edits.finish(s, sels, false)
}

pub(crate) fn spaces_to_tabs(s: &Snapshot, sels: &[Selection], width: usize) -> Outcome {
    let mut edits = Small::default();
    for scope in scopes(s, sels) {
        visit(s, scope, &mut |start, line, _| {
            let n = line.iter().take_while(|&&b| b == b' ' || b == b'\t').count();
            let old = &line[..n];
            let col = old
                .iter()
                .fold(0, |c, &b| if b == b'\t' { c + width - c % width } else { c + 1 });
            let (tabs, spaces) = (col / width, col % width);
            let same = n == tabs + spaces && old[..tabs].iter().all(|&b| b == b'\t');
            if !same {
                edits.replace(start..start + n, |t| {
                    t.resize(t.len() + tabs, b'\t');
                    t.resize(t.len() + spaces, b' ');
                });
            }
        });
    }
    edits.finish(s, sels, false)
}

/// Tüm dolu satırlar yorumsa yorumu kaldırır, değilse her bloğun en küçük girintisine ekler.
pub(crate) fn toggle_comment(s: &Snapshot, sels: &[Selection], marker: &[u8]) -> Outcome {
    let scopes = line_scopes(s, sels);
    let mut commented = true;
    let mut indents = vec![];
    for scope in &scopes {
        let mut min = usize::MAX;
        visit(s, scope.clone(), &mut |_, line, _| {
            if !is_blank(line) {
                let n = indent_len(line);
                min = min.min(n);
                commented &= line[n..].starts_with(marker);
            }
        });
        indents.push(min);
    }
    let mut edits = Small::default();
    for (scope, indent) in scopes.into_iter().zip(indents) {
        visit(s, scope, &mut |start, line, _| {
            if is_blank(line) {
                return;
            }
            if commented {
                let from = indent_len(line);
                let end = from + marker.len();
                let space = usize::from(line.get(end) == Some(&b' '));
                edits.delete(start + from..start + end + space);
            } else {
                edits.replace(start + indent..start + indent, |t| {
                    t.extend_from_slice(marker);
                    t.push(b' ');
                });
            }
        });
    }
    edits.finish(s, sels, true)
}

pub(crate) fn convert_eol(s: &Snapshot, sels: &[Selection], eol: Eol) -> Outcome {
    let mut edits = Small::default();
    visit(s, 0..s.len(), &mut |start, line, len| {
        let end = start + line.len();
        if eol == Eol::CrLf {
            if len == 1 {
                edits.replace(end..end, |t| t.push(b'\r'));
            }
        } else if len == 2 {
            // `\r\r\n` geride yeni bir `\r\n` bırakmamalı.
            let extra = line.iter().rev().take_while(|&&b| b == b'\r').count();
            edits.delete(end - extra..end + 1);
        }
    });
    edits.finish(s, sels, false)
}

/// Seçimlerin satır başına bir girinti ekler. Boş satır atlanır; tek satır her durumda girintilenir.
pub(crate) fn indent(s: &Snapshot, sels: &[Selection], width: usize, spaces: bool) -> Outcome {
    let unit = if spaces { vec![b' '; width] } else { vec![b'\t'] };
    let mut edits = Small::default();
    let (scopes, lines) = touched(s, sels);
    if lines == 1 {
        let at = scopes[0].start;
        edits.replace(at..at, |t| t.extend_from_slice(&unit));
    } else {
        for scope in scopes {
            visit(s, scope, &mut |start, line, _| {
                if !line.is_empty() && line[0] != b'\r' {
                    edits.replace(start..start, |t| t.extend_from_slice(&unit));
                }
            });
        }
    }
    edits.finish(s, sels, true)
}

/// Satır başından bir girinti düzeyi siler: en çok `width` bayt içinde boşluklar ve bir sekme.
pub(crate) fn outdent(s: &Snapshot, sels: &[Selection], width: usize) -> Outcome {
    let mut edits = Small::default();
    for scope in touched(s, sels).0 {
        visit(s, scope, &mut |start, line, _| {
            let head = &line[..line.len().min(width)];
            let spaces = head.iter().take_while(|&&b| b == b' ').count();
            let n = spaces + usize::from(head.get(spaces) == Some(&b'\t'));
            if n > 0 {
                edits.delete(start..start + n);
            }
        });
    }
    edits.finish(s, sels, true)
}
