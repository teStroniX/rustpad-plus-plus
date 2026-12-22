//! Ayarlardaki kısayollar sayfası.
use super::settings_page::{card, item};
use super::widgets::{Icon, icon_button};
use crate::app::App;
use crate::commands::{self, COMMANDS, Chord, Cmd, Def, Menu};
use crate::i18n::{T, fill};
use crate::theme::Palette;
use egui::{Button, Context, Event, Key, Response, RichText, Role, Stroke, TextEdit, Ui, WidgetInfo};

/// Yeni tuşu beklenen kısayol.
pub struct Capture {
    cmd: Cmd,
    /// Yerine yenisi gelecek tuş; yoksa yenisi eklenir.
    old: Option<Chord>,
    /// Basılan tuşun neden olmadığı.
    note: Option<String>,
    /// Basılan tuş başka komutta; onay bekliyor.
    taken: Option<(Chord, &'static Def)>,
}

/// Değiştirici tuş tek başına kısayol değildir.
fn is_modifier(k: Key) -> bool {
    matches!(
        k,
        Key::AltLeft
            | Key::AltRight
            | Key::ShiftLeft
            | Key::ShiftRight
            | Key::ControlLeft
            | Key::ControlRight
    )
}

impl App {
    /// Kısayol bekleniyorsa klavyeyi ona ayırır.
    pub fn capture_key(&mut self, ctx: &Context) -> bool {
        if self.settings_ui.capture.is_none() {
            return false;
        }
        let events = ctx.input_mut(|i| {
            let typed = |e: &Event| {
                matches!(
                    e,
                    Event::Key { .. } | Event::Text(_) | Event::Copy | Event::Cut | Event::Paste(_)
                )
            };
            let (keys, rest) = std::mem::take(&mut i.events).into_iter().partition(typed);
            i.events = rest;
            let keys: Vec<Event> = keys;
            keys
        });
        for (i, e) in events.iter().enumerate() {
            let chord = match e {
                // İşletim sistemi katmanı pano tuşlarını bu olaylara çevirir.
                Event::Copy | Event::Cut | Event::Paste(_) => Err(T::KeyClipboard),
                Event::Key {
                    key,
                    pressed: true,
                    modifiers: m,
                    ..
                } if !is_modifier(*key) => {
                    let c = Chord {
                        ctrl: m.command,
                        shift: m.shift,
                        alt: m.alt,
                        key: *key,
                    };
                    if *key == Key::Escape && !m.any() {
                        self.settings_ui.capture = None;
                        return true;
                    }
                    let types = m.alt && m.command && matches!(events.get(i + 1), Some(Event::Text(_)));
                    let problem = if types { Some(T::KeyTypes) } else { c.problem() };
                    problem.map_or(Ok(c), Err)
                }
                _ => continue,
            };
            self.captured(chord);
            break;
        }
        true
    }

    fn captured(&mut self, chord: Result<Chord, T>) {
        let lang = self.lang;
        let Some(c) = &mut self.settings_ui.capture else {
            return;
        };
        (c.note, c.taken) = (None, None);
        match chord {
            Err(why) => c.note = Some(lang.t(why).to_owned()),
            Ok(k) => match commands::owner(k).filter(|d| d.cmd != c.cmd) {
                Some(d) => {
                    let name = lang.t(d.name).trim_end_matches('…');
                    c.note = Some(fill(lang.t(T::KeyTaken), &[&k.text(), name]));
                    c.taken = Some((k, d));
                }
                None => self.set_key(Some(k)),
            },
        }
    }

    /// Beklenen kısayolu yazar; `None` eskisini kaldırır.
    fn set_key(&mut self, new: Option<Chord>) {
        let Some(c) = self.settings_ui.capture.take() else {
            return;
        };
        let Some(def) = commands::find(c.cmd) else { return };
        let mut list = def.chords();
        let at = c.old.and_then(|o| list.iter().position(|k| *k == o));
        if let Some(i) = at {
            list.remove(i);
        }
        if let Some(n) = new.filter(|n| !list.contains(n)) {
            list.insert(at.unwrap_or(list.len()), n);
        }
        commands::assign(&mut self.settings.keys, def, &list);
    }

    pub(super) fn keys_page(&mut self, ui: &mut Ui, p: &Palette) {
        let lang = self.lang;
        ui.weak(lang.t(T::KeysHelp));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let edit = TextEdit::singleline(&mut self.settings_ui.filter).hint_text(lang.t(T::KeysSearch));
            let r = ui.add_sized([300.0, 26.0], edit);
            r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, lang.t(T::KeysSearch)));
            let changed = !self.settings.keys.is_empty();
            if ui
                .add_enabled(changed, Button::new(lang.t(T::KeysReset)))
                .clicked()
            {
                self.settings.keys.clear();
                self.settings_ui.capture = None;
                commands::set_shortcuts(&self.settings.keys);
            }
        });
        let wanted = lower(self.settings_ui.filter.trim());
        let mut any = false;
        for (menu, title, _) in Menu::ALL {
            let shown: Vec<&'static Def> = COMMANDS
                .iter()
                .filter(|d| d.menu == menu)
                .filter(|d| {
                    let keys = d.chords().iter().map(Chord::text).collect::<Vec<_>>().join(" ");
                    let sub = d.sub.map_or("", |s| lang.t(s));
                    lower(&format!("{} {sub} {keys} {}", lang.t(d.name), d.hint)).contains(&wanted)
                })
                .collect();
            if shown.is_empty() {
                continue;
            }
            any = true;
            card(ui, p, Some(lang.t(title)), |ui| {
                for d in shown {
                    self.key_row(ui, p, d);
                }
            });
        }
        if !any {
            ui.add_space(12.0);
            ui.weak(lang.t(T::KeysNone));
        }
    }

    fn key_row(&mut self, ui: &mut Ui, p: &Palette, d: &'static Def) {
        let lang = self.lang;
        let t = |k| lang.t(k);
        let mut name = t(d.name).trim_end_matches('…').to_owned();
        if let Some(sub) = d.sub {
            name = format!("{}: {name}", t(sub));
        }
        let capture = self.settings_ui.capture.as_ref().filter(|c| c.cmd == d.cmd);
        if let Some(c) = capture {
            let note = c.note.clone().unwrap_or_else(|| t(T::KeyPress).to_owned());
            let (taken, old, error) = (c.taken, c.old, c.note.is_some());
            let hint = if error { &note } else { "" };
            item(ui, &name, hint, 330.0, |ui| {
                if ui.button(t(T::Cancel)).clicked() {
                    self.settings_ui.capture = None;
                }
                if old.is_some() && ui.button(t(T::KeyRemove)).clicked() {
                    self.set_key(None);
                }
                if let Some((k, _)) = taken {
                    if super::widgets::primary_button(ui, t(T::KeyTake)).clicked() {
                        self.set_key(Some(k));
                    }
                } else {
                    ui.colored_label(p.accent, t(T::KeyPress));
                }
            });
            return;
        }
        let chords = d.chords();
        item(ui, &name, "", 330.0, |ui| {
            let mut start = None;
            // Sağdan sola: sıfırlama, ekleme, tuşlar.
            if self.settings.keys.contains_key(&d.id()) {
                let label = format!("{}: {name}", t(T::KeyDefault));
                if icon_button(ui, Icon::Refresh, &label).clicked() {
                    commands::assign(&mut self.settings.keys, d, d.keys);
                }
            }
            if icon_button(ui, Icon::Plus, &format!("{}: {name}", t(T::KeyAdd))).clicked() {
                start = Some(None);
            }
            for k in chords.iter().rev() {
                if chip(ui, p, &k.text(), &format!("{name}: {}", k.text())).clicked() {
                    start = Some(Some(*k));
                }
            }
            if !d.hint.is_empty() {
                ui.label(RichText::new(d.hint).size(12.5).color(p.weak))
                    .on_hover_text(t(T::KeyFixed));
            }
            if let Some(old) = start {
                self.settings_ui.capture = Some(Capture {
                    cmd: d.cmd,
                    old,
                    note: None,
                    taken: None,
                });
            }
        });
    }
}

/// Tuş takımı görünümündeki düğme.
fn chip(ui: &mut Ui, p: &Palette, text: &str, name: &str) -> Response {
    let b = Button::new(RichText::new(text).size(12.5).color(p.text))
        .fill(p.raised)
        .stroke(Stroke::new(1.0, p.border));
    let r = ui.add(b);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    r
}

/// Aramada büyük küçük harf ve Türkçe i/ı ayrımı yapılmaz.
fn lower(s: &str) -> String {
    let fold = |c: char| if matches!(c, 'İ' | 'I' | 'ı') { 'i' } else { c };
    s.chars().map(fold).flat_map(char::to_lowercase).collect()
}
