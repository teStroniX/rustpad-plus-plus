//! Pencereyi kaplayan ayarlar sayfası. Değişiklikler anında uygulanır ve kaydedilir.
use super::widgets::{Icon, icon_button, row, switch, text_in};
use crate::app::App;
use crate::fonts;
use crate::i18n::{Lang, T, fill};
use crate::settings::{
    FormatIndent, FormatSettings, LanguagePref, NewEncoding, NewEol, Settings, SqlKeywords, ThemePref,
};
use crate::terminal::{self, StartIn, Terminal};
use crate::theme::{self, Palette};
use egui::text::LayoutJob;
use egui::{
    Align, CentralPanel, ComboBox, DragValue, FontId, Frame, Key, Layout, Margin, Panel, Popup, Rect,
    RichText, Role, ScrollArea, Sense, Slider, Stroke, TextEdit, TextStyle, Ui, UiBuilder, WidgetInfo, emath,
    pos2, vec2,
};
use rp_ops::{Op, OpContext, Syntax};
use rp_text::{Buffer, Eol};

const NAV: f32 = 210.0;
const CONTENT: f32 = 820.0;
const CONTROL: f32 = 250.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    General,
    Look,
    Editor,
    Files,
    Types,
    Format,
    Snippets,
    Keys,
    Run,
    Terminal,
}

impl Page {
    pub const ALL: [(Self, T); 10] = [
        (Self::General, T::PageGeneral),
        (Self::Look, T::PageLook),
        (Self::Editor, T::PageEditor),
        (Self::Files, T::PageFiles),
        (Self::Types, T::PageTypes),
        (Self::Format, T::PageFormat),
        (Self::Snippets, T::PageSnippets),
        (Self::Keys, T::PageKeys),
        (Self::Run, T::PageRun),
        (Self::Terminal, T::PageTerminal),
    ];
}

/// Sayfanın geçici durumu.
#[derive(Default)]
pub struct SettingsUi {
    pub page: Page,
    /// Yeni kısayolu beklenen komut.
    pub capture: Option<super::keys_page::Capture>,
    pub filter: String,
    /// Dosya türlerinin sistemdeki durumu.
    #[cfg(any(windows, target_os = "linux"))]
    pub(super) types: Option<super::types_page::Types>,
    fonts: Vec<&'static str>,
    terminals: Vec<(Terminal, &'static str)>,
    /// "Otomatik" seçiminin uygulama içinde ve ayrı pencerede açtığı.
    auto_terminal: [String; 2],
}

#[cfg(windows)]
impl SettingsUi {
    pub fn refresh_types(&mut self) {
        self.types = None;
    }
}

impl App {
    pub fn open_settings(&mut self, page: Page) {
        self.settings_open = true;
        if self.settings_ui.fonts.is_empty() {
            self.settings_ui.fonts = fonts::installed();
        }
        self.show_page(page);
    }

    fn show_page(&mut self, page: Page) {
        self.settings_ui.page = page;
        self.settings_ui.capture = None;
        self.run_rows = None;
        #[cfg(any(windows, target_os = "linux"))]
        {
            self.settings_ui.types = None;
        }
        if page == Page::Terminal {
            let path = crate::platform::search_path();
            self.settings_ui.terminals = terminal::installed(&path);
            self.settings_ui.auto_terminal = [true, false].map(|i| terminal::automatic(i, &path));
        }
        if page == Page::Run {
            self.open_run_commands();
        }
    }

    pub fn close_settings(&mut self) {
        if std::mem::take(&mut self.settings_open) {
            self.settings_ui.capture = None;
            self.settings_ui.filter.clear();
            self.run_rows = None;
            self.focus_editor = true;
        }
    }

    pub(super) fn settings_page(&mut self, ui: &mut Ui) {
        // Editör çizilmez; odak ona taşınmayı beklememeli.
        self.focus_editor = false;
        let p = theme::of(ui);
        let mut close = !self.has_modal()
            && self.settings_ui.capture.is_none()
            && !Popup::is_any_open(ui.ctx())
            && ui.input(|i| i.key_pressed(Key::Escape));
        let title = self.t(T::Settings).trim_end_matches('…');
        Panel::top("settings_head")
            .frame(Frame::new().fill(p.panel).inner_margin(Margin::symmetric(12, 9)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    close |= icon_button(ui, Icon::Left, self.t(T::SettingsBack)).clicked();
                    ui.label(RichText::new(title).size(17.0).strong());
                    ui.weak(self.t(T::SettingsEsc));
                });
            });
        Panel::left("settings_nav")
            .frame(Frame::new().fill(p.panel).inner_margin(Margin::symmetric(8, 10)))
            .resizable(false)
            .exact_size(NAV)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (page, name) in Page::ALL {
                    let on = page == self.settings_ui.page;
                    let (rect, r) = row(ui, 32.0, on, self.t(name));
                    if on {
                        let mark =
                            Rect::from_center_size(rect.left_center() + vec2(2.0, 0.0), vec2(3.0, 16.0));
                        ui.painter().rect_filled(mark, 1.5, p.accent);
                    }
                    let color = if on { p.text } else { p.weak };
                    let at = rect.left_center() + vec2(14.0, 0.0);
                    text_in(ui, at, rect.width() - 20.0, self.t(name), 14.0, color);
                    if r.clicked() && !on {
                        self.show_page(page);
                    }
                }
            });
        let page = self.settings_ui.page;
        CentralPanel::default()
            .frame(Frame::new().fill(p.base))
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt(("settings", page as usize))
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        let margin = Margin {
                            left: 28,
                            right: 28,
                            top: 20,
                            bottom: 28,
                        };
                        Frame::new().inner_margin(margin).show(ui, |ui| {
                            ui.set_width(ui.available_width().min(CONTENT));
                            let name = Page::ALL.iter().find(|x| x.0 == page).map_or("", |x| self.t(x.1));
                            ui.label(RichText::new(name).size(21.0).strong());
                            ui.add_space(8.0);
                            match page {
                                Page::General => self.general_page(ui, p),
                                Page::Look => self.look_page(ui, p),
                                Page::Editor => self.editor_page(ui, p),
                                Page::Files => self.files_page(ui, p),
                                Page::Types => self.types_page(ui, p),
                                Page::Format => self.format_page(ui, p),
                                Page::Snippets => self.snippets_page(ui, p),
                                Page::Keys => self.keys_page(ui, p),
                                Page::Run => self.run_page(ui),
                                Page::Terminal => self.terminal_page(ui, p),
                            }
                        });
                    });
            });
        if close {
            self.close_settings();
        }
    }

    fn terminal_page(&mut self, ui: &mut Ui, p: &Palette) {
        let lang = self.lang;
        let t = |k| lang.t(k);
        let s = &mut self.settings;
        let found = &self.settings_ui.terminals;
        card(ui, p, None, |ui| {
            let first = &self.settings_ui.auto_terminal[usize::from(!s.terminal_inside)];
            let auto = fill(t(T::TerminalAuto), &[first]);
            let mut all = vec![(Terminal::Auto, auto.as_str())];
            all.extend(found);
            // Seçilmiş ama artık kurulu olmayan terminal başka bir ad altında görünmesin.
            let lost = terminal::KNOWN.iter().find(|k| k.0 == s.terminal);
            let lost = lost.filter(|k| !found.contains(k));
            let label = lost.map(|k| fill(t(T::RunNotFound), &[k.1]));
            if let (Some(k), Some(l)) = (lost, &label) {
                all.push((k.0, l));
            }
            all.push((Terminal::Custom, t(T::TerminalCustom)));
            let inside = Some(T::TerminalInsideHint);
            check(ui, lang, T::TerminalInside, inside, &mut s.terminal_inside);
            choose(ui, lang, T::TerminalApp, None, &mut s.terminal, &all);
            if s.terminal == Terminal::Custom {
                let title = t(T::TerminalCustom);
                item(ui, title, t(T::TerminalCommandHint), 380.0, |ui| {
                    let edit = TextEdit::singleline(&mut s.terminal_command)
                        .font(TextStyle::Monospace)
                        .hint_text(t(T::TerminalExample));
                    ui.add_sized([ui.available_width(), 26.0], edit)
                        .widget_info(|| WidgetInfo::labeled(Role::TextInput, true, title));
                });
            }
            let starts = [
                (StartIn::File, t(T::StartFile)),
                (StartIn::Folder, t(T::StartFolder)),
            ];
            let hint = Some(T::TerminalStartHint);
            choose(ui, lang, T::TerminalStart, hint, &mut s.terminal_start, &starts);
        });
        reset(ui, lang, s, |s| {
            let d = Settings::default();
            s.terminal = d.terminal;
            s.terminal_command = d.terminal_command;
            s.terminal_inside = d.terminal_inside;
            s.terminal_start = d.terminal_start;
        });
    }

    fn general_page(&mut self, ui: &mut Ui, p: &Palette) {
        let lang = self.lang;
        let t = |k| lang.t(k);
        let s = &mut self.settings;
        card(ui, p, None, |ui| {
            let languages = [
                (LanguagePref::System, t(T::FollowSystem)),
                (LanguagePref::Turkish, "Türkçe"),
                (LanguagePref::English, "English"),
            ];
            choose(ui, lang, T::UiLanguage, None, &mut s.language, &languages);
            check(ui, lang, T::RestoreSession, None, &mut s.restore_session);
            check(
                ui,
                lang,
                T::RespectGitignore,
                None,
                &mut s.search_respects_gitignore,
            );
            let hint = Some(T::UpdateCheckHint);
            check(ui, lang, T::UpdateCheck, hint, &mut s.update_check);
        });
        let d = Settings::default();
        reset(ui, lang, s, |s| {
            s.language = d.language;
            s.restore_session = d.restore_session;
            s.search_respects_gitignore = d.search_respects_gitignore;
            s.update_check = d.update_check;
        });
    }

    fn look_page(&mut self, ui: &mut Ui, p: &Palette) {
        let lang = self.lang;
        let t = |k| lang.t(k);
        let themes = self.theme_names();
        let themes: Vec<(ThemePref, &str)> = themes.iter().map(|(p, n)| (*p, n.as_str())).collect();
        // Kurulu olmayan bir ad ayarda kalmış olabilir; varsayılan gibi gösterilir.
        let installed = self.settings_ui.fonts.iter().map(|f| ((*f).to_owned(), *f));
        let list: Vec<(String, &str)> = std::iter::once((String::new(), t(T::FontAuto)))
            .chain(installed)
            .collect();
        let s = &mut self.settings;
        card(ui, p, None, |ui| {
            choose(ui, lang, T::ThemeLabel, None, &mut s.theme, &themes);
        });
        card(ui, p, Some(t(T::EditorText)), |ui| {
            choose(
                ui,
                lang,
                T::FontFamily,
                Some(T::FontFamilyHint),
                &mut s.font,
                &list,
            );
            slide(
                ui,
                lang,
                T::FontSize,
                None,
                &mut s.font_size,
                Settings::FONT_RANGE,
                1.0,
            );
            let range = Settings::LINE_RANGE;
            slide(
                ui,
                lang,
                T::LineHeight,
                Some(T::LineHeightHint),
                &mut s.line_height,
                range,
                0.05,
            );
        });
        card(ui, p, Some(t(T::WindowParts)), |ui| {
            check(ui, lang, T::Toolbar, None, &mut s.toolbar);
            check(ui, lang, T::Sidebar, None, &mut s.sidebar);
            check(ui, lang, T::Minimap, None, &mut s.minimap);
            check(ui, lang, T::StatusBar, None, &mut s.status_bar);
        });
        let d = Settings::default();
        reset(ui, lang, s, |s| {
            s.theme = d.theme;
            s.font = d.font.clone();
            s.font_size = d.font_size;
            s.line_height = d.line_height;
            (s.toolbar, s.sidebar) = (d.toolbar, d.sidebar);
            (s.minimap, s.status_bar) = (d.minimap, d.status_bar);
        });
    }

    fn editor_page(&mut self, ui: &mut Ui, p: &Palette) {
        let lang = self.lang;
        let t = |k| lang.t(k);
        let s = &mut self.settings;
        card(ui, p, Some(t(T::Indentation)), |ui| {
            slide(
                ui,
                lang,
                T::TabWidth,
                None,
                &mut s.tab_width,
                Settings::TAB_RANGE,
                1.0,
            );
            check(ui, lang, T::InsertSpaces, None, &mut s.insert_spaces);
            check(
                ui,
                lang,
                T::AutoIndent,
                Some(T::AutoIndentHint),
                &mut s.auto_indent,
            );
        });
        card(ui, p, Some(t(T::Typing)), |ui| {
            check(
                ui,
                lang,
                T::Completion,
                Some(T::CompletionHint),
                &mut s.completion,
            );
            check(ui, lang, T::AutoClose, Some(T::AutoCloseHint), &mut s.auto_close);
            check(ui, lang, T::WordWrap, None, &mut s.word_wrap);
        });
        card(ui, p, Some(t(T::PageLook)), |ui| {
            check(ui, lang, T::LineNumbers, None, &mut s.line_numbers);
            check(ui, lang, T::HighlightLine, None, &mut s.highlight_line);
            check(
                ui,
                lang,
                T::IndentGuides,
                Some(T::IndentGuidesHint),
                &mut s.indent_guides,
            );
            check(ui, lang, T::Folding, Some(T::FoldingHint), &mut s.folding);
            check(ui, lang, T::GitMarks, Some(T::GitMarksHint), &mut s.git_marks);
            check(ui, lang, T::GitBlame, Some(T::GitBlameHint), &mut s.git_blame);
            check(ui, lang, T::Whitespace, None, &mut s.show_whitespace);
            slide(
                ui,
                lang,
                T::Ruler,
                Some(T::RulerHint),
                &mut s.ruler,
                Settings::RULER_RANGE,
                1.0,
            );
        });
        card(ui, p, Some(t(T::Caret)), |ui| {
            slide(
                ui,
                lang,
                T::CaretWidth,
                None,
                &mut s.caret_width,
                Settings::CARET_RANGE,
                1.0,
            );
            check(ui, lang, T::CaretBlink, None, &mut s.caret_blink);
        });
        let d = Settings::default();
        reset(ui, lang, s, |s| {
            (s.tab_width, s.insert_spaces, s.auto_indent) = (d.tab_width, d.insert_spaces, d.auto_indent);
            (s.auto_close, s.word_wrap, s.completion) = (d.auto_close, d.word_wrap, d.completion);
            (s.line_numbers, s.highlight_line) = (d.line_numbers, d.highlight_line);
            (s.show_whitespace, s.ruler) = (d.show_whitespace, d.ruler);
            (s.indent_guides, s.folding) = (d.indent_guides, d.folding);
            s.git_marks = d.git_marks;
            s.git_blame = d.git_blame;
            (s.caret_width, s.caret_blink) = (d.caret_width, d.caret_blink);
        });
    }

    fn files_page(&mut self, ui: &mut Ui, p: &Palette) {
        let lang = self.lang;
        let t = |k| lang.t(k);
        let s = &mut self.settings;
        card(ui, p, Some(t(T::OnSave)), |ui| {
            check(
                ui,
                lang,
                T::TrimOnSave,
                Some(T::TrimOnSaveHint),
                &mut s.trim_on_save,
            );
            check(ui, lang, T::FinalNewline, None, &mut s.final_newline);
            check(
                ui,
                lang,
                T::FormatOnSave,
                Some(T::FormatOnSaveHint),
                &mut s.format.on_save,
            );
        });
        card(ui, p, Some(t(T::NewFiles)), |ui| {
            let eols = [(NewEol::CrLf, "Windows (CRLF)"), (NewEol::Lf, "Unix (LF)")];
            choose(ui, lang, T::NewEol, None, &mut s.new_eol, &eols);
            let encodings = [
                (NewEncoding::Utf8, "UTF-8"),
                (NewEncoding::Utf8Bom, "UTF-8 BOM"),
                (NewEncoding::Utf16Le, "UTF-16 LE"),
                (NewEncoding::Windows1254, "Windows-1254"),
            ];
            choose(ui, lang, T::NewEncoding, None, &mut s.new_encoding, &encodings);
        });
        card(ui, p, Some(t(T::OtherPrograms)), |ui| {
            check(
                ui,
                lang,
                T::AutoReload,
                Some(T::AutoReloadHint),
                &mut s.auto_reload,
            );
        });
        let d = Settings::default();
        reset(ui, lang, s, |s| {
            (s.trim_on_save, s.final_newline) = (d.trim_on_save, d.final_newline);
            s.format.on_save = d.format.on_save;
            (s.new_eol, s.new_encoding, s.auto_reload) = (d.new_eol, d.new_encoding, d.auto_reload);
        });
    }

    fn format_page(&mut self, ui: &mut Ui, p: &Palette) {
        let lang = self.lang;
        let t = |k| lang.t(k);
        let s = &mut self.settings;
        card(ui, p, None, |ui| {
            let f = &mut s.format;
            check(
                ui,
                lang,
                T::FormatOnSave,
                Some(T::FormatOnSaveHint),
                &mut f.on_save,
            );
            if f.on_save {
                item(ui, t(T::FormatTypes), "", 470.0, |ui| {
                    let types = &mut f.types;
                    // Sağdan sola yerleşir.
                    for (on, name) in [
                        (&mut types.javascript, "JS / TS"),
                        (&mut types.sql, "SQL"),
                        (&mut types.css, "CSS"),
                        (&mut types.html, "HTML"),
                        (&mut types.xml, "XML"),
                        (&mut types.json, "JSON"),
                    ] {
                        ui.checkbox(on, name);
                    }
                });
            }
        });
        card(ui, p, Some(t(T::FormatAll)), |ui| {
            let f = &mut s.format;
            let indents = [
                (FormatIndent::Editor, t(T::FormatIndentEditor)),
                (FormatIndent::TwoSpaces, t(T::FormatIndentTwo)),
                (FormatIndent::FourSpaces, t(T::FormatIndentFour)),
                (FormatIndent::Tab, "TAB"),
            ];
            choose(ui, lang, T::Indentation, None, &mut f.indent, &indents);
            check(
                ui,
                lang,
                T::FormatBlank,
                Some(T::FormatBlankHint),
                &mut f.blank_lines,
            );
        });
        card(ui, p, Some("SQL"), |ui| {
            let f = &mut s.format;
            let cases = [
                (SqlKeywords::Keep, t(T::SqlKeep)),
                (SqlKeywords::Upper, "SELECT, FROM"),
                (SqlKeywords::Lower, "select, from"),
            ];
            choose(
                ui,
                lang,
                T::SqlKeywords,
                Some(T::SqlKeywordsHint),
                &mut f.sql_keywords,
                &cases,
            );
            check(ui, lang, T::SqlColumns, None, &mut f.sql_columns);
            check(ui, lang, T::SqlConditions, None, &mut f.sql_conditions);
            sample(ui, p, lang, s, Syntax::Sql);
        });
        card(ui, p, Some("JSON"), |ui| {
            check(
                ui,
                lang,
                T::JsonArrays,
                Some(T::JsonArraysHint),
                &mut s.format.json_short_arrays,
            );
            sample(ui, p, lang, s, Syntax::Json);
        });
        card(ui, p, Some("CSS"), |ui| {
            check(ui, lang, T::CssGap, None, &mut s.format.css_rule_gap);
            sample(ui, p, lang, s, Syntax::Css);
        });
        reset(ui, lang, s, |s| s.format = FormatSettings::default());
    }
}

/// Örnek metnin geçerli seçeneklerle biçimlenmiş hâli.
fn preview(s: &Settings, syntax: Syntax) -> String {
    let text = match syntax {
        Syntax::Json => r#"{"name":"Rustpad++","sizes":[12,14,16],"theme":{"dark":true,"tags":["a","b"]}}"#,
        Syntax::Css => "a:hover{color:#09f;margin:0 4px}\n\n\n.card{padding:8px;border:1px solid}",
        _ => {
            "select u.id, u.name, count(*) as total from users u join orders o on o.user_id=u.id\n\n\nwhere u.active=1 and o.total>100 group by u.id, u.name"
        }
    };
    let (tab_width, insert_spaces) = s.format.indent.of(s);
    let ctx = OpContext {
        tab_width,
        eol: Eol::Lf,
        line_comment: None,
        insert_spaces,
        syntax: Some(syntax),
        format: s.format.options(),
    };
    let mut b = Buffer::from_bytes(text.as_bytes().to_vec());
    if let Ok(c) = rp_ops::apply_whole(Op::Format, &b.snapshot(), &[], &ctx) {
        _ = b.edit(&c.edits, &[], &c.selections, false);
    }
    let out = b.snapshot();
    // Sekme, etiketlerde ayardan bağımsız genişlikte çizilir.
    String::from_utf8_lossy(&out.read(0..out.len())).replace('\t', &" ".repeat(s.tab_width))
}

/// Kartın sonunda, üstündeki seçeneklerin sonucunu gösterir.
fn sample(ui: &mut Ui, p: &Palette, lang: Lang, s: &Settings, syntax: Syntax) {
    let x = ui.available_rect_before_wrap().x_range();
    ui.painter()
        .hline(x, ui.cursor().top(), Stroke::new(1.0, p.border));
    ui.add_space(9.0);
    ui.label(RichText::new(lang.t(T::Preview)).size(12.0).color(p.weak));
    ui.add_space(4.0);
    ui.label(RichText::new(preview(s, syntax)).monospace().color(p.text));
    ui.add_space(10.0);
}

/// Başlıklı ayar kümesi.
pub(super) fn card(ui: &mut Ui, p: &Palette, title: Option<&str>, add: impl FnOnce(&mut Ui)) {
    ui.add_space(10.0);
    if let Some(t) = title {
        ui.label(RichText::new(t).size(13.0).color(p.weak));
        ui.add_space(2.0);
    }
    Frame::new()
        .fill(p.panel)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(8.0)
        .inner_margin(Margin::symmetric(16, 3))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            add(ui);
        });
}

/// Solda adı ve açıklaması, sağda denetimi olan satır.
pub(super) fn item(ui: &mut Ui, title: &str, hint: &str, control: f32, add: impl FnOnce(&mut Ui)) {
    let p = theme::of(ui);
    let width = ui.available_width();
    let text = (width - control - 16.0).max(110.0);
    let galley = |s: &str, size, color| {
        let job = LayoutJob::simple(s.to_owned(), FontId::proportional(size), color, text);
        ui.painter().layout_job(job)
    };
    let title = galley(title, 14.0, p.text);
    let hint = (!hint.is_empty()).then(|| galley(hint, 12.0, p.weak));
    let tall = title.size().y + hint.as_ref().map_or(0.0, |h| h.size().y + 2.0);
    let first = ui.cursor().top() <= ui.max_rect().top() + 0.5;
    let (rect, _) = ui.allocate_exact_size(vec2(width, tall.max(24.0) + 17.0), Sense::hover());
    let mut at = pos2(rect.left(), rect.center().y - tall / 2.0);
    let g = ui.painter();
    if !first {
        g.hline(rect.x_range(), rect.top(), Stroke::new(1.0, p.border));
    }
    let below = title.size().y + 2.0;
    g.galley(at, title, p.text);
    if let Some(h) = hint {
        at.y += below;
        g.galley(at, h, p.weak);
    }
    let right = Rect::from_min_max(
        pos2(rect.right() - control.min(width - 110.0), rect.top()),
        rect.max,
    );
    let layout = Layout::right_to_left(Align::Center);
    let mut child = ui.new_child(UiBuilder::new().max_rect(right).layout(layout));
    add(&mut child);
}

pub(super) fn check(ui: &mut Ui, lang: Lang, title: T, hint: Option<T>, on: &mut bool) {
    let title = lang.t(title);
    item(ui, title, hint.map_or("", |h| lang.t(h)), 60.0, |ui| {
        switch(ui, on, title);
    });
}

fn choose<V: PartialEq + Clone>(
    ui: &mut Ui,
    lang: Lang,
    title: T,
    hint: Option<T>,
    value: &mut V,
    options: &[(V, &str)],
) {
    let title = lang.t(title);
    item(ui, title, hint.map_or("", |h| lang.t(h)), CONTROL, |ui| {
        let current = options.iter().find(|o| o.0 == *value).or(options.first());
        let current = current.map_or("", |o| o.1);
        let combo = ComboBox::from_id_salt(title)
            .width(210.0)
            .height(420.0)
            .selected_text(current);
        let r = combo.show_ui(ui, |ui| {
            for (v, label) in options {
                ui.selectable_value(value, v.clone(), *label);
            }
        });
        let name = format!("{title}: {current}");
        r.response
            .widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, &name));
    });
}

fn slide<N: emath::Numeric>(
    ui: &mut Ui,
    lang: Lang,
    title: T,
    hint: Option<T>,
    value: &mut N,
    range: std::ops::RangeInclusive<N>,
    step: f64,
) {
    let title = lang.t(title);
    item(ui, title, hint.map_or("", |h| lang.t(h)), CONTROL, |ui| {
        ui.spacing_mut().slider_width = 150.0;
        // Sağdan sola: sayı, kaydırıcı.
        let number = DragValue::new(value)
            .range(range.clone())
            .speed(step)
            .max_decimals(2);
        ui.add_sized([54.0, 24.0], number)
            .widget_info(|| WidgetInfo::labeled(Role::SpinButton, true, title));
        let slider = Slider::new(value, range).step_by(step).show_value(false);
        let r = ui.add(slider);
        let now = value.to_f64();
        r.widget_info(|| WidgetInfo::slider(true, now, title));
    });
}

/// Sayfadaki ayarları varsayılana döndüren düğme; değişen bir şey yoksa sönüktür.
fn reset(ui: &mut Ui, lang: Lang, s: &mut Settings, apply: impl Fn(&mut Settings)) {
    let mut to = s.clone();
    apply(&mut to);
    ui.add_space(14.0);
    let button = egui::Button::new(lang.t(T::ResetPage));
    if ui.add_enabled(to != *s, button).clicked() {
        *s = to;
    }
}
