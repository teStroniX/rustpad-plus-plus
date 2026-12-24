//! Yeniden üretilebilir veriler. Görünüm kopyalanınca boş başlar.
use crate::EditorOptions;
use crate::brackets::BracketCache;
use crate::columns::Columns;
use crate::folds::HiddenKey;
use crate::geo::{Geo, WrapCache};
use crate::guides::GuideCache;
use crate::layout::LayoutCache;
use crate::metrics::Metrics;
use crate::minimap::MinimapCache;
use crate::paint::Frame;
use crate::rows::Hidden;
use crate::scrollbar::TickCache;
use rp_text::Snapshot;
use std::sync::Arc;

/// Kare başına iş sayaçları; testler bunların sınırlı kaldığını denetler.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub rows: usize,
    pub laid_bytes: usize,
}

#[derive(Default)]
pub struct Caches {
    metrics: Option<Arc<Metrics>>,
    pub columns: Columns,
    pub wraps: WrapCache,
    pub layouts: LayoutCache,
    pub frame: Frame,
    pub brackets: BracketCache,
    pub ticks: TickCache,
    pub guides: GuideCache,
    pub minimap: MinimapCache,
    pub stats: Stats,
    /// Şu an gizli olan satırlar; her düzenlemede yenilenir.
    pub hidden: Option<Arc<Hidden>>,
    pub hidden_key: Option<HiddenKey>,
}

impl Clone for Caches {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl std::fmt::Debug for Caches {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Caches").finish_non_exhaustive()
    }
}

impl Caches {
    /// Son karedeki satır yüksekliği.
    pub fn row_height(&self) -> Option<f32> {
        self.metrics.as_ref().map(|m| m.row_h)
    }
    pub fn metrics(&mut self, ctx: &egui::Context, o: &EditorOptions) -> Arc<Metrics> {
        let tab = o.tab_width.max(1);
        let style = (o.font_version, o.line_height);
        if let Some(m) = self
            .metrics
            .as_ref()
            .filter(|m| m.is_current(ctx, &o.font, tab, style))
        {
            return m.clone();
        }
        let m = Arc::new(Metrics::new(ctx, &o.font, tab, style));
        self.metrics = Some(m.clone());
        self.columns.begin_frame(tab);
        self.wraps = WrapCache::default();
        self.frame = Frame::default();
        m
    }

    pub fn begin_frame(&mut self, m: &Arc<Metrics>) {
        self.columns.begin_frame(m.tab);
        self.layouts.begin_frame(m);
        self.stats = Stats::default();
    }

    pub fn geo<'a>(&'a mut self, s: &'a Snapshot, m: &'a Metrics, wrap: Option<f64>) -> Geo<'a> {
        Geo {
            s,
            m,
            wrap,
            cols: &mut self.columns,
            wraps: &mut self.wraps,
            hidden: self.hidden.as_deref(),
        }
    }
}

#[cfg(test)]
impl Caches {
    pub fn text_left(&self) -> f32 {
        self.frame.text_left
    }
    /// Minimap ağı ve satır yerleşimi kurulum sayıları.
    pub fn builds(&self) -> (usize, usize) {
        (self.minimap.builds, self.layouts.builds)
    }
    pub fn ticks_len(&self) -> usize {
        self.ticks.len()
    }
}
