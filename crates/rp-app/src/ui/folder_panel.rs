//! Klasörde arama paneli.
use super::find_bar::select_all;
use super::widgets::{Icon, icon_button, paint, primary_button, row, text_in, toggle};
use crate::app::App;
use crate::files::DialogRequest;
use crate::folder_search::{MAX_HITS, Row};
use crate::i18n::{T, fill, number};
use crate::theme;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{FontId, Id, Key, Response, ScrollArea, TextEdit, Ui, pos2};
use std::path::{Path, PathBuf};

const ROW: f32 = 21.0;

impl App {
    pub(super) fn folder_panel(&mut self, ui: &mut Ui) {
        let p = theme::of(ui);
        let lang = self.lang;
        let t = |k| lang.t(k);
        let mut start = false;
        let enter = |ui: &Ui, r: &Response| r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        ui.horizontal(|ui| {
            let id = Id::unique("folder_pattern");
            let r = ui.add(
                TextEdit::singleline(&mut self.folder.query.pattern)
                    .id(id)
                    .desired_width(230.0)
                    .hint_text(t(T::FindInFolder)),
            );
            if std::mem::take(&mut self.folder.focus) {
                r.request_focus();
                select_all(ui, id, &self.folder.query.pattern);
            }
            start |= enter(ui, &r);
            let q = &mut self.folder.query;
            toggle(ui, &mut q.case_sensitive, "Aa", t(T::MatchCase));
            toggle(ui, &mut q.whole_word, "ab|", t(T::WholeWord));
            toggle(ui, &mut q.regex, ".*", t(T::Regex));
            let r = ui.add(
                TextEdit::singleline(&mut self.folder.root)
                    .id(Id::unique("folder_root"))
                    .desired_width((ui.available_width() - 330.0).clamp(80.0, 420.0))
                    .hint_text(t(T::Folder)),
            );
            start |= enter(ui, &r);
            if icon_button(ui, Icon::Folder, t(T::ChooseFolder)).clicked() {
                let dir = Some(PathBuf::from(&self.folder.root)).filter(|d| !d.as_os_str().is_empty());
                self.dialog_request = Some(DialogRequest::SearchFolder { dir });
            }
            let r = ui.add(
                TextEdit::singleline(&mut self.folder.globs)
                    .id(Id::unique("folder_globs"))
                    .desired_width(110.0)
                    .hint_text("*.rs;*.toml"),
            );
            start |= enter(ui, &r);
            if self.folder.running {
                if ui.button(t(T::Stop)).clicked() {
                    self.folder.stop();
                }
            } else {
                start |= primary_button(ui, t(T::Search)).clicked();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, Icon::Close, t(T::Close)).clicked() {
                    self.folder.stop();
                    self.folder.open = false;
                    self.focus_editor = true;
                }
            });
        });
        if start {
            let ignore = self.settings.search_respects_gitignore;
            self.folder.start(&self.jobs, ignore);
        }
        let (text, color) = self.folder_status(p);
        ui.colored_label(color, text);
        self.folder_results(ui, p);
    }

    fn folder_status(&self, p: &theme::Palette) -> (String, egui::Color32) {
        let f = &self.folder;
        if let Some(e) = &f.error {
            let e = e.text(self.lang);
            return (e.lines().last().unwrap_or_default().trim().to_owned(), p.error);
        }
        if !f.searched {
            return (String::new(), p.weak);
        }
        if f.truncated {
            return (fill(self.t(T::FolderTruncated), &[&number(MAX_HITS)]), p.warn);
        }
        let files = number(f.groups.len());
        let mut s = fill(self.t(T::FolderCount), &[&number(f.total), &files]);
        if f.running {
            s.push('…');
        }
        (s, p.weak)
    }

    fn folder_results(&mut self, ui: &mut Ui, p: &theme::Palette) {
        let (mut toggled, mut opened) = (None, None);
        ui.spacing_mut().item_spacing.y = 0.0;
        let area = ScrollArea::vertical()
            .id_salt("folder_results")
            .auto_shrink(false);
        area.show_rows(ui, ROW, self.folder.rows.len(), |ui, range| {
            for r in &self.folder.rows[range] {
                match *r {
                    Row::File(g) => {
                        let group = &self.folder.groups[g];
                        let (name, dir) = split(&group.path, Path::new(self.folder.root.trim()));
                        let (rect, resp) = row(ui, ROW, false, &name);
                        let y = rect.center().y;
                        let arrow = if group.collapsed { Icon::Right } else { Icon::Down };
                        paint(ui, arrow, pos2(rect.left() + 9.0, y), 13.0, p.weak);
                        let x = rect.left() + 20.0;
                        let w = text_in(ui, pos2(x, y), rect.width() * 0.5, &name, 13.0, p.text);
                        let info = format!("{}  {dir}", group.hits.len());
                        let left = x + w + 10.0;
                        text_in(ui, pos2(left, y), rect.right() - left, &info, 12.0, p.weak);
                        if resp.clicked() {
                            toggled = Some(g);
                        }
                    }
                    Row::Hit(g, h) => {
                        let hit = &self.folder.groups[g].hits[h];
                        let (rect, resp) = row(ui, ROW, false, &hit.text);
                        let line = number(hit.line + 1);
                        let at = pos2(rect.left() + 24.0, rect.center().y);
                        text_in(ui, at, 60.0, &line, 12.0, p.weak);
                        hit_text(ui, rect, hit, p);
                        if resp.clicked() {
                            opened = Some((g, h));
                        }
                    }
                }
            }
        });
        if let Some(g) = toggled {
            self.folder.groups[g].collapsed ^= true;
            self.folder.layout();
        }
        if let Some((g, h)) = opened {
            self.open_hit(g, h);
        }
    }
}

fn hit_text(ui: &Ui, rect: egui::Rect, hit: &rp_search::FolderHit, p: &theme::Palette) {
    let x = rect.left() + 88.0;
    let font = FontId::monospace(12.5);
    let plain = TextFormat::simple(font.clone(), p.text);
    let mut marked = TextFormat::simple(font, p.accent);
    marked.background = p.pressed;
    let mut job = LayoutJob {
        wrap: TextWrapping::truncate_at_width((rect.right() - x).max(0.0)),
        break_on_newline: false,
        ..Default::default()
    };
    let (a, b) = (hit.highlight.start, hit.highlight.end);
    match (hit.text.get(..a), hit.text.get(a..b), hit.text.get(b..)) {
        (Some(before), Some(mid), Some(after)) => {
            job.append(before.trim_start(), 0.0, plain.clone());
            job.append(mid, 0.0, marked);
            job.append(after, 0.0, plain);
        }
        _ => job.append(hit.text.trim_start(), 0.0, plain),
    }
    let g = ui.painter().layout_job(job);
    let at = pos2(x, rect.center().y - g.size().y / 2.0);
    ui.painter().galley(at, g, p.text);
}

/// Dosya adı ve arama köküne göreli klasörü.
fn split(path: &Path, root: &Path) -> (String, String) {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let dir = path.parent().unwrap_or(path);
    let dir = dir.strip_prefix(root).unwrap_or(dir);
    (name.into_owned(), dir.to_string_lossy().into_owned())
}
