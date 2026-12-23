//! Menünün altındaki simgeli araç çubuğu.
use super::tools::{Tool, paint};
use super::widgets::{Icon, icon_button};
use crate::app::App;
use crate::commands::{self, Cmd};
use crate::i18n::T;
use crate::theme;
use egui::{Popup, Rect, Role, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};
use rp_editor::Command as C;
use rp_ops::Op;

const BUTTON: f32 = 30.0;
const ICON: f32 = 20.0;
const GAP: f32 = 9.0;

/// Ayraçlarla ayrılan gruplar.
const GROUPS: &[&[(Cmd, Tool)]] = &[
    &[
        (Cmd::New, Tool::NewFile),
        (Cmd::Open, Tool::OpenFolder),
        (Cmd::Save, Tool::Save),
        (Cmd::SaveAll, Tool::SaveAll),
        (Cmd::CloseTab, Tool::CloseFile),
    ],
    &[
        (Cmd::Edit(C::Cut), Tool::Cut),
        (Cmd::Edit(C::Copy), Tool::Copy),
        (Cmd::Paste, Tool::Paste),
    ],
    &[(Cmd::Edit(C::Undo), Tool::Undo), (Cmd::Edit(C::Redo), Tool::Redo)],
    &[
        (Cmd::Find, Tool::Find),
        (Cmd::Replace, Tool::Replace),
        (Cmd::FindInFolder, Tool::FindInFolder),
        (Cmd::FilterLines, Tool::Filter),
    ],
    &[(Cmd::ZoomIn, Tool::ZoomIn), (Cmd::ZoomOut, Tool::ZoomOut)],
    &[
        (Cmd::Edit(C::Outdent), Tool::Outdent),
        (Cmd::Edit(C::Indent), Tool::Indent),
        (Cmd::Op(Op::ToggleLineComment), Tool::Comment),
    ],
    &[
        (Cmd::Edit(C::ToggleBookmark), Tool::Bookmark),
        (Cmd::Edit(C::PrevBookmark), Tool::PrevBookmark),
        (Cmd::Edit(C::NextBookmark), Tool::NextBookmark),
    ],
    &[
        (Cmd::Sidebar, Tool::Sidebar),
        (Cmd::WordWrap, Tool::WordWrap),
        (Cmd::Whitespace, Tool::Whitespace),
        (Cmd::IndentGuides, Tool::Guides),
        (Cmd::Minimap, Tool::Minimap),
        (Cmd::Follow, Tool::Follow),
    ],
    &[(Cmd::Split, Tool::Split), (Cmd::Compare, Tool::Compare)],
    &[(Cmd::Run, Tool::Run), (Cmd::Terminal, Tool::Terminal)],
    &[
        (Cmd::MacroRecord, Tool::Record),
        (Cmd::MacroPlay, Tool::PlayMacro),
    ],
];

/// Düğmelerin soldan uzaklıkları; sığmayanlar listede yoktur.
fn places(width: f32) -> Vec<f32> {
    let mut x = 0.0;
    let mut all = vec![];
    for (g, group) in GROUPS.iter().enumerate() {
        x += if g > 0 { GAP } else { 0.0 };
        for _ in *group {
            all.push(x);
            x += BUTTON;
        }
    }
    if x > width {
        // Taşanlar için sağda bir düğmelik yer kalır.
        all.retain(|x| x + 2.0 * BUTTON <= width);
    }
    all
}

impl App {
    pub(super) fn toolbar(&mut self, ui: &mut Ui) {
        let p = theme::of(ui);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), BUTTON), Sense::hover());
        let places = places(rect.width());
        let mut n = 0;
        for (g, group) in GROUPS.iter().enumerate() {
            for (i, (cmd, icon)) in group.iter().enumerate() {
                let Some(&x) = places.get(n) else { break };
                n += 1;
                let at = pos2(rect.left() + x, rect.top());
                if g > 0 && i == 0 {
                    let x = at.x - GAP / 2.0;
                    let y = rect.top() + 5.0..=rect.bottom() - 5.0;
                    ui.painter().vline(x, y, Stroke::new(1.0, p.border));
                }
                self.tool(ui, Rect::from_min_size(at, vec2(BUTTON, BUTTON)), *cmd, *icon);
            }
        }
        let hidden: Vec<_> = GROUPS.concat().split_off(n);
        if hidden.is_empty() {
            return;
        }
        let at = Rect::from_min_max(pos2(rect.right() - BUTTON, rect.top()), rect.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(at), |ui| {
            let r = icon_button(ui, Icon::More, self.t(T::MoreTools));
            Popup::menu(&r).style(theme::menu_style).show(|ui| {
                for (cmd, _) in hidden {
                    if let Some(d) = commands::find(cmd) {
                        self.menu_entry(ui, d, false);
                    }
                }
            });
        });
    }

    fn tool(&mut self, ui: &mut Ui, rect: Rect, cmd: Cmd, icon: Tool) {
        let Some(d) = commands::find(cmd) else { return };
        // Kaydedilecek bir şey yoksa disket sönük durur.
        let on = self.enabled(cmd)
            && match cmd {
                Cmd::Save => self.ws.active_doc().is_some_and(|d| d.is_dirty()),
                Cmd::SaveAll => self.ws.docs.values().any(|d| d.is_dirty()),
                _ => true,
            };
        let checked = self.checked(cmd);
        // Odak almaz: Tab sırasını uzatmaz, bütün komutlar menüde de vardır.
        let sense = if on { Sense::CLICK } else { Sense::HOVER };
        let r = ui.interact(rect, ui.scope_id().with(("tool", d.name as usize)), sense);
        let name = match d.shortcut_text() {
            s if s.is_empty() => self.t(d.name).to_owned(),
            s => format!("{} ({s})", self.t(d.name)),
        };
        r.widget_info(|| {
            if checked {
                WidgetInfo::selected(Role::Button, on, true, &name)
            } else {
                WidgetInfo::labeled(Role::Button, on, &name)
            }
        });
        let p = theme::of(ui);
        let back = rect.shrink(1.0);
        if on && r.hovered() {
            ui.painter().rect_filled(back, 4.0, p.pressed);
        } else if checked {
            ui.painter().rect_filled(back, 4.0, p.hover);
        }
        let color = match (on, checked) {
            (false, _) => p.weak.gamma_multiply(0.4),
            (true, true) => p.accent,
            (true, false) if r.hovered() => p.text,
            (true, false) => p.text.gamma_multiply(0.9),
        };
        paint(ui, icon, rect.center(), ICON, color);
        if r.clicked() {
            self.queue.push(cmd);
            self.focus_editor = true;
        }
        r.on_hover_text(name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_are_commands_and_overflow_leaves_room() {
        let all = GROUPS.concat();
        for (i, (cmd, icon)) in all.iter().enumerate() {
            assert!(commands::find(*cmd).is_some(), "{cmd:?}");
            assert!(!all[..i].iter().any(|(c, k)| c == cmd || k == icon), "{cmd:?}");
        }
        assert_eq!(places(2000.0).len(), all.len());
        for w in [0.0, 30.0, 60.0, 300.0, 500.0] {
            let p = places(w);
            assert!(p.len() < all.len());
            assert!(p.last().is_none_or(|x| x + 2.0 * BUTTON <= w));
        }
    }
}
