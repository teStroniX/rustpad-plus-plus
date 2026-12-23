//! Komut kaydından üretilen menü çubuğu.
use crate::app::App;
use crate::commands::{COMMANDS, Def, Menu};
use crate::i18n::T;
use crate::theme;
use egui::containers::menu::{MenuBar, MenuConfig, SubMenuButton};
use egui::text::{LayoutJob, TextFormat};
use egui::{Button, Color32, Context, Event, Id, Key, Popup, Stroke, TextStyle, Ui};

/// Menü çubuğunun klavye durumu.
#[derive(Default)]
pub struct MenuKeys {
    /// Sağ Alt (AltGr) basılı; karakter yazmak içindir, menü açmaz.
    alt_gr: bool,
    /// Alt'a tek başına basıldı; bırakılınca çubuk odaklanır.
    armed: bool,
    /// Açılacak menü ve ilk öğesine verilecek odak.
    open: Option<usize>,
    focus_item: bool,
    focus_title: bool,
    /// Önceki karedeki başlıklar ve menülerinin kimlikleri.
    titles: Vec<(Id, Id)>,
    submenu: bool,
}

/// Alt'ın bastığı harf metin olarak da gelir; AltGr'ninki harfin kendisi değildir.
fn types_other(next: Option<&Event>, key: Key) -> bool {
    matches!(next, Some(Event::Text(t)) if t.to_uppercase() != key.name())
}

impl MenuKeys {
    /// Bir menü açılıyor ya da çubuk odaklanıyor.
    pub fn is_moving(&self) -> bool {
        self.open.is_some() || self.focus_item || self.focus_title
    }
}

impl App {
    /// Alt ve Alt+harf menüleri açar; açık menüde sağ/sol ok komşusuna geçer.
    pub fn menu_keys(&mut self, ctx: &Context) {
        let focused = ctx.memory(|m| m.focused());
        let title = self.menu.titles.iter().position(|t| Some(t.0) == focused);
        let shown = self.menu.titles.iter().position(|t| Popup::is_id_open(ctx, t.1));
        let modal = self.has_modal();
        let letters = Menu::ALL.map(|m| Key::from_name(self.t(m.2)));
        // ⌥ macOS'ta karakter yazar; menüler oklarla gezilir.
        let by_alt = !cfg!(target_os = "macos");
        let m = &mut self.menu;
        let mut leave = false;
        ctx.input_mut(|i| {
            let mut events = std::mem::take(&mut i.events).into_iter().peekable();
            while let Some(e) = events.next() {
                let mut taken = false;
                match &e {
                    Event::Key {
                        key: Key::AltRight,
                        pressed,
                        ..
                    } => {
                        m.alt_gr = *pressed;
                        m.armed = false;
                    }
                    Event::Key {
                        key: Key::AltLeft,
                        pressed,
                        modifiers,
                        ..
                    } => {
                        if *pressed {
                            m.armed = by_alt && !m.alt_gr && !modifiers.command && !modifiers.shift;
                        } else if std::mem::take(&mut m.armed) && !modal {
                            leave = title.is_some() || shown.is_some();
                            m.focus_title = !leave;
                        }
                    }
                    Event::Key {
                        key,
                        pressed: true,
                        modifiers: mods,
                        ..
                    } => {
                        m.armed = false;
                        let letter = letters.iter().position(|l| *l == Some(*key));
                        let alt = by_alt && mods.alt && !mods.command && !m.alt_gr;
                        if alt && !types_other(events.peek(), *key) {
                            // Alt+harf hiçbir zaman harfi yazmaz.
                            events.next_if(|e| matches!(e, Event::Text(_)));
                            if let Some(n) = letter.filter(|_| !modal && !mods.shift) {
                                m.open = Some(n);
                                taken = true;
                            }
                        } else if !mods.any() && !modal {
                            let count = letters.len();
                            m.open = match (key, title, shown) {
                                (Key::ArrowRight, _, Some(n)) if !m.submenu => Some((n + 1) % count),
                                (Key::ArrowLeft, _, Some(n)) if !m.submenu => Some((n + count - 1) % count),
                                (Key::ArrowDown, Some(n), None) => Some(n),
                                (_, Some(_), None) => letter,
                                _ => m.open,
                            };
                            taken = m.open.is_some();
                            leave |= *key == Key::Escape && (title.is_some() || shown.is_some());
                        }
                    }
                    Event::Text(_) | Event::PointerButton { .. } | Event::MouseWheel { .. } => {
                        m.armed = false
                    }
                    Event::WindowFocused(false) => (m.armed, m.alt_gr) = (false, false),
                    _ => {}
                }
                if !taken {
                    i.events.push(e);
                }
            }
        });
        if leave {
            self.menu.focus_title = false;
            Popup::close_all(ctx);
            self.focus_editor = true;
        }
        if self.menu.open.is_some() || self.menu.focus_title || leave {
            ctx.request_repaint();
        }
    }

    pub(super) fn menu_bar(&mut self, ui: &mut Ui) {
        MenuBar::new()
            .style(theme::menu_style)
            .config(MenuConfig::new().style(theme::menu_style))
            .ui(ui, |ui| {
                if let Some(n) = self.menu.open.take()
                    && let Some(t) = self.menu.titles.get(n)
                {
                    Popup::open_id(ui.ctx(), t.1);
                    self.menu.focus_item = true;
                }
                let focused = ui.memory(|m| m.focused());
                let by_keyboard = self.menu.titles.iter().any(|t| Some(t.0) == focused);
                let hint = by_keyboard
                    || (!cfg!(target_os = "macos") && ui.input(|i| i.modifiers.alt) && !self.menu.alt_gr);
                let mut titles = vec![];
                self.menu.submenu = false;
                for (menu, title, letter) in Menu::ALL {
                    let text = title_text(ui, self.t(title), self.t(letter), hint);
                    let r = ui.menu_button(text, |ui| self.menu(ui, menu)).response;
                    titles.push((r.id, Popup::default_response_id(&r)));
                    if std::mem::take(&mut self.menu.focus_title) {
                        r.request_focus();
                    }
                }
                self.menu.titles = titles;
            });
    }

    fn menu(&mut self, ui: &mut Ui, menu: Menu) {
        ui.set_min_width(250.0);
        let mut subs: Vec<T> = vec![];
        for d in COMMANDS.iter().filter(|d| d.menu == menu) {
            match d.sub {
                None => self.menu_item(ui, d),
                // Alt menü ilk komutunun yerinde açılır.
                Some(s) if !subs.contains(&s) => {
                    if d.sep {
                        ui.separator();
                    }
                    subs.push(s);
                    let sub = SubMenuButton::new(format!("      {}", self.t(s))).ui(ui, |ui| {
                        ui.set_min_width(230.0);
                        let items = COMMANDS.iter().filter(|x| x.menu == menu && x.sub == Some(s));
                        for (i, x) in items.enumerate() {
                            self.menu_entry(ui, x, x.sep && i > 0);
                        }
                    });
                    self.menu.submenu |= sub.1.is_some();
                }
                Some(_) => {}
            }
        }
    }

    fn menu_item(&mut self, ui: &mut Ui, d: &Def) {
        self.menu_entry(ui, d, d.sep);
    }

    pub(super) fn menu_entry(&mut self, ui: &mut Ui, d: &Def, sep: bool) {
        if sep {
            ui.separator();
        }
        let mark = if self.checked(d.cmd) { "✓  " } else { "      " };
        let b = Button::new(format!("{mark}{}", self.t(d.name))).shortcut_text(d.shortcut_text());
        let on = self.enabled(d.cmd);
        let r = ui.add_enabled(on, b);
        // Menü ilk karede görünmeden ölçülür; o sırada verilen odak kaybolur.
        if on && !ui.is_sizing_pass() && std::mem::take(&mut self.menu.focus_item) {
            r.request_focus();
        }
        if r.clicked() {
            // Seçimi yapan tuş, odağı aynı karede alan editöre yazılmasın.
            ui.input_mut(|i| {
                let key = |e: &Event| {
                    matches!(
                        e,
                        Event::Key {
                            key: Key::Enter | Key::Space,
                            ..
                        }
                    ) || matches!(e, Event::Text(t) if t == " ")
                };
                i.events.retain(|e| !key(e));
            });
            self.queue.push(d.cmd);
            self.focus_editor = true;
            ui.close();
        }
    }
}

/// Menü başlığı; `hint` ise Alt ile açan harfin altı çizilir.
fn title_text(ui: &Ui, title: &str, letter: &str, hint: bool) -> LayoutJob {
    let plain = TextFormat {
        font_id: TextStyle::Button.resolve(ui.style()),
        color: Color32::PLACEHOLDER,
        ..Default::default()
    };
    let mut marked = plain.clone();
    if hint {
        marked.underline = Stroke::new(1.0, ui.visuals().strong_text_color());
    }
    let at = title
        .char_indices()
        .find(|(_, c)| c.to_uppercase().to_string() == letter)
        .map_or(0..0, |(i, c)| i..i + c.len_utf8());
    let mut job = LayoutJob::default();
    for (range, format) in [
        (0..at.start, &plain),
        (at.clone(), &marked),
        (at.end..title.len(), &plain),
    ] {
        job.append(&title[range], 0.0, format.clone());
    }
    job
}
