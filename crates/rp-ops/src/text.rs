//! Satır içi boşluk, yorum ve satır sonu işlemleri.
use crate::lines::{Outcome, delete_edit, indent_len, is_blank, is_space, line_scopes, scopes, visit};
use crate::map::Mapper;
use rp_text::{Edit, Eol, Selection, Snapshot};

pub(crate) fn trim(s: &Snapshot, sels: &[Selection], leading: bool) -> Outcome {
    let mut edits = vec![];
    for scope in scopes(s, sels) {
        visit(s, scope, &mut |start, line, _| {
            let r = if leading {
                start..start + indent_len(line)
            } else {
                let n = line.iter().rev().take_while(|&&b| is_space(b)).count();
                start + line.len() - n..start + line.len()
            };
            if !r.is_empty() {
                edits.push(delete_edit(r));
            }
        });
    }
    let sels = Mapper::new(&edits).selections(sels, false);
    (edits, sels)
}

/// Sütun, karakter sayısıdır; geniş karakterler tek sütun sayılır.
pub(crate) fn tabs_to_spaces(s: &Snapshot, sels: &[Selection], width: usize) -> Outcome {
    let mut edits = vec![];
    for scope in scopes(s, sels) {
        visit(s, scope, &mut |start, line, _| {
            let mut col = 0;
            for (i, &b) in line.iter().enumerate() {
                if b == b'\t' {
                    let n = width - col % width;
                    col += n;
                    edits.push(Edit {
                        range: start + i..start + i + 1,
                        insert: vec![b' '; n],
                    });
                } else if b & 0xC0 != 0x80 {
                    col += 1;
                }
            }
        });
    }
    let sels = Mapper::new(&edits).selections(sels, false);
    (edits, sels)
}

pub(crate) fn spaces_to_tabs(s: &Snapshot, sels: &[Selection], width: usize) -> Outcome {
    let mut edits = vec![];
    for scope in scopes(s, sels) {
        visit(s, scope, &mut |start, line, _| {
            let n = line.iter().take_while(|&&b| b == b' ' || b == b'\t').count();
            let old = &line[..n];
            let col = old
                .iter()
                .fold(0, |c, &b| if b == b'\t' { c + width - c % width } else { c + 1 });
            let mut new = vec![b'\t'; col / width];
            new.resize(col / width + col % width, b' ');
            if new != old {
                edits.push(Edit {
                    range: start..start + n,
                    insert: new,
                });
            }
        });
    }
    let sels = Mapper::new(&edits).selections(sels, false);
    (edits, sels)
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
    let mut edits = vec![];
    for (scope, indent) in scopes.into_iter().zip(indents) {
        visit(s, scope, &mut |start, line, _| {
            if is_blank(line) {
                return;
            }
            edits.push(if commented {
                let from = indent_len(line);
                let end = from + marker.len();
                let space = usize::from(line.get(end) == Some(&b' '));
                delete_edit(start + from..start + end + space)
            } else {
                Edit {
                    range: start + indent..start + indent,
                    insert: [marker, b" "].concat(),
                }
            });
        });
    }
    let sels = Mapper::new(&edits).selections(sels, true);
    (edits, sels)
}

pub(crate) fn convert_eol(s: &Snapshot, sels: &[Selection], eol: Eol) -> Outcome {
    let mut edits = vec![];
    visit(s, 0..s.len(), &mut |start, line, len| {
        let end = start + line.len();
        if eol == Eol::CrLf {
            if len == 1 {
                edits.push(Edit {
                    range: end..end,
                    insert: vec![b'\r'],
                });
            }
        } else if len == 2 {
            // `\r\r\n` geride yeni bir `\r\n` bırakmamalı.
            let extra = line.iter().rev().take_while(|&&b| b == b'\r').count();
            edits.push(delete_edit(end - extra..end + 1));
        }
    });
    let sels = Mapper::new(&edits).selections(sels, false);
    (edits, sels)
}
