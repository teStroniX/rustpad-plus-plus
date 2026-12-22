//! Komut kaydından üretilen menü çubuğu.
use crate::app::App;
use crate::commands::{COMMANDS, Def, Menu};
use crate::i18n::T;
use crate::theme;
use egui::containers::menu::{MenuBar, MenuConfig, SubMenuButton};
use egui::{Button, Ui};

impl App {
    pub(super) fn menu_bar(&mut self, ui: &mut Ui) {
        MenuBar::new()
            .style(theme::menu_style)
            .config(MenuConfig::new().style(theme::menu_style))
            .ui(ui, |ui| {
                for (menu, title) in Menu::ALL {
                    ui.menu_button(self.t(title), |ui| self.menu(ui, menu));
                }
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
                    SubMenuButton::new(format!("      {}", self.t(s))).ui(ui, |ui| {
                        ui.set_min_width(230.0);
                        let items = COMMANDS.iter().filter(|x| x.menu == menu && x.sub == Some(s));
                        for (i, x) in items.enumerate() {
                            self.menu_entry(ui, x, x.sep && i > 0);
                        }
                    });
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
        if ui.add_enabled(self.enabled(d.cmd), b).clicked() {
            self.queue.push(d.cmd);
            self.focus_editor = true;
            ui.close();
        }
    }
}
