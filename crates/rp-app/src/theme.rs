//! Kendi koyu/açık teması ve editör renkleri.
use egui::{Color32, CornerRadius, FontId, Margin, Shadow, Stroke, Style, TextStyle, Theme, Visuals, vec2};
use rp_editor::{DiffColors, EditorTheme};
use rp_syntax::TokenKind;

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

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

static DARK: Palette = Palette {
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

static LIGHT: Palette = Palette {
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

pub fn palette(dark: bool) -> &'static Palette {
    if dark { &DARK } else { &LIGHT }
}

/// Bu `Ui`'nin temasına ait palet.
pub fn of(ui: &egui::Ui) -> &'static Palette {
    palette(ui.visuals().dark_mode)
}

pub fn install(ctx: &egui::Context) {
    for (theme, dark) in [(Theme::Dark, true), (Theme::Light, false)] {
        ctx.set_style_of(theme, style(dark));
    }
    // Yakınlaştırma yalnızca editör yazısını etkiler; bunu komutlar yapar.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
}

fn style(dark: bool) -> Style {
    let p = palette(dark);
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

pub fn editor_theme(dark: bool) -> EditorTheme {
    let p = palette(dark);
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
                added: rgb(0x1f3a2b),
                removed: rgb(0x47262b),
                changed: rgb(0x24344f),
                inner: rgb(0x3a5a8f),
                gap: rgb(0x16181d),
                ticks: [rgb(0x4fa872), rgb(0xd0606c), rgb(0x5b8fdc)],
            }
        } else {
            DiffColors {
                added: rgb(0xdaf3e1),
                removed: rgb(0xfbdfe1),
                changed: rgb(0xe1ebfb),
                inner: rgb(0xb3cdf6),
                gap: rgb(0xeceef2),
                ticks: [rgb(0x3f9e63), rgb(0xd1505c), rgb(0x4a7fd0)],
            }
        },
        token: if dark { token_dark } else { token_light },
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

    fn luminance(c: Color32) -> f32 {
        let f = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    }
    fn contrast(a: Color32, b: Color32) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn readable_contrast() {
        use TokenKind::*;
        for dark in [true, false] {
            let (t, p) = (editor_theme(dark), palette(dark));
            for k in [
                Text,
                Comment,
                String,
                Escape,
                Number,
                Constant,
                Keyword,
                Operator,
                Punctuation,
                Function,
                Type,
                Variable,
                Property,
                Tag,
                Attribute,
                Macro,
                Heading,
                Link,
                Inserted,
                Deleted,
                Invalid,
            ] {
                let c = contrast((t.token)(k), t.background);
                assert!(c >= 4.5, "{k:?} koyu={dark}: {c:.2}");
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
            ] {
                assert!(contrast(fg, bg) >= 4.5, "{fg:?} {bg:?} {:.2}", contrast(fg, bg));
            }
            assert!(contrast(t.gutter_foreground, t.gutter_background) >= 3.0);
        }
    }
}
