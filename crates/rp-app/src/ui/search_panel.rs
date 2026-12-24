//! Kenar panelinde klasörde arama ve değiştirme.
use super::find_bar::select_all;
use super::widgets::{Icon, icon_at, icon_button, paint, row, text_in, toggle};
use crate::app::App;
use crate::files::DialogRequest;
use crate::folder_replace::What;
use crate::folder_search::{Group, MAX_HITS, Row};
use crate::i18n::{T, fill, number};
use crate::theme::{self, Theme};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align, FontId, Id, Key, Layout, Modifiers, Rect, Response, ScrollArea, Sense, Stroke, TextEdit, Ui, pos2,
    vec2,
};
use rp_search::FolderHit;

const ROW: f32 = 22.0;
/// Eşleşmeden önce gösterilen en çok karakter.
const LEAD: usize = 26;

/// Listede tıklananlar; çizim bitince uygulanır.
#[derive(Clone, Copy)]
enum Act {
    Toggle(usize),
    Open(usize, usize),
    Dismiss(Row),
    Replace(What),
}

fn input_id() -> Id {
    Id::unique("folder_pattern")
}

impl App {
    pub(super) fn search_panel(&mut self, ui: &mut Ui) {
        let p = theme::of(ui);
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing = vec2(3.0, 4.0);
        let mut start = self.search_inputs(ui);
        if self.folder.show_filters {
            start |= self.search_filters(ui);
        }
        if start {
            self.folder.remember();
            self.start_folder_search();
        }
        self.search_status(ui, p);
        if self.search_root().is_none() && !self.folder.open_only {
            ui.vertical_centered(|ui| {
                ui.weak(self.t(T::NoFolder));
                if ui.button(self.t(T::OpenFolder)).clicked() {
                    self.queue.push(crate::commands::Cmd::OpenFolder);
                }
            });
            return;
        }
        self.search_results(ui);
    }

    /// Aranacak ve yeni metin. Enter'a basıldıysa `true`.
    fn search_inputs(&mut self, ui: &mut Ui) -> bool {
        let lang = self.lang;
        let t = |k| lang.t(k);
        let id = input_id();
        let mut start = false;
        if ui.memory(|m| m.has_focus(id)) {
            for (key, back) in [(Key::ArrowUp, true), (Key::ArrowDown, false)] {
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, key)) && self.folder.recall(back) {
                    select_all(ui, id, &self.folder.query.pattern);
                }
            }
        }
        ui.horizontal(|ui| {
            let f = &mut self.folder;
            let arrow = if f.show_replace { Icon::Down } else { Icon::Right };
            if small_button(ui, arrow, t(T::ToggleReplace)).clicked() {
                f.show_replace ^= true;
            }
            let r = field(ui, id, &mut f.query.pattern, 87.0, t(T::Search));
            if std::mem::take(&mut f.focus) {
                r.request_focus();
                select_all(ui, id, &f.query.pattern);
            }
            let mut changed = r.changed();
            let q = &mut f.query;
            changed |= toggle(ui, &mut q.case_sensitive, "Aa", t(T::MatchCase)).changed();
            changed |= toggle(ui, &mut q.whole_word, "ab|", t(T::WholeWord)).changed();
            changed |= toggle(ui, &mut q.regex, ".*", t(T::Regex)).changed();
            if changed {
                f.typed();
            }
            if entered(ui, &r) {
                r.request_focus();
                start = true;
            }
        });
        if self.folder.show_replace {
            ui.horizontal(|ui| {
                ui.add_space(23.0);
                let can = self.can_replace_in_folder();
                let f = &mut self.folder;
                let r = field(
                    ui,
                    Id::unique("folder_replace"),
                    &mut f.replacement.text,
                    58.0,
                    t(T::ReplaceWith),
                );
                toggle(ui, &mut f.replacement.preserve_case, "AB", t(T::PreserveCase));
                let all = ui.add_enabled_ui(can, |ui| icon_button(ui, Icon::Replace, t(T::ReplaceAll)));
                if all.inner.clicked() || (can && entered(ui, &r)) {
                    self.ask_folder_replace();
                }
            });
        }
        start
    }

    fn search_filters(&mut self, ui: &mut Ui) -> bool {
        let lang = self.lang;
        let t = |k| lang.t(k);
        let mut start = false;
        ui.horizontal(|ui| {
            ui.add_space(23.0);
            let root = self.search_root();
            let name = root.as_ref().map(|r| {
                let name = r.file_name().unwrap_or(r.as_os_str());
                name.to_string_lossy().into_owned()
            });
            let w = (ui.available_width() - 54.0).max(20.0);
            let (rect, r) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
            let p = theme::of(ui);
            let text = name.unwrap_or_else(|| t(T::NoFolder).to_owned());
            text_in(ui, rect.left_center(), w, &text, 12.5, p.weak);
            if let Some(root) = &root {
                r.on_hover_text(root.to_string_lossy());
            }
            if icon_button(ui, Icon::Folder, t(T::ChooseFolder)).clicked() {
                self.dialog_request = Some(DialogRequest::SearchFolder { dir: root });
            }
            // Seçilen klasörden açık klasöre dönüş.
            if self.folder.root.is_some() && icon_button(ui, Icon::Close, t(T::SearchOpenFolder)).clicked() {
                self.folder.root = None;
                self.folder.typed();
            }
        });
        let f = &mut self.folder;
        for (id, text, hint) in [
            ("folder_include", &mut f.include, T::SearchInclude),
            ("folder_exclude", &mut f.exclude, T::SearchExclude),
        ] {
            let mut changed = false;
            ui.horizontal(|ui| {
                ui.add_space(23.0);
                let r = field(ui, Id::unique(id), text, 0.0, t(hint));
                changed = r.changed();
                start |= entered(ui, &r);
                r.on_hover_text(t(T::SearchGlobHelp));
            });
            if changed {
                f.due = Some(std::time::Instant::now() + std::time::Duration::from_millis(400));
            }
        }
        let ignore = &mut self.settings.search_respects_gitignore;
        let mut changed = false;
        for (on, name) in [
            (&mut f.open_only, T::SearchOpenOnly),
            (ignore, T::SearchGitignore),
        ] {
            ui.horizontal(|ui| {
                ui.add_space(23.0);
                changed |= ui.checkbox(on, t(name)).changed();
            });
        }
        if changed {
            f.typed();
        }
        start
    }

    fn search_status(&mut self, ui: &mut Ui, p: &theme::Palette) {
        let lang = self.lang;
        let t = |k| lang.t(k);
        ui.horizontal(|ui| {
            ui.add_space(5.0);
            let (text, color) = self.folder_status(p);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let f = &mut self.folder;
                if toggle(ui, &mut f.show_filters, "…", t(T::SearchFilters)).changed() && f.show_filters {
                    ui.memory_mut(|m| m.request_focus(Id::unique("folder_include")));
                }
                if f.searched {
                    if icon_button(ui, Icon::Collapse, t(T::CollapseAll)).clicked() {
                        f.toggle_all();
                    }
                    if icon_button(ui, Icon::Close, t(T::ClearResults)).clicked() {
                        f.query.pattern.clear();
                        f.clear();
                        f.focus = true;
                    }
                    if f.running {
                        if icon_button(ui, Icon::Stop, t(T::Stop)).clicked() {
                            f.stop();
                        }
                    } else if icon_button(ui, Icon::Refresh, t(T::Refresh)).clicked() {
                        f.due = Some(std::time::Instant::now());
                    }
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let text = egui::RichText::new(text).color(color).size(12.5);
                    ui.add(egui::Label::new(text).truncate());
                });
            });
        });
        if self.folder.undo.is_some() && !self.folder.replacing {
            ui.horizontal(|ui| {
                ui.add_space(5.0);
                if ui.button(t(T::FolderUndo)).clicked() {
                    self.undo_replace = true;
                }
            });
        }
    }

    fn folder_status(&self, p: &theme::Palette) -> (String, egui::Color32) {
        let f = &self.folder;
        if let Some(e) = &f.error {
            return (e.text(self.lang), p.error);
        }
        if f.replacing {
            return (self.t(T::Replacing).to_owned(), p.weak);
        }
        if !f.searched {
            return (String::new(), p.weak);
        }
        if f.truncated {
            return (fill(self.t(T::FolderTruncated), &[&number(MAX_HITS)]), p.warn);
        }
        if f.total == 0 && !f.running {
            return (self.t(T::NoMatches).to_owned(), p.weak);
        }
        let mut s = fill(self.t(T::FolderCount), &[&number(f.total), &number(f.files)]);
        if f.running {
            s.push('…');
        }
        (s, p.weak)
    }

    fn search_results(&mut self, ui: &mut Ui) {
        let mut act = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut area = ScrollArea::vertical()
            .id_salt("folder_results")
            .auto_shrink(false);
        if std::mem::take(&mut self.folder.reveal) {
            let f = &self.folder;
            let at = f.rows.iter().position(|r| self.is_current(*r));
            if let Some(i) = at {
                // Satır listenin ortasına gelsin.
                area = area.vertical_scroll_offset((i as f32 * ROW - ui.available_height() / 2.0).max(0.0));
            }
        }
        area.show_rows(ui, ROW, self.folder.rows.len(), |ui, range| {
            for r in &self.folder.rows[range] {
                let done = match *r {
                    Row::File(g) => self.file_row(ui, g),
                    Row::Hit(g, h) => self.hit_row(ui, g, h),
                };
                act = done.or(act);
            }
        });
        match act {
            Some(Act::Toggle(g)) => {
                self.folder.groups[g].collapsed ^= true;
                self.folder.layout();
            }
            Some(Act::Open(g, h)) => {
                self.folder.remember();
                self.open_hit(g, h);
            }
            Some(Act::Dismiss(r)) => self.folder.dismiss(r),
            Some(Act::Replace(w)) => self.replace_in_folder(w),
            None => {}
        }
    }

    fn is_current(&self, r: Row) -> bool {
        let (Row::Hit(g, h), Some((key, start))) = (r, &self.folder.current) else {
            return false;
        };
        let g = &self.folder.groups[g];
        g.key == *key && g.hits[h].hit.range.start == *start
    }

    /// Satırın sağındaki düğmeler; yazıya kalan sağ sınırı da verir.
    fn row_buttons(&self, ui: &Ui, rect: Rect, r: &Response, at: Row) -> (Option<Act>, f32) {
        let (what, replace) = match at {
            Row::File(g) => (What::File(g), T::ReplaceInFile),
            Row::Hit(g, h) => (What::Hit(g, h), T::ReplaceThis),
        };
        let list = [
            Some((Icon::Close, T::Dismiss, Act::Dismiss(at))),
            (self.folder.show_replace && self.can_replace_in_folder()).then_some((
                Icon::Replace,
                replace,
                Act::Replace(what),
            )),
        ];
        // Düğmenin üstündeyken satırın kendisi üstünde sayılmaz.
        let over = ui.rect_contains_pointer(rect);
        if !over {
            return (None, rect.right() - 4.0);
        }
        let mut right = rect.right() - 2.0;
        let mut act = None;
        for (icon, name, a) in list.into_iter().flatten() {
            let b = Rect::from_min_size(pos2(right - 20.0, rect.top() + 1.0), vec2(20.0, 20.0));
            let b_r = ui.interact(b, r.id.with(name as u32), Sense::click());
            icon_at(ui, b, &b_r, icon, self.t(name));
            if b_r.on_hover_text(self.t(name)).clicked() {
                act = Some(a);
            }
            right -= 21.0;
        }
        (act, right - 2.0)
    }

    fn row_menu(&self, r: &Response, at: Row) -> Option<Act> {
        let mut act = None;
        r.context_menu(|ui| {
            theme::menu_style(ui.style_mut());
            ui.set_min_width(190.0);
            let (Row::File(g) | Row::Hit(g, _)) = at;
            let g = &self.folder.groups[g];
            if self.folder.show_replace && self.can_replace_in_folder() {
                let (name, what) = match at {
                    Row::File(g) => (T::ReplaceInFile, What::File(g)),
                    Row::Hit(g, h) => (T::ReplaceThis, What::Hit(g, h)),
                };
                if ui.button(self.t(name)).clicked() {
                    act = Some(Act::Replace(what));
                }
            }
            if ui.button(self.t(T::Dismiss)).clicked() {
                act = Some(Act::Dismiss(at));
            }
            ui.separator();
            if let Row::Hit(_, h) = at
                && ui.button(self.t(T::Copy)).clicked()
            {
                ui.ctx().copy_text(g.hits[h].hit.text.trim().to_owned());
            }
            if ui.button(self.t(T::CopyPath)).clicked() {
                ui.ctx().copy_text(g.path.to_string_lossy().into_owned());
            }
        });
        act
    }

    fn file_row(&self, ui: &mut Ui, g: usize) -> Option<Act> {
        let p = theme::of(ui);
        let Group {
            name,
            dir,
            live,
            collapsed,
            path,
            ..
        } = &self.folder.groups[g];
        let (rect, r) = row(ui, ROW, false, name);
        let (act, right) = self.row_buttons(ui, rect, &r, Row::File(g));
        let y = rect.center().y;
        let arrow = if *collapsed { Icon::Right } else { Icon::Down };
        paint(ui, arrow, pos2(rect.left() + 9.0, y), 12.0, p.weak);
        let count = number(*live);
        let font = FontId::proportional(11.5);
        let count = ui.painter().layout_no_wrap(count, font, p.weak);
        let badge = Rect::from_center_size(
            pos2(right - count.size().x / 2.0 - 5.0, y),
            vec2(count.size().x + 10.0, 16.0),
        );
        ui.painter().rect_filled(badge, 8.0, p.pressed);
        ui.painter()
            .galley(badge.center() - count.size() / 2.0, count, p.weak);
        let x = rect.left() + 20.0;
        let end = badge.left() - 6.0;
        let used = text_in(ui, pos2(x, y), end - x, name, 13.0, p.text);
        let x = x + used + 8.0;
        text_in(ui, pos2(x, y), end - x, dir, 11.5, p.weak);
        let menu = self.row_menu(&r, Row::File(g));
        let clicked = r.on_hover_text(path.to_string_lossy()).clicked();
        act.or(menu).or(clicked.then_some(Act::Toggle(g)))
    }

    fn hit_row(&self, ui: &mut Ui, g: usize, h: usize) -> Option<Act> {
        let t = theme::current(ui);
        let hit = &self.folder.groups[g].hits[h].hit;
        let at = Row::Hit(g, h);
        let (rect, r) = row(ui, ROW, self.is_current(at), &hit.text);
        let (act, mut right) = self.row_buttons(ui, rect, &r, at);
        let y = rect.center().y;
        let line = number(hit.line + 1);
        if rect.width() > 330.0 {
            let font = FontId::proportional(11.5);
            let g = ui.painter().layout_no_wrap(line.clone(), font, t.palette.weak);
            right -= g.size().x + 4.0;
            ui.painter()
                .galley(pos2(right, y - g.size().y / 2.0), g, t.palette.weak);
            right -= 6.0;
        }
        let new = self.folder.show_replace.then(|| self.new_text(hit)).flatten();
        let x = rect.left() + 22.0;
        let job = hit_job(hit, new.as_deref(), t, right - x);
        let galley = ui.painter().layout_job(job);
        let at_pos = pos2(x, y - galley.size().y / 2.0);
        ui.painter().galley(at_pos, galley, t.palette.text);
        let menu = self.row_menu(&r, at);
        let clicked = r.on_hover_text(format!("{line}: {}", hit.text.trim())).clicked();
        act.or(menu).or(clicked.then_some(Act::Open(g, h)))
    }

    /// Eşleşmenin yerine geçecek metin.
    fn new_text(&self, hit: &FolderHit) -> Option<String> {
        let f = &self.folder;
        // Satırı aşan eşleşmenin yalnızca başı biliniyor; gruplar hesaplanamaz.
        if hit.highlight.len() != hit.range.len() && f.query.regex {
            return Some("…".into());
        }
        let m = f.matcher.as_ref()?;
        let new = m.preview(&hit.text, hit.highlight.clone(), &f.replacement);
        Some(new.replace(['\n', '\r', '\t'], " "))
    }
}

/// Kalan genişliği dolduran tek satırlık kutu; sağında `rest` kadar yer bırakır.
fn field(ui: &mut Ui, id: Id, text: &mut String, rest: f32, hint: &str) -> Response {
    let w = (ui.available_width() - rest - 10.0).max(40.0);
    let r = ui.add(TextEdit::singleline(text).id(id).desired_width(w).hint_text(hint));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, hint));
    r
}

fn entered(ui: &Ui, r: &Response) -> bool {
    r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

fn small_button(ui: &mut Ui, icon: Icon, name: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(17.0, 24.0), Sense::click());
    icon_at(ui, rect, &r, icon, name);
    r.on_hover_text(name)
}

/// Eşleşmeden önceki metnin gösterilecek kısmı.
fn lead(before: &str, max: usize) -> String {
    let s = before.trim_start();
    let n = s.chars().count();
    if n <= max {
        return s.to_owned();
    }
    let cut: String = s.chars().skip(n - max).collect();
    // Sözcüğün ortasından başlamasın.
    let word = cut.find(char::is_whitespace).map_or(cut.as_str(), |i| &cut[i..]);
    let word = word.trim_start();
    format!("…{}", if word.is_empty() { &cut } else { word })
}

fn hit_job(hit: &FolderHit, new: Option<&str>, t: &Theme, width: f32) -> LayoutJob {
    let p = &t.palette;
    let font = FontId::monospace(12.5);
    let plain = TextFormat::simple(font.clone(), p.text);
    let mut job = LayoutJob {
        wrap: TextWrapping::truncate_at_width(width.max(0.0)),
        break_on_newline: false,
        ..Default::default()
    };
    let (a, b) = (hit.highlight.start, hit.highlight.end);
    let (Some(before), Some(mid), Some(after)) = (hit.text.get(..a), hit.text.get(a..b), hit.text.get(b..))
    else {
        job.append(hit.text.trim_start(), 0.0, plain);
        return job;
    };
    // Dar panelde eşleşmeye yer kalsın.
    let max = ((width / 7.0 / 3.0) as usize).clamp(6, LEAD);
    job.append(&lead(before, max), 0.0, plain.clone());
    let mut marked = TextFormat::simple(font.clone(), p.accent);
    marked.background = p.pressed;
    match new {
        None => job.append(mid, 0.0, marked),
        Some(new) => {
            let mut old = TextFormat::simple(font.clone(), p.text);
            old.background = t.editor.diff.removed;
            old.strikethrough = Stroke::new(1.0, p.weak);
            job.append(mid, 0.0, old);
            let mut add = TextFormat::simple(font, p.text);
            add.background = t.editor.diff.added;
            job.append(new, 0.0, add);
        }
    }
    job.append(after, 0.0, plain);
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_before_a_match_is_cut_at_a_word() {
        assert_eq!(lead("    let x = ", LEAD), "let x = ");
        assert_eq!(
            lead("bir uzun satırın sonuna yakın bir yerde ", LEAD),
            "…sonuna yakın bir yerde "
        );
        assert_eq!(lead(&"ş".repeat(40), LEAD), format!("…{}", "ş".repeat(LEAD)));
    }
}
