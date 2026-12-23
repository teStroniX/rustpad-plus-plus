//! Ayarlardaki, dosya türlerinin varsayılan uygulaması sayfası. Durum ayar dosyasında değil sistemdedir.
#[cfg(windows)]
use super::settings_page::{card, item};
#[cfg(windows)]
use super::widgets::switch;
use crate::app::App;
#[cfg(any(windows, target_os = "linux"))]
use crate::filetypes;
use crate::i18n::T;
use crate::theme::Palette;
use egui::Ui;

/// Yalnızca öteki sistemlerde görünen yazılar; Windows derlemesi onları kullanılmıyor saymasın.
#[cfg(windows)]
const _: [T; 3] = [T::TypesLinuxOn, T::TypesLinuxOff, T::TypesMac];

/// Sayfa açılınca ve pencereye dönülünce okunur.
#[cfg(windows)]
pub struct Types {
    pub store: filetypes::Store,
    pub text: Vec<filetypes::Row>,
    pub other: Vec<filetypes::Row>,
}

#[cfg(windows)]
impl Types {
    pub fn read() -> Self {
        let store = filetypes::Store::system();
        Self {
            text: store.rows(filetypes::TEXT),
            other: store.rows(filetypes::OTHER),
            store,
        }
    }
}

/// `text/plain` türünün varsayılanı biz miyiz?
#[cfg(target_os = "linux")]
pub struct Types(bool);

#[cfg(target_os = "linux")]
impl Types {
    pub fn read() -> Self {
        Self(filetypes::linux::is_default())
    }
}

#[cfg(windows)]
impl App {
    pub(super) fn types_page(&mut self, ui: &mut Ui, p: &Palette) {
        use crate::filetypes::{Family, Name, Row};
        use egui::{Event, RichText};

        // Kullanıcı Windows'ta değiştirip dönmüş olabilir.
        let back = ui.input(|i| i.events.iter().any(|e| matches!(e, Event::WindowFocused(true))));
        let state = self.settings_ui.types.take().filter(|_| !back);
        let state = state.unwrap_or_else(Types::read);
        let lang = self.lang;
        let t = |k| lang.t(k);
        let mut change: Option<(Vec<&'static Family>, bool)> = None;
        let mut ask = None;
        let mut list = |ui: &mut Ui, title: T, rows: &[Row]| {
            card(ui, p, Some(t(title)), |ui| {
                for r in rows {
                    let name = match r.family.name {
                        Name::Text(k) => t(k),
                        Name::Plain(s) => s,
                    };
                    let mut hint = r.family.types.to_owned();
                    if r.free && !r.locked.is_empty() {
                        let locked = r.locked.join(" ");
                        hint = format!("{hint}\n{}", crate::i18n::fill(t(T::TypesLocked), &[&locked]));
                    }
                    item(ui, name, &hint, 400.0, |ui| {
                        if r.free {
                            let mut on = r.on;
                            if switch(ui, &mut on, name).changed() {
                                change = Some((vec![r.family], on));
                            }
                        }
                        let all: Vec<&'static str> = r.family.types.split(' ').collect();
                        match if r.free { &r.locked } else { &all }[..] {
                            [] => {}
                            [one] => {
                                if ui.button(t(T::TypesWindows)).clicked() {
                                    ask = Some(one);
                                }
                            }
                            ref many => {
                                // Windows her türü ayrı sorar.
                                ui.menu_button(t(T::TypesWindows), |ui| {
                                    for &ext in many {
                                        if ui.button(ext).clicked() {
                                            ask = Some(ext);
                                        }
                                    }
                                });
                            }
                        }
                        let apps = r.apps.join(", ");
                        let apps = if apps.is_empty() && r.on && !r.free {
                            "Rustpad++"
                        } else {
                            &apps
                        };
                        ui.add(egui::Label::new(RichText::new(apps).size(12.0).color(p.weak)).truncate());
                    });
                }
            });
        };
        ui.label(t(T::TypesHelp));
        ui.weak(t(T::TypesHelpLocked));
        ui.add_space(8.0);
        let all = ui.horizontal(|ui| {
            let on = ui.button(t(T::TypesAll)).clicked();
            let off = ui.button(t(T::TypesNone)).clicked();
            (on || off).then_some(on)
        });
        list(ui, T::TypesText, &state.text);
        list(ui, T::TypesOther, &state.other);
        if let Some(on) = all.inner {
            // Kapatırken ötekiler de bırakılır.
            let other = if on { &[] } else { filetypes::OTHER };
            change = Some((filetypes::TEXT.iter().chain(other).collect(), on));
        }
        let mut result = Ok(());
        let changed = change.is_some();
        if let Some((families, on)) = change {
            result = state.store.set(families, on, lang);
        }
        if let Some(ext) = ask {
            result = result.and(state.store.choose_in_windows(ext, lang));
        }
        if let Err(e) = result {
            self.toasts.error(e.to_string());
        }
        self.settings_ui.types = Some(if changed { Types::read() } else { state });
    }
}

#[cfg(target_os = "linux")]
impl App {
    pub(super) fn types_page(&mut self, ui: &mut Ui, _: &Palette) {
        let on = self.settings_ui.types.get_or_insert_with(Types::read).0;
        ui.label(self.t(if on { T::TypesLinuxOn } else { T::TypesLinuxOff }));
        ui.add_space(8.0);
        if !on && ui.button(self.t(T::TypesAll)).clicked() {
            if let Err(e) = filetypes::linux::make_default() {
                self.toasts.error(e.to_string());
            }
            self.settings_ui.types = None;
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
impl App {
    pub(super) fn types_page(&mut self, ui: &mut Ui, _: &Palette) {
        ui.label(self.t(T::TypesMac));
    }
}
