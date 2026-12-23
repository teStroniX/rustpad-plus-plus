//! Makro: klavye girdilerini ve düzenleme komutlarını kaydedip yeniden oynatır.
use crate::app::App;
use crate::commands::Cmd;
use crate::documents::DocId;
use crate::i18n::{T, fill, number};
use crate::search::find_from;
use egui::{Context, Event, Key, Modifiers};
use rp_editor::Command;
use rp_ops::Op;
use rp_search::{Cancel, Matcher, Query};
use rp_text::{Edit, Selection};
use std::time::{Duration, Instant};

/// Oynatma bir karede en çok bu kadar sürer; kalanı sonraki kareye kalır.
const SLICE: Duration = Duration::from_millis(40);

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Editörün işlediği tuş, yazı veya pano olayı.
    Input(Event),
    Edit(Command),
    Op(Op),
    Paste(String),
    Find {
        query: Query,
        forward: bool,
        /// Arama kutusuna yazılırken bulundu; aynı aramanın sonraki hali bunun yerine geçer.
        typing: bool,
    },
    /// Öneri listesinden kabul edilen sözcük.
    Complete {
        prefix: String,
        text: String,
    },
}

/// Oynatılan makro.
pub struct Playing {
    steps: Vec<Step>,
    doc: DocId,
    pane: usize,
    /// `None`: belgenin sonuna kadar.
    times: Option<usize>,
    done: usize,
    /// Sıradaki adım.
    at: usize,
    /// Oynatmadan önceki geri alma adımı sayısı.
    mark: usize,
    /// Kareler arasında kullanıcının fareyle değiştiremeyeceği seçimler.
    selections: Vec<Selection>,
    /// Son turdan sonra belgenin sonuna kalan uzaklık.
    left: usize,
    clip: Option<String>,
}

#[derive(Default)]
pub struct Macros {
    pub recording: Option<Vec<Step>>,
    pub last: Vec<Step>,
    pub playing: Option<Playing>,
}

impl Macros {
    pub fn record(&mut self, s: Step) {
        let Some(list) = &mut self.recording else { return };
        let typed = |s: &Step| matches!(s, Step::Find { typing: true, .. });
        if typed(&s) && list.last().is_some_and(typed) {
            list.pop();
        }
        list.push(s);
    }
    /// Kaydedilebilen komut.
    pub fn record_cmd(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Edit(c) => self.record(Step::Edit(c)),
            Cmd::Op(op) => self.record(Step::Op(op)),
            _ => {}
        }
    }
}

impl App {
    pub fn toggle_recording(&mut self) {
        self.focus_editor = true;
        match self.macros.recording.take() {
            None if self.macros.playing.is_none() => self.macros.recording = Some(vec![]),
            None => {}
            Some(steps) if steps.is_empty() => self.toasts.info(self.lang.t(T::MacroEmpty)),
            Some(steps) => {
                let n = number(steps.len());
                self.macros.last = steps;
                self.toasts.info(fill(self.lang.t(T::MacroRecorded), &[&n]));
            }
        }
    }

    /// Son makroyu `times` kez, verilmemişse imleç belgenin sonuna varana dek oynatır.
    pub fn play_macro(&mut self, times: Option<usize>) {
        let m = &self.macros;
        if m.last.is_empty() || m.recording.is_some() || m.playing.is_some() || self.refuse_edit() {
            return;
        }
        let pane = self.ws.focused;
        let Some((tab, d)) = self.ws.active_mut() else {
            return;
        };
        let s = d.buffer.snapshot();
        if d.loading || !s.index_ready() {
            return self.edit_error(&rp_text::EditError::NotReady);
        }
        tab.view.keep_copies(true);
        self.macros.playing = Some(Playing {
            steps: self.macros.last.clone(),
            doc: d.id,
            pane,
            times,
            done: 0,
            at: 0,
            mark: d.buffer.seal(),
            selections: tab.view.selections().to_vec(),
            left: s.len().saturating_sub(tab.view.primary().head),
            clip: None,
        });
        self.completion.popup = None;
        self.focus_editor = true;
    }

    /// Her karede: süren oynatmayı ilerletir.
    pub fn pump_macro(&mut self, ctx: &Context) {
        let Some(mut p) = self.macros.playing.take() else {
            return;
        };
        let cancel = ctx.input(|i| i.key_pressed(Key::Escape));
        // Oynatma sürerken basılan tuşlar belgeye karışmasın.
        ctx.input_mut(|i| i.events.retain(|e| !is_typing(e)));
        let started = Instant::now();
        let mut more = !cancel;
        let tab = self.ws.panes.get(p.pane).and_then(|x| x.tabs.get(x.active));
        if tab.is_none_or(|t| t.doc != p.doc) {
            more = false;
        }
        let key = self.ws.docs.get(&p.doc).map(|d| d.key());
        if more && let Some(t) = self.active_in(p.pane) {
            t.view.set_selections(p.selections.clone());
        }
        while more && started.elapsed() < SLICE {
            more = self.macro_step(ctx, &mut p);
        }
        if let Some(t) = self.active_in(p.pane).filter(|t| t.doc == p.doc) {
            p.selections = t.view.selections().to_vec();
        }
        if let Some(key) = key {
            self.after_edit(p.pane, key);
        }
        if more {
            self.macros.playing = Some(p);
        } else {
            // Bütün oynatma tek adımda geri alınır.
            if let Some(d) = self.ws.docs.get_mut(&p.doc) {
                d.buffer.join_steps(p.mark);
            }
            for t in self.ws.tabs_of(p.doc) {
                t.view.keep_copies(false);
            }
        }
        ctx.request_repaint();
    }

    fn active_in(&mut self, pane: usize) -> Option<&mut crate::documents::Tab> {
        let p = self.ws.panes.get_mut(pane)?;
        p.tabs.get_mut(p.active)
    }

    /// Bir adım oynatır; makro bittiyse ya da sürdürülemiyorsa `false`.
    fn macro_step(&mut self, ctx: &Context, p: &mut Playing) -> bool {
        let Some(step) = p.steps.get(p.at) else {
            p.at = 0;
            p.done += 1;
            let Some((tab, d)) = self.playing_view(p) else {
                return false;
            };
            // Tur imleci sona yaklaştırmadıysa makro hiç bitmezdi.
            let left = d.buffer.snapshot().len() - tab.view.primary().head;
            let closer = left < std::mem::replace(&mut p.left, left);
            return match p.times {
                Some(n) => p.done < n,
                None => closer && left > 0,
            };
        };
        p.at += 1;
        let options = self.ws.docs.get(&p.doc).map(|d| self.editor_options(d));
        let op_context = match step {
            Step::Op(op) => {
                let d = self.ws.docs.get(&p.doc);
                d.map(|d| self.op_context(*op, d, d.hl.language()))
            }
            _ => None,
        };
        let Some(options) = options else { return false };
        let Some((tab, d)) = self.playing_view(p) else {
            return false;
        };
        let (view, b, hl) = (&mut tab.view, &mut d.buffer, &mut d.hl);
        let s = b.snapshot();
        let mut failed = None;
        match step {
            Step::Input(Event::Paste(t)) | Step::Paste(t) => {
                // Makro önce kopyalıyorsa o metin yapıştırılır.
                let t = p.clip.as_ref().unwrap_or(t);
                if !t.is_empty() && view.paste(b, hl, t).is_err() {
                    return false;
                }
            }
            Step::Input(e) => {
                view.replay(ctx, e, b, hl, &options);
            }
            Step::Edit(c) => {
                view.exec(ctx, *c, b, hl, &options);
            }
            Step::Op(op) => {
                let Some(cx) = op_context else { return false };
                match rp_ops::apply(*op, &s, view.selections(), &cx) {
                    Ok(c) if c.edits.is_empty() => {}
                    Ok(c) => {
                        if view.apply(b, hl, &c.edits, c.selections, false).is_err() {
                            return false;
                        }
                    }
                    Err(e) => failed = Some(e),
                }
            }
            Step::Find {
                query,
                forward,
                typing,
            } => {
                let Ok(m) = Matcher::new(query) else { return false };
                let mut from = view.primary().range();
                if *typing {
                    from.end = from.start;
                }
                let found = find_from(&m, &s, from, *forward, 0..s.len(), false, &Cancel::default());
                let Some((r, _)) = found else { return false };
                view.set_selections(vec![Selection {
                    anchor: r.start,
                    head: r.end,
                }]);
            }
            Step::Complete { prefix, text } => {
                let head = view.primary().head;
                let start = head.saturating_sub(prefix.len());
                let same = s.read(start..head) == prefix.as_bytes();
                let edit = Edit {
                    range: if same { start } else { head }..head,
                    insert: text.clone().into_bytes(),
                };
                let end = edit.range.start + text.len();
                if view
                    .apply(b, hl, &[edit], vec![Selection::caret(end)], false)
                    .is_err()
                {
                    return false;
                }
            }
        }
        if let Some(t) = view.take_copied() {
            p.clip = Some(t);
        }
        if let Some(e) = failed {
            self.op_error(&e);
            return false;
        }
        true
    }

    fn playing_view(
        &mut self,
        p: &Playing,
    ) -> Option<(&mut crate::documents::Tab, &mut crate::documents::Document)> {
        let pane = self.ws.panes.get_mut(p.pane)?;
        let tab = pane.tabs.get_mut(pane.active).filter(|t| t.doc == p.doc)?;
        let d = self.ws.docs.get_mut(&p.doc).filter(|d| !d.loading)?;
        Some((tab, d))
    }

    /// Durum çubuğunda gösterilen kayıt ya da oynatma durumu.
    pub fn macro_status(&self) -> Option<String> {
        if let Some(p) = &self.macros.playing {
            return Some(fill(self.t(T::MacroPlaying), &[&number(p.done)]));
        }
        let steps = self.macros.recording.as_ref()?;
        Some(fill(self.t(T::MacroRecording), &[&number(steps.len())]))
    }
}

fn is_typing(e: &Event) -> bool {
    matches!(
        e,
        Event::Key { .. } | Event::Text(_) | Event::Paste(_) | Event::Cut | Event::Copy | Event::Ime(_)
    )
}

/// Editörün aldığı girdilerden kaydedilecek olanlar.
pub fn recordable(e: &Event) -> bool {
    match e {
        // Kaydırma belgeye dokunmaz.
        Event::Key { key, modifiers, .. } => {
            !(matches!(key, Key::ArrowUp | Key::ArrowDown) && modifiers.matches_logically(Modifiers::COMMAND))
        }
        Event::Ime(i) => matches!(i, egui::ImeEvent::Commit(_)),
        _ => true,
    }
}
