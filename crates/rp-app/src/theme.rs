//! Tema seçimi, kendi koyu/açık temamız ve egui biçemi.
use crate::settings::ThemePref;
use crate::themes;
use egui::{Color32, CornerRadius, FontId, Margin, Shadow, Stroke, Style, TextStyle, Visuals, vec2};
use rp_editor::{DiffColors, EditorTheme};
use rp_syntax::TokenKind;
use std::sync::LazyLock;

pub struct Palette {
    /// Editör zemini; etkin sekmeyle aynı.
    pub base: Color32,
    /// Menü, durum çubuğu, kenar paneli.
    pub panel: Color32,
    /// Açılır pencere ve düğme zemini.
    pub raised: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub border: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub selection: Color32,
    pub error: Color32,
    pub warn: Color32,
}

pub const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

const DARK: Palette = Palette {
    base: rgb(0x1c1e24),
    panel: rgb(0x16181d),
    raised: rgb(0x23262e),
    hover: rgb(0x2b2f39),
    pressed: rgb(0x343946),
    border: rgb(0x2c2f38),
    text: rgb(0xd9dce3),
    weak: rgb(0x949aa8),
    accent: rgb(0xe8935f),
    on_accent: rgb(0x1c1206),
    selection: rgb(0x34455f),
    error: rgb(0xf07f7f),
    warn: rgb(0xe5bd6b),
};

const LIGHT: Palette = Palette {
    base: rgb(0xffffff),
    panel: rgb(0xf3f4f6),
    raised: rgb(0xffffff),
    hover: rgb(0xe6e8ec),
    pressed: rgb(0xd9dce2),
    border: rgb(0xdcdfe5),
    text: rgb(0x23262d),
    weak: rgb(0x5f6675),
    accent: rgb(0xb04e1c),
    on_accent: rgb(0xffffff),
    selection: rgb(0xcddff8),
    error: rgb(0xb3261e),
    warn: rgb(0x8a5a00),
};

pub struct Theme {
    pub pref: ThemePref,
    /// Kendi temalarımızda boş; adı dile göre değişir.
    pub name: &'static str,
    pub dark: bool,
    pub palette: Palette,
    pub editor: EditorTheme,
}

/// Önce kendi koyu ve açık temamız, sonra hazır temalar.
static THEMES: LazyLock<Vec<Theme>> = LazyLock::new(|| {
    let own = |pref, dark, palette| Theme {
        pref,
        name: "",
        dark,
        editor: own_editor(&palette, dark),
        palette,
    };
    let own = [
        own(ThemePref::Dark, true, DARK),
        own(ThemePref::Light, false, LIGHT),
    ];
    own.into_iter().chain(themes::all()).collect()
});

pub fn all() -> &'static [Theme] {
    &THEMES
}

/// Bir pencerenin koyu ve açık durumda kullandığı temalar.
type Pair = [&'static Theme; 2];

fn pair(pref: ThemePref) -> Pair {
    let mut pair = [&THEMES[0], &THEMES[1]];
    if let Some(t) = THEMES.iter().find(|t| t.pref == pref) {
        pair[usize::from(!t.dark)] = t;
    }
    pair
}

/// Bu `Ui`'nin teması.
pub fn current(ui: &egui::Ui) -> &'static Theme {
    let set = ui.ctx().data(|d| d.get_temp::<Pair>(egui::Id::NULL));
    set.unwrap_or_else(|| pair(ThemePref::System))[usize::from(!ui.visuals().dark_mode)]
}

/// Bu `Ui`'nin temasına ait palet.
pub fn of(ui: &egui::Ui) -> &'static Palette {
    &current(ui).palette
}

pub fn install(ctx: &egui::Context, pref: ThemePref) {
    apply(ctx, pref);
    // Yakınlaştırma yalnızca editör yazısını etkiler; bunu komutlar yapar.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
}

/// Temayı uygular; pencere başlığının koyu, açık veya sisteme bağlı olacağını döndürür.
pub fn apply(ctx: &egui::Context, pref: ThemePref) -> egui::SystemTheme {
    let pair = pair(pref);
    ctx.data_mut(|d| d.insert_temp(egui::Id::NULL, pair));
    ctx.set_style_of(egui::Theme::Dark, style(pair[0]));
    ctx.set_style_of(egui::Theme::Light, style(pair[1]));
    let (egui_pref, window) = match all().iter().find(|t| t.pref == pref) {
        None => (egui::ThemePreference::System, egui::SystemTheme::SystemDefault),
        Some(t) if t.dark => (egui::ThemePreference::Dark, egui::SystemTheme::Dark),
        Some(_) => (egui::ThemePreference::Light, egui::SystemTheme::Light),
    };
    ctx.set_theme(egui_pref);
    window
}

fn style(t: &Theme) -> Style {
    let (p, dark) = (&t.palette, t.dark);
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    let radius = CornerRadius::same(5);
    let set = |w: &mut egui::style::WidgetVisuals, fill, stroke, text| {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0, stroke);
        w.fg_stroke = Stroke::new(1.0, text);
        w.corner_radius = radius;
        w.expansion = 0.0;
    };
    set(&mut v.widgets.noninteractive, p.panel, p.border, p.text);
    set(&mut v.widgets.inactive, p.raised, p.border, p.text);
    set(&mut v.widgets.hovered, p.hover, p.border, p.text);
    set(&mut v.widgets.active, p.pressed, p.accent, p.text);
    set(&mut v.widgets.open, p.hover, p.border, p.text);
    // Kaydırıcı rayı ve onay kutusu pencere zemininde kaybolmasın.
    v.widgets.inactive.bg_fill = p.pressed;
    v.selection.bg_fill = p.selection;
    v.selection.stroke = Stroke::new(1.0, p.text);
    v.weak_text_color = Some(p.weak);
    v.hyperlink_color = p.accent;
    v.error_fg_color = p.error;
    v.warn_fg_color = p.warn;
    v.extreme_bg_color = p.base;
    v.text_edit_bg_color = Some(if dark { p.base } else { p.raised });
    v.faint_bg_color = p.hover;
    v.panel_fill = p.panel;
    v.window_fill = p.raised;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(8);
    let shadow = Shadow {
        offset: [0, 6],
        blur: 20,
        spread: 0,
        color: Color32::from_black_alpha(if dark { 110 } else { 40 }),
    };
    v.window_shadow = shadow;
    v.popup_shadow = shadow;
    v.text_cursor.stroke = Stroke::new(1.5, p.accent);

    let mut s = Style {
        visuals: v,
        animation_time: 0.08,
        ..Style::default()
    };
    s.text_styles = [
        (TextStyle::Small, FontId::proportional(11.5)),
        (TextStyle::Body, FontId::proportional(13.0)),
        (TextStyle::Button, FontId::proportional(13.0)),
        (TextStyle::Heading, FontId::proportional(17.0)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();
    s.spacing.item_spacing = vec2(6.0, 5.0);
    s.spacing.button_padding = vec2(9.0, 4.0);
    s.spacing.interact_size = vec2(26.0, 25.0);
    s.spacing.menu_margin = Margin::same(6);
    s.spacing.window_margin = Margin::same(14);
    s.spacing.icon_width = 15.0;
    s.spacing.scroll.bar_width = 9.0;
    // Tekerlek yatay sekme çubuğunu da kaydırır.
    s.always_scroll_the_only_direction = true;
    s.interaction.selectable_labels = false;
    s.interaction.tooltip_delay = 0.4;
    s
}

/// Menü satırları: kenarlıksız, geniş dolgulu.
pub fn menu_style(s: &mut Style) {
    s.spacing.button_padding = vec2(9.0, 3.0);
    s.spacing.item_spacing.y = 1.0;
    let w = &mut s.visuals.widgets;
    for x in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        x.bg_stroke = Stroke::NONE;
    }
    w.inactive.weak_bg_fill = Color32::TRANSPARENT;
}

fn own_editor(p: &Palette, dark: bool) -> EditorTheme {
    EditorTheme {
        background: p.base,
        foreground: p.text,
        gutter_background: p.base,
        gutter_foreground: rgb(if dark { 0x737a89 } else { 0x7b8292 }),
        gutter_active: p.text,
        current_line: rgb(if dark { 0x23262e } else { 0xf4f5f8 }),
        selection: p.selection,
        caret: p.accent,
        match_background: rgb(if dark { 0x5a4a1f } else { 0xffe9a8 }),
        match_active: rgb(if dark { 0x7f4d1c } else { 0xffbe7a }),
        bracket: rgb(if dark { 0x4a5266 } else { 0xc9d3e6 }),
        whitespace: rgb(if dark { 0x4b515f } else { 0xb9bfca }),
        bookmark: p.accent,
        diff: if dark {
            DiffColors {
                added: rgb(0x1f4a31),
                removed: rgb(0x6e2430),
                changed: rgb(0x25395c),
                inner: rgb(0x33538a),
                gap: rgb(0x16181d),
                ticks: [rgb(0x4fbf7a), rgb(0xf0525f), rgb(0x5b8fdc)],
            }
        } else {
            DiffColors {
                added: rgb(0xdaf3e1),
                removed: rgb(0xfbdfe1),
                changed: rgb(0xe1ebfb),
                inner: rgb(0xb3cdf6),
                gap: rgb(0xeceef2),
                ticks: [rgb(0x2f9e58), rgb(0xe03e4c), rgb(0x4a7fd0)],
            }
        },
        levels: [p.error, p.warn, rgb(if dark { 0x737a89 } else { 0x7b8292 })],
        tokens: TokenKind::ALL.map(if dark { token_dark } else { token_light }),
    }
}

fn token_dark(k: TokenKind) -> Color32 {
    use TokenKind::*;
    rgb(match k {
        Text | Variable => 0xd9dce3,
        Comment => 0x8b93a3,
        String | Inserted => 0xa5cf8f,
        Escape => 0x7fd1c7,
        Number | Constant => 0xe6b673,
        Keyword | Macro => 0xc9a1f0,
        Operator => 0x9fc5d9,
        Punctuation => 0xaab0be,
        Function => 0x82b6f5,
        Type => 0x73cbd8,
        Property | Attribute => 0xe3a884,
        Tag | Deleted => 0xf08f95,
        Heading => 0xf0a878,
        Link => 0x82b6f5,
        Invalid => 0xff8a8a,
    })
}

fn token_light(k: TokenKind) -> Color32 {
    use TokenKind::*;
    rgb(match k {
        Text | Variable => 0x23262d,
        Comment => 0x687080,
        String | Inserted => 0x2f6f2f,
        Escape => 0x0b6b66,
        Number | Constant => 0x8f5200,
        Keyword | Macro => 0x7a35b8,
        Operator => 0x33617a,
        Punctuation => 0x565d6b,
        Function => 0x1d5bb5,
        Type => 0x0a6678,
        Property | Attribute => 0x99441a,
        Tag | Deleted => 0xb02a37,
        Heading => 0xa3410f,
        Link => 0x1d5bb5,
        Invalid => 0xb3261e,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::themes::contrast;

    #[test]
    fn readable_contrast() {
        for theme in all() {
            let (t, p, name) = (&theme.editor, &theme.palette, format!("{:?}", theme.pref));
            for k in TokenKind::ALL {
                let c = contrast(t.token(k), t.background);
                assert!(c >= 4.5, "{name} {k:?}: {c:.2}");
            }
            for (fg, bg) in [
                (p.text, p.panel),
                (p.weak, p.panel),
                (p.weak, p.raised),
                (p.error, p.raised),
                (p.warn, p.raised),
                (p.text, t.selection),
                (p.text, t.match_background),
                (p.text, t.match_active),
                (p.on_accent, p.accent),
                (p.accent, p.panel),
            ] {
                let c = contrast(fg, bg);
                assert!(c >= 4.5, "{name} {fg:?} {bg:?} {c:.2}");
            }
            // Ardışık girinti düzeyleri birbirinden ayrılır.
            for i in 0..6 {
                assert_ne!(t.guide(i), t.guide(i + 1), "{name} {i}");
            }
            assert!(contrast(t.gutter_foreground, t.gutter_background) >= 3.0);
        }
    }

    #[test]
    fn themes_are_distinct_and_complete() {
        for (i, t) in all().iter().enumerate() {
            assert!(!all()[..i].iter().any(|o| o.pref == t.pref), "{:?}", t.pref);
            assert_eq!(
                t.dark,
                contrast(t.palette.base, Color32::WHITE) > 4.5,
                "{:?}",
                t.pref
            );
            assert_eq!(t.name.is_empty(), i < 2);
            assert_ne!(t.editor.match_background, t.editor.match_active);
            // Karşılaştırma satırları zeminden ve birbirinden ayrılır.
            let d = &t.editor.diff;
            let rows = [t.palette.base, d.added, d.removed, d.changed, d.inner];
            for (a, x) in rows.iter().enumerate() {
                assert!(contrast(t.palette.text, *x) >= 4.5, "{:?} {x:?}", t.pref);
                assert!(!rows[..a].contains(x), "{:?}", t.pref);
            }
        }
        // Tablo sırası tür sırasıyla aynıdır.
        for (i, k) in TokenKind::ALL.into_iter().enumerate() {
            assert_eq!(k as usize, i);
        }
    }
}
