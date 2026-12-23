//! Hazır temalar. Popüler paletlerin temel renkleri yazılır, kalanı onlardan türetilir.
use crate::settings::ThemePref;
use crate::theme::{Palette, Theme, rgb};
use egui::Color32;
use rp_editor::{DiffColors, EditorTheme};
use rp_syntax::TokenKind;

struct Spec {
    pref: ThemePref,
    name: &'static str,
    dark: bool,
    /// Editör zemini, paneller, açılır pencereler.
    base: [u32; 3],
    text: u32,
    comment: u32,
    accent: u32,
    selection: u32,
    line: u32,
    /// Kırmızı, turuncu, sarı, yeşil, mavi.
    hues: [u32; 5],
    /// Anahtar sözcük, metin, sayı, işlev, tür, özellik, etiket, işleç, kaçış, başlık.
    code: [u32; 10],
}

#[rustfmt::skip]
const SPECS: &[Spec] = &[
    Spec {
        pref: ThemePref::Dracula, name: "Dracula", dark: true,
        base: [0x282a36, 0x21222c, 0x343746], text: 0xf8f8f2, comment: 0x6272a4,
        accent: 0xbd93f9, selection: 0x44475a, line: 0x2f313f,
        hues: [0xff5555, 0xffb86c, 0xf1fa8c, 0x50fa7b, 0x8be9fd],
        code: [0xff79c6, 0xf1fa8c, 0xbd93f9, 0x50fa7b, 0x8be9fd, 0x50fa7b, 0xff79c6, 0xff79c6, 0xffb86c, 0xbd93f9],
    },
    Spec {
        pref: ThemePref::OneDark, name: "One Dark", dark: true,
        base: [0x282c34, 0x21252b, 0x2c313a], text: 0xbcc3cf, comment: 0x7f848e,
        accent: 0x61afef, selection: 0x3e4451, line: 0x2c313c,
        hues: [0xe06c75, 0xd19a66, 0xe5c07b, 0x98c379, 0x61afef],
        code: [0xc678dd, 0x98c379, 0xd19a66, 0x61afef, 0xe5c07b, 0xd19a66, 0xe06c75, 0x56b6c2, 0x56b6c2, 0xe06c75],
    },
    Spec {
        pref: ThemePref::Monokai, name: "Monokai", dark: true,
        base: [0x272822, 0x1e1f1c, 0x34352f], text: 0xf8f8f2, comment: 0x88846f,
        accent: 0xa6e22e, selection: 0x4f4e42, line: 0x31322b,
        hues: [0xf92672, 0xfd971f, 0xe6db74, 0xa6e22e, 0x66d9ef],
        code: [0xf92672, 0xe6db74, 0xae81ff, 0xa6e22e, 0x66d9ef, 0xa6e22e, 0xf92672, 0xf92672, 0xae81ff, 0xfd971f],
    },
    Spec {
        pref: ThemePref::Nord, name: "Nord", dark: true,
        base: [0x2e3440, 0x292e39, 0x3b4252], text: 0xd8dee9, comment: 0x616e88,
        accent: 0x88c0d0, selection: 0x434c5e, line: 0x353c4a,
        hues: [0xbf616a, 0xd08770, 0xebcb8b, 0xa3be8c, 0x81a1c1],
        code: [0x81a1c1, 0xa3be8c, 0xb48ead, 0x88c0d0, 0x8fbcbb, 0x8fbcbb, 0x81a1c1, 0x81a1c1, 0xebcb8b, 0x88c0d0],
    },
    Spec {
        pref: ThemePref::TokyoNight, name: "Tokyo Night", dark: true,
        base: [0x1a1b26, 0x16161e, 0x24283b], text: 0xc0caf5, comment: 0x565f89,
        accent: 0x7aa2f7, selection: 0x33467c, line: 0x212331,
        hues: [0xf7768e, 0xff9e64, 0xe0af68, 0x9ece6a, 0x7aa2f7],
        code: [0xbb9af7, 0x9ece6a, 0xff9e64, 0x7aa2f7, 0x2ac3de, 0x73daca, 0xf7768e, 0x89ddff, 0x89ddff, 0x7aa2f7],
    },
    Spec {
        pref: ThemePref::CatppuccinMocha, name: "Catppuccin Mocha", dark: true,
        base: [0x1e1e2e, 0x181825, 0x313244], text: 0xcdd6f4, comment: 0x9399b2,
        accent: 0xcba6f7, selection: 0x45475a, line: 0x28283a,
        hues: [0xf38ba8, 0xfab387, 0xf9e2af, 0xa6e3a1, 0x89b4fa],
        code: [0xcba6f7, 0xa6e3a1, 0xfab387, 0x89b4fa, 0xf9e2af, 0xf9e2af, 0x89b4fa, 0x89dceb, 0xf5c2e7, 0xf38ba8],
    },
    Spec {
        pref: ThemePref::GruvboxDark, name: "Gruvbox Dark", dark: true,
        base: [0x282828, 0x1d2021, 0x3c3836], text: 0xebdbb2, comment: 0x928374,
        accent: 0xfe8019, selection: 0x504945, line: 0x32302f,
        hues: [0xfb4934, 0xfe8019, 0xfabd2f, 0xb8bb26, 0x83a598],
        code: [0xfb4934, 0xb8bb26, 0xd3869b, 0x8ec07c, 0xfabd2f, 0x83a598, 0x8ec07c, 0x8ec07c, 0xfe8019, 0xfabd2f],
    },
    Spec {
        pref: ThemePref::SolarizedDark, name: "Solarized Dark", dark: true,
        base: [0x002b36, 0x00212b, 0x073642], text: 0xb8c4c4, comment: 0x586e75,
        accent: 0x268bd2, selection: 0x0d4857, line: 0x073642,
        hues: [0xdc322f, 0xcb4b16, 0xb58900, 0x859900, 0x268bd2],
        code: [0x859900, 0x2aa198, 0xd33682, 0x268bd2, 0xb58900, 0x268bd2, 0x268bd2, 0x859900, 0xcb4b16, 0xcb4b16],
    },
    Spec {
        pref: ThemePref::GithubDark, name: "GitHub Dark", dark: true,
        base: [0x0d1117, 0x010409, 0x161b22], text: 0xe6edf3, comment: 0x8b949e,
        accent: 0x58a6ff, selection: 0x264f78, line: 0x161b22,
        hues: [0xff7b72, 0xffa657, 0xd29922, 0x3fb950, 0x58a6ff],
        code: [0xff7b72, 0xa5d6ff, 0x79c0ff, 0xd2a8ff, 0xffa657, 0x79c0ff, 0x7ee787, 0xff7b72, 0x79c0ff, 0x58a6ff],
    },
    Spec {
        pref: ThemePref::GithubLight, name: "GitHub Light", dark: false,
        base: [0xffffff, 0xf6f8fa, 0xffffff], text: 0x1f2328, comment: 0x6e7781,
        accent: 0x0969da, selection: 0xb6d7ff, line: 0xf3f5f8,
        hues: [0xcf222e, 0xbc4c00, 0xd4a72c, 0x1a7f37, 0x0969da],
        code: [0xcf222e, 0x0a3069, 0x0550ae, 0x8250df, 0x953800, 0x0550ae, 0x116329, 0xcf222e, 0x0550ae, 0x0550ae],
    },
    Spec {
        pref: ThemePref::OneLight, name: "One Light", dark: false,
        base: [0xfafafa, 0xeaeaeb, 0xffffff], text: 0x383a42, comment: 0xa0a1a7,
        accent: 0x4078f2, selection: 0xd0dbf7, line: 0xf0f0f2,
        hues: [0xe45649, 0xe07b28, 0xe5b93c, 0x50a14f, 0x4078f2],
        code: [0xa626a4, 0x50a14f, 0x986801, 0x4078f2, 0xc18401, 0x986801, 0xe45649, 0x0184bc, 0x0184bc, 0xe45649],
    },
    Spec {
        pref: ThemePref::CatppuccinLatte, name: "Catppuccin Latte", dark: false,
        base: [0xeff1f5, 0xe6e9ef, 0xf6f7fa], text: 0x4c4f69, comment: 0x7c7f93,
        accent: 0x8839ef, selection: 0xccd0da, line: 0xe7eaf0,
        hues: [0xd20f39, 0xfe640b, 0xdf8e1d, 0x40a02b, 0x1e66f5],
        code: [0x8839ef, 0x40a02b, 0xfe640b, 0x1e66f5, 0xdf8e1d, 0xdf8e1d, 0x1e66f5, 0x04a5e5, 0xea76cb, 0xd20f39],
    },
    Spec {
        pref: ThemePref::GruvboxLight, name: "Gruvbox Light", dark: false,
        base: [0xfbf1c7, 0xf2e5bc, 0xfbf1c7], text: 0x3c3836, comment: 0x928374,
        accent: 0xaf3a03, selection: 0xe0cfa9, line: 0xf5e9bf,
        hues: [0x9d0006, 0xd65d0e, 0xd79921, 0x79740e, 0x076678],
        code: [0x9d0006, 0x79740e, 0x8f3f71, 0x427b58, 0xb57614, 0x076678, 0x427b58, 0x427b58, 0xaf3a03, 0xb57614],
    },
    Spec {
        pref: ThemePref::SolarizedLight, name: "Solarized Light", dark: false,
        base: [0xfdf6e3, 0xeee8d5, 0xfdf6e3], text: 0x3f5b64, comment: 0x93a1a1,
        accent: 0x268bd2, selection: 0xe2dcc6, line: 0xf6efdb,
        hues: [0xdc322f, 0xcb4b16, 0xb58900, 0x859900, 0x268bd2],
        code: [0x859900, 0x2aa198, 0xd33682, 0x268bd2, 0xb58900, 0x268bd2, 0x268bd2, 0x859900, 0xcb4b16, 0xcb4b16],
    },
];

pub fn all() -> impl Iterator<Item = Theme> {
    SPECS.iter().map(build)
}

fn build(s: &Spec) -> Theme {
    let c = rgb;
    let [base, panel, raised] = s.base.map(c);
    let [red, orange, yellow, green, blue] = s.hues.map(c);
    // Yazı bütün zeminlerde okunur olmalı; özgün renk yetmezse tonunu koruyarak uzaklaşır.
    let on_all = |v: Color32| {
        [base, panel, raised]
            .iter()
            .fold(v, |v, bg| readable(v, *bg, 4.5))
    };
    let text = on_all(c(s.text));
    let accent = on_all(c(s.accent));
    let under_text = |v: Color32| calm(v, base, text);
    let matches = under_text(mix(base, yellow, 0.35));
    let palette = Palette {
        base,
        panel,
        raised,
        hover: under_text(mix(raised, text, 0.08)),
        pressed: under_text(mix(raised, text, 0.14)),
        border: mix(base, text, 0.13),
        text,
        weak: on_all(mix(text, base, 0.35)),
        accent,
        on_accent: [base, text, Color32::BLACK, Color32::WHITE]
            .into_iter()
            .find(|v| contrast(*v, accent) >= 4.5)
            .unwrap_or(text),
        selection: under_text(c(s.selection)),
        error: on_all(red),
        warn: on_all(yellow),
    };
    let tint = |hue, dark, light| under_text(mix(base, hue, if s.dark { dark } else { light }));
    let [
        keyword,
        string,
        number,
        function,
        ty,
        property,
        tag,
        operator,
        escape,
        heading,
    ] = s.code.map(|v| readable(c(v), base, 4.5));
    let inner = tint(blue, 0.38, 0.32);
    let comment = readable(c(s.comment), base, 4.5);
    let tokens = TokenKind::ALL.map(|k| match k {
        TokenKind::Text | TokenKind::Variable => text,
        TokenKind::Comment => comment,
        TokenKind::String => string,
        TokenKind::Escape => escape,
        TokenKind::Number | TokenKind::Constant => number,
        TokenKind::Keyword | TokenKind::Macro => keyword,
        TokenKind::Operator => operator,
        TokenKind::Punctuation => readable(mix(text, base, 0.2), base, 4.5),
        TokenKind::Function => function,
        TokenKind::Type => ty,
        TokenKind::Property | TokenKind::Attribute => property,
        TokenKind::Tag => tag,
        TokenKind::Heading => heading,
        TokenKind::Link => readable(blue, base, 4.5),
        TokenKind::Inserted => readable(green, base, 4.5),
        TokenKind::Deleted | TokenKind::Invalid => readable(red, base, 4.5),
    });
    let editor = EditorTheme {
        background: base,
        foreground: text,
        gutter_background: base,
        gutter_foreground: readable(c(s.comment), base, 3.0),
        gutter_active: text,
        current_line: c(s.line),
        selection: palette.selection,
        caret: accent,
        match_background: matches,
        match_active: under_text(mix(base, orange, 0.6)),
        bracket: mix(base, text, 0.25),
        whitespace: mix(base, text, 0.28),
        bookmark: accent,
        diff: DiffColors {
            added: tint(green, 0.24, 0.2),
            removed: tint(red, 0.38, 0.2),
            // Satır içi fark, satırının zemininden hep ayrılsın.
            changed: mix(base, inner, 0.42),
            inner,
            gap: panel,
            ticks: [green, red, blue],
        },
        levels: [palette.error, palette.warn, readable(c(s.comment), base, 3.0)],
        tokens,
    };
    Theme {
        pref: s.pref,
        name: s.name,
        dark: s.dark,
        palette,
        editor,
    }
}

/// `a`'dan `b`'ye doğru `t` kadar ilerler.
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t)
}

/// `bg` üstünde en az `min` karşıtlığa ulaşana kadar rengi beyaza veya siyaha yaklaştırır.
pub fn readable(v: Color32, bg: Color32, min: f32) -> Color32 {
    let end = if contrast(Color32::WHITE, bg) > contrast(Color32::BLACK, bg) {
        Color32::WHITE
    } else {
        Color32::BLACK
    };
    steps(v, end, |c| contrast(c, bg) >= min)
}

/// Üstündeki yazı okunana kadar zemin rengini editör zeminine yaklaştırır.
fn calm(v: Color32, base: Color32, text: Color32) -> Color32 {
    steps(v, base, |c| contrast(c, text) >= 4.5)
}

fn steps(from: Color32, to: Color32, ok: impl Fn(Color32) -> bool) -> Color32 {
    (0..=50)
        .map(|i| mix(from, to, i as f32 / 50.0))
        .find(|c| ok(*c))
        .unwrap_or(to)
}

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

/// WCAG karşıtlık oranı.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
