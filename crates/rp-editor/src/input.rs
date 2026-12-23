//! Klavye, pano ve IME olayları. İşlenen olaylar girdiden çıkarılır; uygulamaya ait kısayollar kalır.
use crate::commands::Erase;
use crate::metrics::Metrics;
use crate::state::Reveal;
use crate::{Command, EditorOptions, EditorView, nav};
use egui::{Event, ImeEvent, Key, Modifiers};
use rp_syntax::Highlighter;
use rp_text::{Buffer, Edit, Selection, Snapshot};

#[derive(Clone, Copy)]
enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    Home,
    End,
    DocStart,
    DocEnd,
}

impl EditorView {
    /// Odaktayken çağrılır. Buffer değiştiyse `true`.
    pub(crate) fn keyboard(
        &mut self,
        ui: &egui::Ui,
        m: &Metrics,
        b: &mut Buffer,
        hl: &mut Highlighter,
        o: &EditorOptions,
    ) -> bool {
        let events = ui.input_mut(|i| std::mem::take(&mut i.events));
        let mut rest = Vec::with_capacity(events.len());
        let mut changed = false;
        for e in events {
            let used = self.event(ui.ctx(), m, &e, b, hl, o);
            if used.is_some()
                && let Some(r) = &mut self.state.recorded
            {
                r.push(e.clone());
            }
            match used {
                Some(c) => changed |= c,
                None => rest.push(e),
            }
        }
        // Bu arada eklenen olay varsa korunur.
        ui.input_mut(|i| {
            rest.append(&mut i.events);
            i.events = rest;
        });
        changed
    }

    /// Bir girdi olayını uygular. `None`: olay bize ait değil; `Some(true)`: metin değişti.
    fn event(
        &mut self,
        ctx: &egui::Context,
        m: &Metrics,
        e: &Event,
        b: &mut Buffer,
        hl: &mut Highlighter,
        o: &EditorOptions,
    ) -> Option<bool> {
        match e {
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => self.key(ctx, m, *key, *modifiers, b, hl, o),
            Event::Text(t) => {
                let changed = !o.read_only && self.type_text(b, hl, t, o);
                self.state.typed = changed && t.ends_with(|c: char| c.is_alphanumeric() || c == '_');
                Some(changed)
            }
            Event::Paste(t) => Some(!o.read_only && !t.is_empty() && self.paste(b, hl, t).is_ok()),
            Event::Copy => {
                self.copy(ctx, b, o);
                Some(false)
            }
            Event::Cut => Some(self.cut(ctx, b, hl, o)),
            Event::Ime(ime) => Some(self.ime(ime, b, hl, o)),
            _ => None,
        }
    }

    /// Kaydedilmiş bir girdiyi klavyeden gelmiş gibi, çizim beklemeden uygular.
    pub fn replay(
        &mut self,
        ctx: &egui::Context,
        e: &Event,
        b: &mut Buffer,
        hl: &mut Highlighter,
        o: &EditorOptions,
    ) -> bool {
        let m = self.caches.metrics(ctx, o);
        self.state.eol = Some(o.eol);
        self.state.tab = m.tab;
        self.sync(&b.snapshot());
        self.event(ctx, &m, e, b, hl, o).unwrap_or(false)
    }
    /// Açıkken işlenen girdiler biriktirilir (makro kaydı).
    pub fn record_input(&mut self, on: bool) {
        self.state.recorded = on.then(|| self.state.recorded.take().unwrap_or_default());
    }
    pub fn take_recorded(&mut self) -> Vec<Event> {
        self.state
            .recorded
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }
    /// Açıkken kopyalanan metin `take_copied` ile de alınabilir.
    pub fn keep_copies(&mut self, on: bool) {
        (self.state.keep_copies, self.state.copied) = (on, None);
    }
    pub fn take_copied(&mut self) -> Option<String> {
        self.state.copied.take()
    }

    fn ime(&mut self, e: &ImeEvent, b: &mut Buffer, hl: &mut Highlighter, o: &EditorOptions) -> bool {
        self.state.blink = None;
        match e {
            // Bileşim belgeye yazılmaz, imlecin üstünde gösterilir; geri alma geçmişi temiz kalır.
            ImeEvent::Preedit { text, .. } => {
                self.state.ime = (!text.is_empty() && !o.read_only).then(|| text.clone());
                if self.state.ime.is_some() {
                    self.state.reveal = Some(Reveal::Nearest);
                }
                false
            }
            ImeEvent::Commit(t) => {
                self.state.ime = None;
                !t.is_empty() && !o.read_only && self.type_text(b, hl, t, o)
            }
            ImeEvent::DeleteSurrounding {
                before_chars,
                after_chars,
            } if !o.read_only => {
                let s = b.snapshot();
                let head = self.primary().head;
                let (mut start, mut end) = (head, head);
                (0..*before_chars).for_each(|_| start = nav::prev(&s, start));
                (0..*after_chars).for_each(|_| end = nav::next(&s, end));
                let edit = Edit {
                    range: start..end,
                    insert: vec![],
                };
                start < end
                    && self
                        .apply(b, hl, &[edit], vec![Selection::caret(start)], false)
                        .is_ok()
            }
            _ => false,
        }
    }

    /// `None`: tuş bize ait değil.
    #[expect(clippy::too_many_arguments)]
    fn key(
        &mut self,
        ctx: &egui::Context,
        m: &Metrics,
        key: Key,
        mods: Modifiers,
        b: &mut Buffer,
        hl: &mut Highlighter,
        o: &EditorOptions,
    ) -> Option<bool> {
        let (key, mods) = if cfg!(target_os = "macos") {
            if mods.mac_cmd && !mods.alt && !mods.shift && key == Key::Backspace {
                return Some(!o.read_only && self.erase(b, hl, Erase::LineLeft, o));
            }
            mac_key(key, mods)
        } else {
            (key, mods)
        };
        // Alt'lı bileşimler uygulamanındır. AltGr (Ctrl+Alt) karakteri `Text` olayıyla gelir.
        if mods.alt {
            return None;
        }
        let (ctrl, shift) = (mods.ctrl || mods.command, mods.shift);
        let s = b.snapshot();
        let ro = o.read_only;
        let edit = |ok: bool| Some(ok);
        match key {
            Key::ArrowLeft if ctrl => self.go(&s, m, Move::WordLeft, shift),
            Key::ArrowRight if ctrl => self.go(&s, m, Move::WordRight, shift),
            Key::ArrowLeft => self.go(&s, m, Move::Left, shift),
            Key::ArrowRight => self.go(&s, m, Move::Right, shift),
            Key::Home => self.go(&s, m, if ctrl { Move::DocStart } else { Move::Home }, shift),
            Key::End => self.go(&s, m, if ctrl { Move::DocEnd } else { Move::End }, shift),
            Key::ArrowUp if ctrl && !shift => self.scroll_rows(&s, m, -1.0),
            Key::ArrowDown if ctrl && !shift => self.scroll_rows(&s, m, 1.0),
            Key::ArrowUp if !ctrl => self.go_rows(&s, m, -1, shift),
            Key::ArrowDown if !ctrl => self.go_rows(&s, m, 1, shift),
            Key::PageUp | Key::PageDown if !ctrl => {
                let page = (self.rows_in_view(m).floor() - 1.0).max(1.0);
                let page = if key == Key::PageUp { -page } else { page };
                self.scroll_rows(&s, m, page);
                self.go_rows(&s, m, page as i64, shift);
            }
            Key::Backspace if !(ctrl && shift) => {
                let how = if ctrl { Erase::WordLeft } else { Erase::Left };
                return edit(!ro && self.erase(b, hl, how, o));
            }
            Key::Delete if !shift => {
                let how = if ctrl { Erase::WordRight } else { Erase::Right };
                return edit(!ro && self.erase(b, hl, how, o));
            }
            Key::Enter if !ctrl => return edit(!ro && self.newline(b, hl, o)),
            Key::Tab if !ctrl && shift => return edit(!ro && self.outdent(b, hl, o)),
            Key::Tab if !ctrl => return edit(!ro && self.tab(b, hl, o)),
            Key::Insert if !ctrl && !shift => {
                self.state.overwrite = !self.state.overwrite;
                self.state.blink = None;
            }
            Key::Escape if self.selections.len() > 1 => {
                self.exec(ctx, Command::SingleCaret, b, hl, o);
            }
            Key::A if ctrl && !shift => {
                self.exec(ctx, Command::SelectAll, b, hl, o);
            }
            Key::Z if ctrl => {
                let cmd = if shift { Command::Redo } else { Command::Undo };
                return edit(self.exec(ctx, cmd, b, hl, o));
            }
            Key::Y if ctrl && !shift => return edit(self.exec(ctx, Command::Redo, b, hl, o)),
            _ => return None,
        }
        Some(false)
    }

    fn go(&mut self, s: &Snapshot, m: &Metrics, how: Move, extend: bool) {
        let forward = matches!(how, Move::Right | Move::WordRight | Move::DocStart);
        let mut g = self.caches.geo(s, m, self.state.wrap);
        let list: Vec<_> = self
            .selections
            .iter()
            .map(|sel| {
                let (h, r) = (sel.head, sel.range());
                let collapse = !extend && !r.is_empty();
                let p = match how {
                    Move::Left if collapse => r.start,
                    Move::Right if collapse => r.end,
                    Move::Left => nav::prev(s, h),
                    Move::Right => nav::next(s, h),
                    Move::WordLeft => nav::word_left(s, h),
                    Move::WordRight => nav::word_right(s, h),
                    Move::DocStart => 0,
                    Move::DocEnd => nav::line_range(s, nav::known_lines(s) - 1).end,
                    Move::Home => {
                        let row = g.row_at(h);
                        let text = nav::first_non_blank(s, &row.lr);
                        if !row.is_first() && h != row.r.start {
                            row.r.start
                        } else if h != text {
                            text
                        } else {
                            row.lr.start
                        }
                    }
                    Move::End => {
                        let row = g.row_at(h);
                        let end = g.clamp_to_row(&row, row.r.end);
                        if h == end { row.lr.end } else { end }
                    }
                };
                Selection {
                    anchor: if extend { sel.anchor } else { p },
                    head: p,
                }
            })
            .collect();
        // Kapalı blokların üstünden geçilir.
        let list = list.into_iter().map(|x| {
            let head = self.skip_hidden(s, x.head, forward);
            Selection {
                anchor: if extend { x.anchor } else { head },
                head,
            }
        });
        self.place(list.collect(), vec![], self.primary);
        self.state.reveal = Some(Reveal::Nearest);
    }

    fn go_rows(&mut self, s: &Snapshot, m: &Metrics, n: i64, extend: bool) {
        let mut g = self.caches.geo(s, m, self.state.wrap);
        let mut goals = Vec::with_capacity(self.selections.len());
        let mut list = Vec::with_capacity(self.selections.len());
        let keep = self.state.goals.len() == self.selections.len();
        for (i, sel) in self.selections.iter().enumerate() {
            // Seçim daraltılırken hareket yönündeki uçtan başlanır.
            let from = match (extend, n < 0) {
                (true, _) => sel.head,
                (false, true) => sel.range().start,
                (false, false) => sel.range().end,
            };
            let row = g.row_at(from);
            let x = if keep {
                self.state.goals[i]
            } else {
                g.x_of(&row, from)
            };
            let (to, done) = g.step(row, n);
            let p = if done == 0 { from } else { g.pos_at(&to, x) };
            goals.push(x);
            list.push(Selection {
                anchor: if extend { sel.anchor } else { p },
                head: p,
            });
        }
        self.place(list, goals, self.primary);
        self.state.reveal = Some(Reveal::Nearest);
    }
}

/// macOS'un gezinme tuşlarının bizdeki karşılığı: ⌥ sözcük, ⌘ satır ve belge uçları.
fn mac_key(key: Key, m: Modifiers) -> (Key, Modifiers) {
    let shift = if m.shift {
        Modifiers::SHIFT
    } else {
        Modifiers::NONE
    };
    let word = shift | Modifiers::CTRL;
    match key {
        Key::ArrowLeft | Key::ArrowRight | Key::Backspace | Key::Delete if m.alt && !m.command => (key, word),
        Key::ArrowUp | Key::ArrowDown if m.alt && !m.command => (key, shift),
        Key::ArrowLeft if m.mac_cmd && !m.alt => (Key::Home, shift),
        Key::ArrowRight if m.mac_cmd && !m.alt => (Key::End, shift),
        Key::ArrowUp if m.mac_cmd && !m.alt => (Key::Home, word),
        Key::ArrowDown if m.mac_cmd && !m.alt => (Key::End, word),
        _ => (key, m),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_keys_move_by_word_line_and_document() {
        let (alt, cmd) = (Modifiers::ALT, Modifiers::MAC_CMD | Modifiers::COMMAND);
        let (ctrl, shift) = (Modifiers::CTRL, Modifiers::SHIFT);
        for (key, m, want) in [
            (Key::ArrowLeft, alt, (Key::ArrowLeft, ctrl)),
            (Key::ArrowRight, alt | shift, (Key::ArrowRight, ctrl | shift)),
            (Key::Backspace, alt, (Key::Backspace, ctrl)),
            (Key::ArrowLeft, cmd, (Key::Home, Modifiers::NONE)),
            (Key::ArrowDown, cmd | shift, (Key::End, ctrl | shift)),
            (Key::ArrowUp, Modifiers::NONE, (Key::ArrowUp, Modifiers::NONE)),
            (Key::Z, cmd, (Key::Z, cmd)),
            (Key::ArrowUp, cmd | alt, (Key::ArrowUp, cmd | alt)),
        ] {
            assert_eq!(mac_key(key, m), want, "{key:?} {m:?}");
        }
    }
}
