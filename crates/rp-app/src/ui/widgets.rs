//! Vektör simgeler ve ortak küçük bileşenler.
use crate::theme;
use egui::{
    Color32, Pos2, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Close,
    Dot,
    Plus,
    Up,
    Down,
    Right,
    Folder,
    File,
    Refresh,
    More,
    // Araç çubuğu.
    NewFile,
    OpenFolder,
    Save,
    SaveAll,
    CloseFile,
    Cut,
    Copy,
    Paste,
    Undo,
    Redo,
    Find,
    Replace,
    FindInFolder,
    ZoomIn,
    ZoomOut,
    Outdent,
    Indent,
    Comment,
    Bookmark,
    PrevBookmark,
    NextBookmark,
    Sidebar,
    WordWrap,
    Whitespace,
    Minimap,
    Split,
    Compare,
}

/// Simgeyi 16x16'lık bir alana göre çizer.
pub fn paint(ui: &Ui, icon: Icon, center: Pos2, size: f32, color: Color32) {
    let k = size / 16.0;
    let p = |x: f32, y: f32| pos2(center.x + (x - 8.0) * k, center.y + (y - 8.0) * k);
    let s = Stroke::new(1.3, color);
    let g = ui.painter();
    let line = |pts: &[(f32, f32)]| {
        g.add(Shape::line(pts.iter().map(|&(x, y)| p(x, y)).collect(), s));
    };
    let circle = |x: f32, y: f32, r: f32| {
        g.circle_stroke(p(x, y), r * k, s);
    };
    // Çeyrekleri `from`..`to` arasında yay; 0 sağ, 1 alt.
    let arc = |x: f32, y: f32, r: f32, from: f32, to: f32| {
        let at = |i: i32| {
            let a = (from + (to - from) * i as f32 / 10.0) * std::f32::consts::FRAC_PI_2;
            p(x + r * a.cos(), y + r * a.sin())
        };
        g.add(Shape::line((0..=10).map(at).collect(), s));
    };
    let frame = |x0: f32, y0: f32, x1: f32, y1: f32| {
        g.rect_stroke(
            Rect::from_min_max(p(x0, y0), p(x1, y1)),
            1.5 * k,
            s,
            StrokeKind::Middle,
        );
    };
    let page = || {
        line(&[
            (3.5, 1.5),
            (9.5, 1.5),
            (12.5, 4.5),
            (12.5, 14.5),
            (3.5, 14.5),
            (3.5, 1.5),
        ]);
    };
    let lens = || {
        circle(6.5, 6.5, 4.5);
        line(&[(9.8, 9.8), (14.0, 14.0)]);
    };
    match icon {
        Icon::NewFile => {
            page();
            line(&[(8.0, 6.5), (8.0, 11.5)]);
            line(&[(5.5, 9.0), (10.5, 9.0)]);
        }
        Icon::CloseFile => {
            page();
            line(&[(6.0, 7.0), (10.0, 11.0)]);
            line(&[(10.0, 7.0), (6.0, 11.0)]);
        }
        Icon::OpenFolder => {
            line(&[
                (1.5, 13.0),
                (1.5, 3.0),
                (5.5, 3.0),
                (7.0, 5.0),
                (12.5, 5.0),
                (12.5, 7.5),
            ]);
            line(&[(1.5, 13.0), (4.0, 7.5), (15.0, 7.5), (12.5, 13.0), (1.5, 13.0)]);
        }
        Icon::Save => {
            line(&[
                (2.0, 2.0),
                (11.0, 2.0),
                (14.0, 5.0),
                (14.0, 14.0),
                (2.0, 14.0),
                (2.0, 2.0),
            ]);
            line(&[(4.5, 14.0), (4.5, 9.0), (11.5, 9.0), (11.5, 14.0)]);
            line(&[(5.0, 2.0), (5.0, 5.5), (10.0, 5.5), (10.0, 2.0)]);
        }
        Icon::SaveAll => {
            line(&[
                (1.5, 5.0),
                (8.5, 5.0),
                (11.0, 7.5),
                (11.0, 14.5),
                (1.5, 14.5),
                (1.5, 5.0),
            ]);
            line(&[(3.8, 14.5), (3.8, 10.5), (8.7, 10.5), (8.7, 14.5)]);
            line(&[
                (4.5, 5.0),
                (4.5, 1.5),
                (12.0, 1.5),
                (14.5, 4.0),
                (14.5, 11.5),
                (11.0, 11.5),
            ]);
        }
        Icon::Cut => {
            circle(4.3, 12.0, 2.0);
            circle(11.7, 12.0, 2.0);
            line(&[(5.4, 10.3), (11.0, 1.5)]);
            line(&[(10.6, 10.3), (5.0, 1.5)]);
        }
        Icon::Copy => {
            frame(5.5, 5.0, 13.5, 14.5);
            line(&[(5.5, 11.0), (2.5, 11.0), (2.5, 1.5), (10.5, 1.5), (10.5, 5.0)]);
        }
        Icon::Paste => {
            frame(2.5, 3.0, 13.5, 14.5);
            g.rect_filled(Rect::from_min_max(p(5.5, 1.3), p(10.5, 4.7)), 1.0 * k, color);
            line(&[(5.5, 8.0), (10.5, 8.0)]);
            line(&[(5.5, 11.0), (10.5, 11.0)]);
        }
        Icon::Undo => {
            line(&[(5.5, 2.5), (2.5, 5.5), (5.5, 8.5)]);
            line(&[(2.5, 5.5), (9.5, 5.5)]);
            arc(9.5, 9.25, 3.75, -1.0, 1.0);
            line(&[(9.5, 13.0), (5.5, 13.0)]);
        }
        Icon::Redo => {
            line(&[(10.5, 2.5), (13.5, 5.5), (10.5, 8.5)]);
            line(&[(13.5, 5.5), (6.5, 5.5)]);
            arc(6.5, 9.25, 3.75, 1.0, 3.0);
            line(&[(6.5, 13.0), (10.5, 13.0)]);
        }
        Icon::Find => lens(),
        Icon::ZoomIn => {
            lens();
            line(&[(4.5, 6.5), (8.5, 6.5)]);
            line(&[(6.5, 4.5), (6.5, 8.5)]);
        }
        Icon::ZoomOut => {
            lens();
            line(&[(4.5, 6.5), (8.5, 6.5)]);
        }
        Icon::Replace => {
            line(&[(2.0, 5.0), (13.5, 5.0)]);
            line(&[(10.8, 2.3), (13.5, 5.0), (10.8, 7.7)]);
            line(&[(14.0, 11.0), (2.5, 11.0)]);
            line(&[(5.2, 8.3), (2.5, 11.0), (5.2, 13.7)]);
        }
        Icon::FindInFolder => {
            line(&[
                (6.0, 13.0),
                (1.5, 13.0),
                (1.5, 2.5),
                (5.5, 2.5),
                (7.0, 4.5),
                (14.0, 4.5),
                (14.0, 6.5),
            ]);
            circle(10.0, 9.5, 2.8);
            line(&[(12.0, 11.5), (14.8, 14.3)]);
        }
        Icon::Indent | Icon::Outdent => {
            line(&[(2.0, 2.5), (14.0, 2.5)]);
            line(&[(8.0, 6.2), (14.0, 6.2)]);
            line(&[(8.0, 9.8), (14.0, 9.8)]);
            line(&[(2.0, 13.5), (14.0, 13.5)]);
            let (a, b) = if icon == Icon::Indent {
                (2.5, 5.2)
            } else {
                (5.2, 2.5)
            };
            line(&[(a, 5.3), (b, 8.0), (a, 10.7)]);
        }
        Icon::Comment => {
            line(&[(3.5, 13.5), (7.5, 2.5)]);
            line(&[(8.5, 13.5), (12.5, 2.5)]);
        }
        Icon::Bookmark => line(&[
            (4.0, 2.0),
            (12.0, 2.0),
            (12.0, 14.0),
            (8.0, 10.5),
            (4.0, 14.0),
            (4.0, 2.0),
        ]),
        Icon::PrevBookmark | Icon::NextBookmark => {
            line(&[
                (1.5, 2.0),
                (7.5, 2.0),
                (7.5, 14.0),
                (4.5, 11.0),
                (1.5, 14.0),
                (1.5, 2.0),
            ]);
            line(&[(12.0, 3.5), (12.0, 12.5)]);
            let (tip, back) = if icon == Icon::PrevBookmark {
                (3.5, 6.2)
            } else {
                (12.5, 9.8)
            };
            line(&[(9.6, back), (12.0, tip), (14.4, back)]);
        }
        Icon::Sidebar => {
            frame(1.5, 2.5, 14.5, 13.5);
            line(&[(6.0, 2.5), (6.0, 13.5)]);
            line(&[(3.2, 5.5), (4.4, 5.5)]);
            line(&[(3.2, 8.0), (4.4, 8.0)]);
        }
        Icon::WordWrap => {
            line(&[(2.0, 3.0), (14.0, 3.0)]);
            line(&[(2.0, 7.5), (11.2, 7.5)]);
            arc(11.2, 10.0, 2.5, -1.0, 1.0);
            line(&[(11.2, 12.5), (7.5, 12.5)]);
            line(&[(9.5, 10.5), (7.5, 12.5), (9.5, 14.5)]);
            line(&[(2.0, 12.5), (5.0, 12.5)]);
        }
        Icon::Whitespace => {
            line(&[(13.5, 2.0), (6.0, 2.0)]);
            arc(6.0, 5.25, 3.25, 1.0, 3.0);
            line(&[(6.0, 8.5), (8.5, 8.5)]);
            line(&[(8.5, 2.0), (8.5, 14.0)]);
            line(&[(12.0, 2.0), (12.0, 14.0)]);
        }
        Icon::Minimap => {
            frame(1.5, 2.5, 14.5, 13.5);
            for (y, x) in [(5.0, 13.0), (7.0, 12.0), (9.0, 13.0), (11.0, 11.5)] {
                line(&[(10.0, y), (x, y)]);
            }
        }
        Icon::Split => {
            frame(1.5, 2.5, 14.5, 13.5);
            line(&[(8.0, 2.5), (8.0, 13.5)]);
        }
        Icon::Compare => {
            frame(1.5, 2.0, 6.5, 14.0);
            frame(9.5, 2.0, 14.5, 14.0);
            for (x, y) in [(3.0, 5.0), (3.0, 11.0), (11.0, 5.0), (11.0, 8.0)] {
                line(&[(x, y), (x + 2.0, y)]);
            }
        }
        Icon::Close => {
            line(&[(4.5, 4.5), (11.5, 11.5)]);
            line(&[(11.5, 4.5), (4.5, 11.5)]);
        }
        Icon::Dot => {
            g.circle_filled(center, 3.6 * k, color);
        }
        Icon::Plus => {
            line(&[(8.0, 3.5), (8.0, 12.5)]);
            line(&[(3.5, 8.0), (12.5, 8.0)]);
        }
        Icon::Up => line(&[(4.0, 10.0), (8.0, 6.0), (12.0, 10.0)]),
        Icon::Down => line(&[(4.0, 6.0), (8.0, 10.0), (12.0, 6.0)]),
        Icon::Right => line(&[(6.0, 4.0), (10.0, 8.0), (6.0, 12.0)]),
        Icon::Folder => line(&[
            (2.0, 12.5),
            (2.0, 4.0),
            (6.0, 4.0),
            (7.5, 5.8),
            (14.0, 5.8),
            (14.0, 12.5),
            (2.0, 12.5),
        ]),
        Icon::File => {
            line(&[
                (4.0, 2.5),
                (9.5, 2.5),
                (12.5, 5.5),
                (12.5, 13.5),
                (4.0, 13.5),
                (4.0, 2.5),
            ]);
            line(&[(9.3, 2.8), (9.3, 5.7), (12.2, 5.7)]);
        }
        Icon::Refresh => {
            let arc = (0..=12)
                .map(|i| {
                    let a = 0.5 + i as f32 / 12.0 * 5.0;
                    p(8.0 + 4.8 * a.cos(), 8.0 + 4.8 * a.sin())
                })
                .collect();
            g.add(Shape::line(arc, s));
            line(&[(12.9, 1.8), (12.0, 5.0), (8.9, 4.2)]);
        }
        Icon::More => {
            for y in [3.5, 8.0, 12.5] {
                g.circle_filled(p(8.0, y), 1.2 * k, color);
            }
        }
    }
}

/// Zeminsiz simge düğmesi; üstüne gelince belirginleşir.
pub fn icon_button(ui: &mut Ui, icon: Icon, name: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    icon_at(ui, rect, &r, icon, name);
    r.on_hover_text(name)
}

/// Ayrılmış alana simge düğmesi çizer.
pub fn icon_at(ui: &Ui, rect: Rect, r: &Response, icon: Icon, name: &str) {
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
    let p = theme::of(ui);
    if r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, 4.0, p.pressed);
    }
    let color = if r.hovered() { p.text } else { p.weak };
    paint(ui, icon, rect.center(), 14.0, color);
}

/// Açık/kapalı metin düğmesi (ör. `Aa`, `.*`).
pub fn toggle(ui: &mut Ui, on: &mut bool, text: &str, name: &str) -> Response {
    let p = theme::of(ui);
    let font = egui::FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, if *on { p.accent } else { p.weak });
    let size = vec2((galley.size().x + 10.0).max(26.0), 24.0);
    let (rect, mut r) = ui.allocate_exact_size(size, Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, name));
    let g = ui.painter();
    if *on || r.hovered() {
        g.rect_filled(rect, 4.0, p.hover);
    }
    if *on || r.has_focus() {
        g.rect_stroke(rect, 4.0, Stroke::new(1.0, p.accent), StrokeKind::Inside);
    }
    let pos = rect.center() - galley.size() / 2.0;
    g.galley(pos, galley, p.weak);
    r.on_hover_text(name)
}

/// Vurgulu ana eylem düğmesi.
pub fn primary_button(ui: &mut Ui, text: &str) -> Response {
    let p = theme::of(ui);
    ui.add(
        egui::Button::new(egui::RichText::new(text).color(p.on_accent))
            .fill(p.accent)
            .stroke(Stroke::NONE),
    )
}

/// Tam genişlikte liste satırı; metni çağıran çizer.
pub fn row(ui: &mut Ui, height: f32, selected: bool, name: &str) -> (Rect, Response) {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::ListItem, true, selected, name));
    let p = theme::of(ui);
    if selected || r.hovered() {
        let fill = if selected { p.pressed } else { p.hover };
        ui.painter().rect_filled(rect, 4.0, fill);
    }
    (rect, r)
}

/// Tek satır metni verilen genişliğe sığdırır; sığmazsa sonunu `…` ile keser.
pub fn text_in(ui: &Ui, pos: Pos2, width: f32, text: &str, size: f32, color: Color32) -> f32 {
    let mut job =
        egui::text::LayoutJob::simple_singleline(text.to_owned(), egui::FontId::proportional(size), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
    let galley = ui.painter().layout_job(job);
    let w = galley.size().x;
    let at = pos2(pos.x, pos.y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, color);
    w
}
