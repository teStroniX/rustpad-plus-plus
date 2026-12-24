//! Kolay erişim listesi: açma, klasörleme, sürükleyerek taşıma.
use super::widgets::{Icon, icon_button, paint, row, text_in};
use crate::app::App;
use crate::commands::Cmd;
use crate::documents::path_key;
use crate::files::DialogRequest;
use crate::i18n::{T, fill};
use crate::prompts::Prompt;
use crate::quick::Place;
use crate::settings::SidebarView;
use crate::theme;
use egui::{Id, Key, Popup, Pos2, Rect, ScrollArea, Sense, Stroke, TextEdit, Ui, pos2, vec2};
use std::path::PathBuf;

const ROW: f32 = 22.0;

/// Listenin ekrandaki yeri ve satırların ait olduğu klasörler.
#[derive(Default)]
pub struct QuickArea {
    pub list: Option<Rect>,
    pub rows: Vec<(Rect, Option<u64>)>,
}

/// Satırda ya da menüde istenen iş; liste çizildikten sonra yapılır.
enum Act {
    Toggle(u64),
    Open(PathBuf),
    AddActive(Option<u64>),
    AddFiles(Option<u64>),
    NewFolder(Option<u64>),
    Rename(u64, String),
    EndRename { keep: bool },
    Remove(u64, String),
    Move(u64, Place),
    Seal(PathBuf),
    Terminal(PathBuf),
    Reveal(PathBuf),
}

/// Bırakılan dosyaların penceredeki yeri. egui bırakma sırasında imleci bildirmez.
#[cfg(windows)]
pub fn drop_position(ctx: &egui::Context) -> Option<Pos2> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: `p` çağrı boyunca geçerli, yazılabilir bir POINT'tir.
    if unsafe { GetCursorPos(&mut p) } == 0 {
        return None;
    }
    let inner = ctx.input(|i| i.viewport().inner_rect)?;
    let scale = ctx.pixels_per_point();
    Some(pos2(p.x as f32 / scale, p.y as f32 / scale) - inner.min.to_vec2())
}

#[cfg(not(windows))]
pub fn drop_position(_: &egui::Context) -> Option<Pos2> {
    None
}

impl App {
    /// Kolay erişim işinin sonucu: hata bildirilir, dosyaların durumu yenilenir.
    pub fn quick_done(&mut self, result: std::io::Result<()>) {
        if let Err(e) = result {
            self.toasts.error(fill(self.t(T::QuickFailed), &[&e.to_string()]));
        }
        self.quick.check(&self.jobs);
    }

    pub fn add_quick(&mut self, paths: &[PathBuf], folder: Option<u64>) {
        if paths.is_empty() {
            return;
        }
        self.settings.sidebar = true;
        self.settings.sidebar_view = SidebarView::Quick;
        let r = self.quick.add(paths, folder).map(drop);
        self.quick_done(r);
    }

    /// Kolay erişim listesine bırakılan dosyalar oraya eklenir, diğerleri açılır.
    pub fn drop_files(&mut self, paths: Vec<PathBuf>, at: Option<Pos2>) {
        let target = at
            .filter(|p| !self.settings_open && self.quick_area.list.is_some_and(|r| r.contains(*p)))
            .map(|p| {
                let mut rows = self.quick_area.rows.iter();
                rows.find(|(r, _)| r.contains(p)).and_then(|(_, f)| *f)
            });
        let (files, rest) = paths
            .into_iter()
            .partition::<Vec<_>, _>(|p| target.is_some() && p.is_file());
        self.add_quick(&files, target.flatten());
        for p in rest {
            self.open_target(p, None);
        }
    }

    fn add_menu(&self, ui: &mut Ui, folder: Option<u64>, act: &mut Option<Act>) {
        let active = self.active_path().is_some();
        if ui
            .add_enabled(active, egui::Button::new(self.t(T::QuickAddActive)))
            .clicked()
        {
            *act = Some(Act::AddActive(folder));
        }
        if ui.button(self.t(T::QuickAddFiles)).clicked() {
            *act = Some(Act::AddFiles(folder));
        }
        if ui.button(self.t(T::QuickNewFolder)).clicked() {
            *act = Some(Act::NewFolder(folder));
        }
    }

    pub(super) fn quick_add_button(&mut self, ui: &mut Ui) {
        let mut act = None;
        let r = icon_button(ui, Icon::Plus, self.t(T::QuickAdd));
        Popup::menu(&r).show(|ui| {
            theme::menu_style(ui.style_mut());
            ui.set_min_width(170.0);
            self.add_menu(ui, None, &mut act);
        });
        self.quick_act(act);
    }

    pub(super) fn quick_panel(&mut self, ui: &mut Ui) {
        let p = theme::of(ui);
        self.quick_area.list = Some(ui.available_rect_before_wrap());
        if self.quick.is_empty() {
            ui.add_space(10.0);
            ui.vertical_centered(|ui| {
                ui.weak(self.t(T::QuickHelp));
                ui.add_space(6.0);
                if ui.button(self.t(T::QuickAddFiles)).clicked() {
                    self.quick_act(Some(Act::AddFiles(None)));
                }
            });
            return;
        }
        let rows = self.quick.rows();
        let active = self.active_path().map(|p| path_key(&p));
        let mut rename = self.quick.rename.take();
        let mut act = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        let area = ScrollArea::vertical().id_salt("quick").auto_shrink(false);
        area.show_rows(ui, ROW, rows.len(), |ui, range| {
            for t in &rows[range] {
                let on = t.path.is_some() && t.path.as_deref().map(path_key) == active;
                let (rect, r) = row(ui, ROW, on, &t.name);
                let into = if t.path.is_none() { Some(t.id) } else { t.parent };
                self.quick_area.rows.push((rect, into));
                let mut x = rect.left() + 9.0 + t.depth as f32 * 14.0;
                let y = rect.center().y;
                let state = t.path.as_deref().map(|f| self.quick.state(f)).unwrap_or_default();
                let fade = if state.missing { 0.45 } else { 1.0 };
                if t.path.is_none() {
                    let arrow = if t.open { Icon::Down } else { Icon::Right };
                    paint(ui, arrow, pos2(x, y), 12.0, p.weak);
                }
                x += 15.0;
                let icon = match (&t.path, state.sealed) {
                    (None, _) => Icon::Folder,
                    (_, true) => Icon::Lock,
                    _ => Icon::File,
                };
                paint(ui, icon, pos2(x, y), 13.0, p.weak.gamma_multiply(fade));
                x += 12.0;
                if let Some((id, text)) = rename.as_mut().filter(|n| n.0 == t.id) {
                    let edit = Rect::from_min_max(pos2(x - 3.0, rect.top()), rect.max);
                    let field = TextEdit::singleline(text)
                        .id(Id::unique("quick_rename").with(*id))
                        .margin(vec2(3.0, 2.0));
                    let e = ui.put(edit, field);
                    if std::mem::take(&mut self.quick.focus) {
                        e.request_focus();
                        let mut s = TextEdit::load_state(ui.ctx(), e.id).unwrap_or_default();
                        let end = egui::text::CCursor::new(text.chars().count());
                        let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), end);
                        s.cursor.set_char_range(Some(all));
                        s.store(ui.ctx(), e.id);
                    } else if e.lost_focus() || !e.has_focus() {
                        let keep = !ui.input(|i| i.key_pressed(Key::Escape));
                        act = Some(Act::EndRename { keep });
                    }
                    continue;
                }
                let color = p.text.gamma_multiply(fade);
                let used = text_in(ui, pos2(x, y), rect.right() - x, &t.name, 13.0, color);
                if t.path.is_none() && t.open && t.empty {
                    let x = x + used + 8.0;
                    text_in(
                        ui,
                        pos2(x, y),
                        rect.right() - x,
                        self.t(T::QuickEmpty),
                        11.0,
                        p.weak,
                    );
                }
                let r = r.interact(Sense::click_and_drag());
                r.dnd_set_drag_payload(t.id);
                // Klasörün ortası içine, kenarları yanına bırakır.
                if let (Some(dragged), Some(at)) =
                    (r.dnd_hover_payload::<u64>(), ui.input(|i| i.pointer.hover_pos()))
                    && *dragged != t.id
                {
                    let part = (at.y - rect.top()) / rect.height();
                    let place = match (t.path.is_none(), part) {
                        (true, 0.25..=0.75) => Place::Into(t.id),
                        (_, ..0.5) => Place::Before(t.id),
                        // Açık klasörün altı, içinin başıdır.
                        (true, _) if t.open => Place::Into(t.id),
                        _ => Place::After(t.id),
                    };
                    let mark = Stroke::new(2.0, p.accent);
                    let line = |y: f32| {
                        ui.painter().hline(x - 18.0..=rect.right(), y, mark);
                    };
                    match place {
                        Place::Before(_) => line(rect.top() + 1.0),
                        Place::After(_) => line(rect.bottom() - 1.0),
                        _ => {
                            let kind = egui::StrokeKind::Inside;
                            ui.painter().rect_stroke(rect, 4.0, mark, kind);
                        }
                    }
                    if r.dnd_release_payload::<u64>().is_some() {
                        act = Some(Act::Move(*dragged, place));
                    }
                }
                r.context_menu(|ui| {
                    theme::menu_style(ui.style_mut());
                    ui.set_min_width(190.0);
                    if let Some(path) = &t.path {
                        let mut item = |ui: &mut Ui, on: bool, name: T, make: fn(PathBuf) -> Act| {
                            let b = egui::Button::new(self.t(name));
                            if ui.add_enabled(on, b).clicked() {
                                act = Some(make(path.clone()));
                            }
                        };
                        let here = !state.missing;
                        item(ui, here, T::Unlock, Act::Open);
                        let seal = if state.sealed { T::Decrypt } else { T::Encrypt };
                        item(ui, here, seal, Act::Seal);
                        ui.separator();
                        item(ui, true, T::TerminalHere, Act::Terminal);
                        item(ui, here, T::Reveal, Act::Reveal);
                        if ui.button(self.t(T::CopyPath)).clicked() {
                            ui.ctx().copy_text(path.to_string_lossy().into_owned());
                        }
                    } else {
                        self.add_menu(ui, Some(t.id), &mut act);
                        ui.separator();
                        if ui.button(self.t(T::QuickRename)).clicked() {
                            act = Some(Act::Rename(t.id, t.name.clone()));
                        }
                    }
                    ui.separator();
                    if ui.button(self.t(T::QuickRemove)).clicked() {
                        act = Some(Act::Remove(t.id, t.name.clone()));
                    }
                });
                if r.clicked() {
                    act = Some(match &t.path {
                        Some(f) => Act::Open(f.clone()),
                        None => Act::Toggle(t.id),
                    });
                }
                if let Some(f) = &t.path {
                    let tip = f.to_string_lossy();
                    r.on_hover_ui(|ui| {
                        ui.label(&*tip);
                        if state.missing {
                            ui.colored_label(p.error, self.t(T::QuickMissing));
                        }
                    });
                }
            }
            // Listenin altındaki boşluk sona taşır.
            let rest = ui.available_rect_before_wrap();
            if rest.height() > 0.0 {
                let r = ui.interact(rest, ui.scope_id().with("rest"), Sense::hover());
                if let Some(id) = r.dnd_release_payload::<u64>() {
                    act = Some(Act::Move(*id, Place::End));
                }
            }
        });
        // Düzenlenen satır görünmüyorsa da ad kaybolmaz.
        self.quick.rename = rename;
        self.quick_act(act);
    }

    fn quick_act(&mut self, act: Option<Act>) {
        let Some(act) = act else { return };
        let done = match act {
            Act::Open(path) => {
                self.open_path(path, None);
                return;
            }
            Act::AddActive(folder) => {
                let path = self.active_path();
                self.add_quick(path.as_slice(), folder);
                return;
            }
            Act::AddFiles(folder) => {
                let dir = self.active_path().and_then(|p| p.parent().map(Into::into));
                self.quick_dialog = Some(DialogRequest::Quick { dir, folder });
                return;
            }
            Act::Remove(id, name) if self.quick.is_filled(id) => {
                self.prompts.push_back(Prompt::RemoveFolder { id, name });
                return;
            }
            Act::Seal(path) => {
                self.toggle_seal(path);
                return;
            }
            Act::Terminal(path) => {
                if let Some(dir) = path.parent() {
                    self.start_terminal(self.settings.terminal, dir);
                }
                return;
            }
            Act::Reveal(path) => {
                if let Err(e) = crate::platform::reveal(&path) {
                    self.toasts.error(e.to_string());
                }
                return;
            }
            Act::Rename(id, name) => {
                self.quick.rename = Some((id, name));
                self.quick.focus = true;
                return;
            }
            Act::EndRename { keep: false } => {
                self.quick.rename = None;
                return;
            }
            Act::EndRename { keep: true } => self.quick.finish_rename(),
            Act::NewFolder(parent) => {
                let name = self.t(T::QuickNewFolder);
                self.quick.add_folder(name, parent)
            }
            Act::Toggle(id) => self.quick.toggle(id),
            Act::Remove(id, _) => self.quick.remove(id),
            Act::Move(id, place) => self.quick.relocate(id, place),
        };
        self.quick_done(done);
    }

    /// Kenar panelinin görünümleri arasında geçiş.
    pub(super) fn sidebar_tabs(&mut self, ui: &mut Ui) {
        // Panel dardaysa sekmeler alt satıra geçer.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 1.0;
            ui.spacing_mut().button_padding.x = 6.0;
            ui.add_space(2.0);
            let view = self.settings.sidebar_view;
            for (own, name, cmd) in [
                (SidebarView::Folder, T::FolderTab, Cmd::Sidebar),
                (SidebarView::Quick, T::QuickAccess, Cmd::QuickAccess),
                (SidebarView::Tabs, T::TabsTab, Cmd::OpenTabs),
                (SidebarView::Search, T::SearchTab, Cmd::FindInFolder),
                (SidebarView::Outline, T::OutlineTab, Cmd::Outline),
            ] {
                let on = view == own;
                if ui.selectable_label(on, self.t(name)).clicked() && !on {
                    self.queue.push(cmd);
                }
            }
            if view == SidebarView::Quick {
                self.quick_add_button(ui);
            }
            if view == SidebarView::Tabs && icon_button(ui, Icon::Plus, self.t(T::New)).clicked() {
                self.queue.push(Cmd::New);
            }
        });
    }
}
