//! Araç çubuğu simgeleri. Küçük boyutta net dursunlar diye çizgiler ekran piksellerine oturtulur.
use egui::{Color32, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, pos2, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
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
    Guides,
    Minimap,
    Filter,
    Follow,
    Record,
    PlayMacro,
    Split,
    Compare,
    Run,
    Terminal,
    Pencil,
    TextAndPreview,
    Eye,
    Table,
    Tree,
    Send,
    /// Üst üste iki sayfa.
    Files,
    Star,
    Tabs,
    Outline,
    Branch,
}

/// Çizgi kalınlığı (piksel) ve bir konumu o kalınlıktaki çizginin bulaşmadan oturacağı yere
/// taşıyan işlev: tek sayıda pikselde piksel ortası, çiftte piksel sınırı.
fn grid(ppp: f32) -> (f32, impl Fn(f32) -> f32 + Copy) {
    let width = (1.1 * ppp).round().max(1.0);
    let half = if width % 2.0 == 1.0 { 0.5 } else { 0.0 };
    let snap = move |v: f32| ((v * ppp - half + 0.499).floor() + half) / ppp;
    (width / ppp, snap)
}

/// Simgeyi 16x16'lık bir alana göre çizer.
pub fn paint(ui: &Ui, tool: Tool, center: Pos2, size: f32, color: Color32) {
    let ppp = ui.pixels_per_point();
    let k = size / 16.0;
    let (width, snap) = grid(ppp);
    let origin = center - vec2(size, size) / 2.0;
    let origin = pos2((origin.x * ppp).round() / ppp, (origin.y * ppp).round() / ppp);
    let p = |x: f32, y: f32| pos2(snap(origin.x + x * k), snap(origin.y + y * k));
    let s = Stroke::new(width, color);
    // Eğik ve kavisli çizgiler piksellere yayılıp solar; biraz kalın çizilir ve ızgaraya
    // oturtulmaz, yoksa açıları bozulup basamaklanır.
    let soft = Stroke::new(width.max(1.3), color);
    let free = |x: f32, y: f32| origin + vec2(x, y) * k;
    let g = ui.painter();
    let slant = |pts: &[(f32, f32)]| {
        g.add(Shape::line(pts.iter().map(|&(x, y)| free(x, y)).collect(), soft));
    };
    let line = |pts: &[(f32, f32)]| {
        g.add(Shape::line(pts.iter().map(|&(x, y)| p(x, y)).collect(), s));
    };
    let circle = |x: f32, y: f32, r: f32| {
        g.circle_stroke(free(x, y), r * k, soft);
    };
    // (x, y0) ile (x, y1) arasında sağa (1) veya sola (-1) bakan yarım daire.
    let bend = |x: f32, y0: f32, y1: f32, side: f32| {
        let (a, b) = (p(x, y0), p(x, y1));
        let (c, r) = (a.lerp(b, 0.5), (b.y - a.y) / 2.0);
        let at = |i: i32| {
            let t = i as f32 / 12.0 * std::f32::consts::PI;
            pos2(c.x + side * r * t.sin(), c.y - r * t.cos())
        };
        g.add(Shape::line((0..=12).map(at).collect(), soft));
    };
    let half = vec2(width, width) / 2.0;
    let frame = |x0: f32, y0: f32, x1: f32, y1: f32| {
        let r = Rect::from_min_max(p(x0, y0) - half, p(x1, y1) + half);
        g.rect_stroke(r, 1.5 * k, s, StrokeKind::Inside);
    };
    let fill = |x0: f32, y0: f32, x1: f32, y1: f32| {
        g.rect_filled(Rect::from_min_max(p(x0, y0) - half, p(x1, y1) + half), 0.0, color);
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
        slant(&[(9.8, 9.8), (14.0, 14.0)]);
    };
    match tool {
        Tool::Run => line(&[(4.5, 2.5), (13.0, 8.0), (4.5, 13.5), (4.5, 2.5)]),
        Tool::Terminal => {
            frame(1.5, 2.5, 14.5, 13.5);
            line(&[(4.5, 5.5), (7.0, 8.0), (4.5, 10.5)]);
            line(&[(8.5, 10.5), (11.5, 10.5)]);
        }
        Tool::NewFile => {
            page();
            line(&[(8.0, 6.5), (8.0, 11.5)]);
            line(&[(5.5, 9.0), (10.5, 9.0)]);
        }
        Tool::CloseFile => {
            page();
            slant(&[(6.0, 7.0), (10.0, 11.0)]);
            slant(&[(10.0, 7.0), (6.0, 11.0)]);
        }
        Tool::OpenFolder => {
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
        Tool::Save => {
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
        Tool::SaveAll => {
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
        Tool::Cut => {
            circle(4.3, 12.0, 2.0);
            circle(11.7, 12.0, 2.0);
            slant(&[(5.4, 10.3), (11.0, 1.5)]);
            slant(&[(10.6, 10.3), (5.0, 1.5)]);
        }
        Tool::Copy => {
            frame(5.5, 5.0, 13.5, 14.5);
            line(&[(5.5, 11.0), (2.5, 11.0), (2.5, 1.5), (10.5, 1.5), (10.5, 5.0)]);
        }
        Tool::Paste => {
            frame(2.5, 3.0, 13.5, 14.5);
            fill(5.5, 1.3, 10.5, 4.2);
            line(&[(5.5, 8.0), (10.5, 8.0)]);
            line(&[(5.5, 11.0), (10.5, 11.0)]);
        }
        Tool::Undo => {
            line(&[(5.5, 2.5), (2.5, 5.5), (5.5, 8.5)]);
            line(&[(2.5, 5.5), (9.5, 5.5)]);
            bend(9.5, 5.5, 13.0, 1.0);
            line(&[(9.5, 13.0), (5.5, 13.0)]);
        }
        Tool::Redo => {
            line(&[(10.5, 2.5), (13.5, 5.5), (10.5, 8.5)]);
            line(&[(13.5, 5.5), (6.5, 5.5)]);
            bend(6.5, 5.5, 13.0, -1.0);
            line(&[(6.5, 13.0), (10.5, 13.0)]);
        }
        Tool::Find => lens(),
        Tool::ZoomIn => {
            lens();
            line(&[(4.5, 6.5), (8.5, 6.5)]);
            line(&[(6.5, 4.5), (6.5, 8.5)]);
        }
        Tool::ZoomOut => {
            lens();
            line(&[(4.5, 6.5), (8.5, 6.5)]);
        }
        Tool::Replace => {
            line(&[(2.0, 5.0), (13.5, 5.0)]);
            line(&[(10.8, 2.3), (13.5, 5.0), (10.8, 7.7)]);
            line(&[(14.0, 11.0), (2.5, 11.0)]);
            line(&[(5.2, 8.3), (2.5, 11.0), (5.2, 13.7)]);
        }
        Tool::FindInFolder => {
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
            slant(&[(12.0, 11.5), (14.8, 14.3)]);
        }
        Tool::Indent | Tool::Outdent => {
            line(&[(2.0, 2.5), (14.0, 2.5)]);
            line(&[(8.0, 6.2), (14.0, 6.2)]);
            line(&[(8.0, 9.8), (14.0, 9.8)]);
            line(&[(2.0, 13.5), (14.0, 13.5)]);
            let (a, b) = if tool == Tool::Indent {
                (2.5, 5.2)
            } else {
                (5.2, 2.5)
            };
            line(&[(a, 5.3), (b, 8.0), (a, 10.7)]);
        }
        Tool::Comment => {
            slant(&[(3.5, 13.5), (7.5, 2.5)]);
            slant(&[(8.5, 13.5), (12.5, 2.5)]);
        }
        Tool::Bookmark => line(&[
            (4.0, 2.0),
            (12.0, 2.0),
            (12.0, 14.0),
            (8.0, 10.5),
            (4.0, 14.0),
            (4.0, 2.0),
        ]),
        Tool::PrevBookmark | Tool::NextBookmark => {
            line(&[
                (1.5, 2.0),
                (7.5, 2.0),
                (7.5, 14.0),
                (4.5, 11.0),
                (1.5, 14.0),
                (1.5, 2.0),
            ]);
            line(&[(12.0, 3.5), (12.0, 12.5)]);
            let (tip, back) = if tool == Tool::PrevBookmark {
                (3.5, 6.2)
            } else {
                (12.5, 9.8)
            };
            line(&[(9.6, back), (12.0, tip), (14.4, back)]);
        }
        Tool::Files => {
            line(&[
                (5.5, 1.5),
                (10.5, 1.5),
                (13.5, 4.5),
                (13.5, 11.5),
                (5.5, 11.5),
                (5.5, 1.5),
            ]);
            line(&[(10.5, 1.5), (10.5, 4.5), (13.5, 4.5)]);
            line(&[(5.5, 4.5), (2.5, 4.5), (2.5, 14.5), (10.5, 14.5), (10.5, 11.5)]);
        }
        Tool::Star => {
            let at = |i: i32| {
                let r = if i % 2 == 0 { 6.8 } else { 3.0 };
                let a = i as f32 / 10.0 * std::f32::consts::TAU;
                (8.0 + r * a.sin(), 8.5 - r * a.cos())
            };
            slant(&(0..=10).map(at).collect::<Vec<_>>());
        }
        Tool::Tabs => {
            frame(1.5, 2.5, 14.5, 13.5);
            line(&[(1.5, 6.0), (14.5, 6.0)]);
            line(&[(6.0, 2.5), (6.0, 6.0)]);
            line(&[(10.5, 2.5), (10.5, 6.0)]);
        }
        Tool::Outline => {
            for (x, y) in [(2.5, 3.0), (5.5, 8.0), (5.5, 13.0)] {
                line(&[(x, y), (x + 1.0, y)]);
                line(&[(x + 3.0, y), (14.0, y)]);
            }
        }
        Tool::Branch => {
            for (x, y) in [(4.5, 3.2), (4.5, 12.8), (11.8, 5.2)] {
                circle(x, y, 1.8);
            }
            line(&[(4.5, 5.0), (4.5, 11.0)]);
            slant(&[
                (11.8, 7.0),
                (11.3, 8.4),
                (10.0, 9.0),
                (6.4, 9.4),
                (5.0, 10.4),
                (4.5, 11.2),
            ]);
        }
        Tool::Sidebar => {
            frame(1.5, 2.5, 14.5, 13.5);
            line(&[(6.0, 2.5), (6.0, 13.5)]);
            line(&[(3.2, 5.5), (4.4, 5.5)]);
            line(&[(3.2, 8.0), (4.4, 8.0)]);
        }
        Tool::WordWrap => {
            line(&[(2.0, 3.0), (14.0, 3.0)]);
            line(&[(2.0, 7.5), (11.2, 7.5)]);
            bend(11.2, 7.5, 12.5, 1.0);
            line(&[(11.2, 12.5), (7.5, 12.5)]);
            line(&[(9.5, 10.5), (7.5, 12.5), (9.5, 14.5)]);
            line(&[(2.0, 12.5), (5.0, 12.5)]);
        }
        Tool::Whitespace => {
            line(&[(13.5, 2.0), (6.0, 2.0)]);
            bend(6.0, 2.0, 8.5, -1.0);
            line(&[(6.0, 8.5), (8.5, 8.5)]);
            line(&[(8.5, 2.0), (8.5, 14.0)]);
            line(&[(12.0, 2.0), (12.0, 14.0)]);
        }
        Tool::Guides => {
            line(&[(2.0, 2.5), (10.0, 2.5)]);
            line(&[(3.5, 5.0), (3.5, 11.5)]);
            line(&[(6.5, 6.2), (14.0, 6.2)]);
            line(&[(6.5, 9.8), (12.0, 9.8)]);
            line(&[(2.0, 13.5), (10.0, 13.5)]);
        }
        Tool::Filter => {
            slant(&[
                (1.8, 2.5),
                (14.2, 2.5),
                (9.5, 8.3),
                (9.5, 13.8),
                (6.5, 11.8),
                (6.5, 8.3),
                (1.8, 2.5),
                (14.2, 2.5),
            ]);
        }
        Tool::Record => {
            circle(8.0, 8.0, 6.0);
            ui.painter().circle_filled(p(8.0, 8.0), 3.2 * k, color);
        }
        Tool::PlayMacro => {
            line(&[(2.5, 3.0), (2.5, 13.0)]);
            slant(&[(5.5, 3.0), (13.5, 8.0), (5.5, 13.0), (5.5, 3.0), (13.5, 8.0)]);
        }
        Tool::Follow => {
            line(&[(2.0, 2.5), (14.0, 2.5)]);
            line(&[(2.0, 5.5), (10.0, 5.5)]);
            line(&[(8.0, 7.5), (8.0, 13.0)]);
            line(&[(5.0, 10.0), (8.0, 13.0), (11.0, 10.0)]);
            line(&[(2.0, 14.0), (5.0, 14.0)]);
            line(&[(11.0, 14.0), (14.0, 14.0)]);
        }
        Tool::Minimap => {
            frame(1.5, 2.5, 14.5, 13.5);
            for (y, x) in [(5.0, 13.0), (7.0, 12.0), (9.0, 13.0), (11.0, 11.5)] {
                line(&[(10.0, y), (x, y)]);
            }
        }
        Tool::Split => {
            frame(1.5, 2.5, 14.5, 13.5);
            line(&[(8.0, 2.5), (8.0, 13.5)]);
        }
        Tool::Pencil => {
            // Kenarları tam 45 derece.
            let body = [(2.2, 13.8), (3.0, 10.4), (10.9, 2.5), (13.5, 5.1), (5.6, 13.0)];
            let body = body.iter().map(|&(x, y)| free(x, y)).collect();
            g.add(Shape::closed_line(body, soft));
            slant(&[(8.8, 4.6), (11.4, 7.2)]);
        }
        Tool::TextAndPreview => {
            frame(1.5, 2.5, 14.5, 13.5);
            line(&[(8.0, 2.5), (8.0, 13.5)]);
            for (y, x) in [(5.6, 12.5), (8.0, 12.5), (10.4, 11.5)] {
                line(&[(10.0, y), (x, y)]);
            }
        }
        Tool::Tree => {
            line(&[(3.5, 2.0), (3.5, 12.5), (7.0, 12.5)]);
            line(&[(3.5, 7.0), (7.0, 7.0)]);
            line(&[(2.0, 2.5), (9.0, 2.5)]);
            line(&[(9.0, 7.0), (14.0, 7.0)]);
            line(&[(9.0, 12.5), (14.0, 12.5)]);
        }
        Tool::Send => {
            let plane = [(1.8, 7.2), (14.2, 1.8), (9.4, 14.2), (7.2, 9.0), (1.8, 7.2)];
            slant(&plane);
            slant(&[(7.2, 9.0), (14.2, 1.8)]);
        }
        Tool::Table => {
            frame(1.5, 2.5, 14.5, 13.5);
            line(&[(1.5, 6.0), (14.5, 6.0)]);
            line(&[(1.5, 9.5), (14.5, 9.5)]);
            line(&[(6.0, 2.5), (6.0, 13.5)]);
        }
        Tool::Eye => {
            let lid = |i: i32, side: f32| {
                let t = i as f32 / 20.0;
                free(
                    1.0 + 14.0 * t,
                    8.0 + side * 4.7 * (t * std::f32::consts::PI).sin(),
                )
            };
            let up = (0..=20).map(|i| lid(i, -1.0));
            let down = (1..20).rev().map(|i| lid(i, 1.0));
            g.add(Shape::closed_line(up.chain(down).collect(), soft));
            g.circle_filled(free(8.0, 8.0), 2.3 * k, color);
        }
        Tool::Compare => {
            frame(1.5, 2.0, 6.5, 14.0);
            frame(9.5, 2.0, 14.5, 14.0);
            for (x, y) in [(3.0, 5.0), (3.0, 11.0), (11.0, 5.0), (11.0, 8.0)] {
                line(&[(x, y), (x + 2.0, y)]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_cover_whole_pixels() {
        for ppp in [1.0, 1.25, 1.5, 1.75, 2.0, 3.0] {
            let (width, snap) = grid(ppp);
            for i in 0..200 {
                let v = i as f32 * 0.37;
                let edge = (snap(v) - width / 2.0) * ppp;
                assert!((edge - edge.round()).abs() < 0.01, "{ppp} {v}");
                assert!((snap(v) - v).abs() * ppp <= 0.51, "{ppp} {v}");
            }
        }
    }
}
