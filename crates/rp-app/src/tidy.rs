//! Kaydetmeden hemen önce yapılan düzeltmeler: biçimlendirme, satır sonu boşlukları, son satır.
use crate::app::App;
use crate::documents::DocId;
use rp_ops::{Op, OpError, Syntax};
use rp_syntax::Language;
use std::path::Path;

/// Bundan büyük belge olduğu gibi kaydedilir; düzeltme arayüzü bekletirdi.
pub const TIDY_LIMIT: usize = 4 << 20;

impl App {
    /// `path` belgenin yazılacağı yoldur. Düzeltmeler geri alınabilir düzenlemelerdir; biçimlendirme
    /// başarısızsa içerik olduğu gibi kaydedilir.
    pub(crate) fn tidy(&mut self, id: DocId, path: &Path) {
        let s = &self.settings;
        let Some(d) = self.ws.docs.get(&id).filter(|d| !d.loading) else {
            return;
        };
        let text = d.buffer.snapshot();
        if !text.index_ready() || text.len() > TIDY_LIMIT {
            return;
        }
        let known = d.language_manual || d.path.as_deref() == Some(path);
        let language = if known {
            d.hl.language()
        } else {
            rp_syntax::detect(Some(crate::vault::plain_path(path)), "")
        };
        let mut ops = vec![];
        if s.format.on_save && Syntax::of_language(language.name).is_some_and(|x| s.format.types.has(x)) {
            ops.push(Op::Format);
        }
        // Markdown'da satır sonundaki iki boşluk satırı böler.
        if s.trim_on_save && language.name != "Markdown" {
            ops.push(Op::TrimTrailing);
        }
        if s.final_newline {
            ops.push(Op::FinalNewline);
        }
        if !ops.is_empty() {
            self.with_active(id, |app| {
                ops.into_iter().for_each(|op| app.tidy_with(op, language))
            });
        }
    }

    /// Belge bu sırada etkinmiş gibi çalışır; düzenlemeler ve konumlar etkin görünüm üzerinden yürür.
    fn with_active(&mut self, id: DocId, run: impl FnOnce(&mut Self)) {
        let own = self.ws.focused;
        let mut panes = vec![own];
        panes.extend((0..self.ws.panes.len()).filter(|p| *p != own));
        let at = panes
            .into_iter()
            .find_map(|p| Some((p, self.ws.panes[p].position(id)?)));
        let Some((pane, tab)) = at else { return };
        let shown = std::mem::replace(&mut self.ws.panes[pane].active, tab);
        self.ws.focused = pane;
        run(self);
        self.ws.focused = own;
        self.ws.panes[pane].active = shown;
    }

    fn tidy_with(&mut self, op: Op, language: Language) {
        let Some((tab, doc)) = self.ws.active() else {
            return;
        };
        let ctx = self.op_context(op, doc, language);
        let selections = tab.view.selections().to_vec();
        match rp_ops::apply_whole(op, &doc.buffer.snapshot(), &selections, &ctx) {
            Ok(c) if !c.edits.is_empty() => _ = self.apply_edits(&c.edits, c.selections),
            Ok(_) => {}
            Err(e @ OpError::Syntax(_)) => self.op_error(&e),
            Err(_) => {}
        }
    }
}
