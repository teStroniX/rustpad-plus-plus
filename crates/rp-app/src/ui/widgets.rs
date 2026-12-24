//! Vektör simgeler ve ortak küçük bileşenler.
use crate::theme;
use egui::{
    Color32, Pos2, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Close,
    Dot,
    Copy,
    Plus,
    Up,
    Down,
    Right,
    Left,
    Folder,
    File,
    Refresh,
    More,
    Lock,
    /// Eskisinin yerine yenisi.
    Replace,
    Collapse,
    Stop,
    Minus,
    Check,
    Undo,
    /// Yan yana iki metin.
    Compare,
    Branch,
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
    match icon {
        Icon::Close => {
            line(&[(4.5, 4.5), (11.5, 11.5)]);
            line(&[(11.5, 4.5), (4.5, 11.5)]);
        }
        Icon::Dot => {
            g.circle_filled(center, 3.6 * k, color);
        }
        Icon::Copy => {
            let r = |a, b| Rect::from_two_pos(a, b);
            g.rect_stroke(r(p(5.5, 5.5), p(13.0, 13.5)), 1.5 * k, s, StrokeKind::Middle);
            line(&[(3.0, 10.5), (3.0, 2.5), (10.5, 2.5)]);
        }
        Icon::Plus => {
            line(&[(8.0, 3.5), (8.0, 12.5)]);
            line(&[(3.5, 8.0), (12.5, 8.0)]);
        }
        Icon::Minus => line(&[(3.5, 8.0), (12.5, 8.0)]),
        Icon::Check => line(&[(3.0, 8.5), (6.6, 12.0), (13.0, 4.5)]),
        Icon::Undo => {
            let arc = (0..=10)
                .map(|i| {
                    let a = (i as f32 / 10.0 - 0.5) * std::f32::consts::PI;
                    p(9.0 + 3.5 * a.cos(), 8.7 + 3.5 * a.sin())
                })
                .collect();
            g.add(Shape::line(arc, s));
            line(&[(9.0, 5.2), (3.0, 5.2)]);
            line(&[(5.6, 2.6), (3.0, 5.2), (5.6, 7.8)]);
            line(&[(9.0, 12.2), (5.0, 12.2)]);
        }
        Icon::Compare => {
            let r = |a, b| Rect::from_two_pos(a, b);
            g.rect_stroke(r(p(2.5, 3.0), p(13.5, 13.0)), 1.5 * k, s, StrokeKind::Middle);
            line(&[(8.0, 3.0), (8.0, 13.0)]);
        }
        Icon::Branch => {
            for (x, y) in [(4.5, 3.5), (4.5, 12.5), (11.5, 5.0)] {
                g.circle_stroke(p(x, y), 1.7 * k, s);
            }
            line(&[(4.5, 5.2), (4.5, 10.8)]);
            line(&[(11.5, 6.7), (11.0, 8.3), (9.5, 9.0), (6.0, 9.4), (4.5, 10.8)]);
        }
        Icon::Up => line(&[(4.0, 10.0), (8.0, 6.0), (12.0, 10.0)]),
        Icon::Down => line(&[(4.0, 6.0), (8.0, 10.0), (12.0, 6.0)]),
        Icon::Right => line(&[(6.0, 4.0), (10.0, 8.0), (6.0, 12.0)]),
        Icon::Left => line(&[(10.0, 4.0), (6.0, 8.0), (10.0, 12.0)]),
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
        Icon::Replace => {
            line(&[(2.5, 5.0), (13.0, 5.0)]);
            line(&[(10.4, 2.4), (13.0, 5.0), (10.4, 7.6)]);
            line(&[(13.5, 11.0), (3.0, 11.0)]);
            line(&[(5.6, 8.4), (3.0, 11.0), (5.6, 13.6)]);
        }
        Icon::Collapse => {
            line(&[(3.0, 8.0), (13.0, 8.0)]);
            line(&[(5.4, 2.6), (8.0, 5.2), (10.6, 2.6)]);
            line(&[(5.4, 13.4), (8.0, 10.8), (10.6, 13.4)]);
        }
        Icon::Stop => {
            g.rect_filled(Rect::from_two_pos(p(4.5, 4.5), p(11.5, 11.5)), 1.0, color);
        }
        Icon::Lock => {
            let body = Rect::from_two_pos(p(3.5, 7.5), p(12.5, 14.0));
            g.rect_stroke(body, 1.5 * k, s, StrokeKind::Middle);
            line(&[
                (5.3, 7.5),
                (5.3, 5.0),
                (6.2, 3.0),
                (8.0, 2.2),
                (9.8, 3.0),
                (10.7, 5.0),
                (10.7, 7.5),
            ]);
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

/// Ayar satırının sağındaki açma kapama anahtarı.
pub fn switch(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(36.0, 20.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, name));
    let p = theme::of(ui);
    let k = ui.ctx().animate_bool_responsive(r.id, *on);
    let back = if *on { p.accent } else { p.pressed };
    let g = ui.painter();
    g.rect_filled(rect, 10.0, back);
    if r.hovered() || r.has_focus() {
        g.rect_stroke(rect, 10.0, Stroke::new(1.0, p.weak), StrokeKind::Inside);
    }
    let x = egui::lerp(rect.left() + 10.0..=rect.right() - 10.0, k);
    let knob = if *on { p.on_accent } else { p.text };
    g.circle_filled(pos2(x, rect.center().y), 6.5, knob);
    r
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

/// Görev listesindeki kutu; tıklanmaz.
pub fn paint_check(g: &egui::Painter, r: Rect, on: bool, p: &theme::Palette) {
    if !on {
        g.rect_stroke(r, 3.0, Stroke::new(1.3, p.weak), StrokeKind::Inside);
        return;
    }
    g.rect_filled(r, 3.0, p.accent);
    let at = |x: f32, y: f32| r.min + r.size() * vec2(x, y);
    let mark = vec![at(0.22, 0.52), at(0.43, 0.73), at(0.79, 0.29)];
    g.add(Shape::line(mark, Stroke::new(r.width() * 0.13, p.on_accent)));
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
