//! Büyük listeler için kaydırma çubuğu. egui'nin alanı konumu `f32` tuttuğundan milyonlarca
//! satırda kayar; burada konum `f64` satırdır.
use crate::theme;
use egui::{Id, Rect, Sense, Ui, pos2, vec2};

pub const BAR: f32 = 12.0;
const MIN_THUMB: f32 = 28.0;

/// `pos`u `total - page` içinde tutar ve sürüklenince değiştirir. Hepsi sığıyorsa görünmez.
pub fn bar(ui: &Ui, id: Id, track: Rect, vertical: bool, pos: &mut f64, page: f64, total: f64) {
    let max = (total - page).max(0.0);
    *pos = pos.clamp(0.0, max);
    if max <= 0.0 {
        return;
    }
    let p = theme::of(ui);
    let length = if vertical { track.height() } else { track.width() };
    let thumb = ((f64::from(length) * page / total) as f32).max(MIN_THUMB.min(length / 2.0));
    let free = (length - thumb).max(1.0);
    let r = ui.interact(track, id, Sense::click_and_drag());
    if let Some(at) = r.interact_pointer_pos().filter(|_| r.dragged() || r.clicked()) {
        let along = if vertical {
            at.y - track.top()
        } else {
            at.x - track.left()
        };
        // Tutulan nokta tutamağın neresindeyse orada kalır; boşluğa basılınca ortasına gelir.
        let grab = ui.data_mut(|d| {
            let start = free * (*pos / max) as f32;
            if r.drag_started() || r.clicked() {
                let inside = (start..start + thumb).contains(&along);
                d.insert_temp(id, if inside { along - start } else { thumb / 2.0 });
            }
            d.get_temp(id).unwrap_or(thumb / 2.0)
        });
        *pos = f64::from(((along - grab) / free).clamp(0.0, 1.0)) * max;
    }
    let start = free * (*pos / max) as f32;
    let (at, size) = if vertical {
        (
            pos2(track.left() + 2.0, track.top() + start),
            vec2(BAR - 4.0, thumb),
        )
    } else {
        (
            pos2(track.left() + start, track.top() + 2.0),
            vec2(thumb, BAR - 4.0),
        )
    };
    let color = if r.hovered() || r.dragged() {
        p.weak
    } else {
        p.pressed
    };
    ui.painter()
        .rect_filled(Rect::from_min_size(at, size), 4.0, color);
}
