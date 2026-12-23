//! Canlı günlük takibi: dosyanın sonuna eklenenler kendiliğinden görünür.
use crate::app::App;
use crate::documents::{DiskAlert, DocId, DocKey, Document};
use crate::files;
use crate::i18n::T;
use rp_editor::EditSpan;
use rp_text::{Appended, FileStamp};

impl App {
    pub fn can_follow(&self, d: &Document) -> bool {
        d.stamp.is_some() && d.secret.is_none() && !d.is_dirty() && !d.loading && d.saving.is_none()
    }

    pub fn toggle_follow(&mut self) {
        let ready = self.ws.active_doc().is_some_and(|d| self.can_follow(d));
        let Some((tab, d)) = self.ws.active_mut() else {
            return;
        };
        if d.follow {
            d.follow = false;
            // Dosyası silinmiş içerik artık yalnızca buradadır.
            if d.alert == Some(DiskAlert::Deleted) {
                d.force_dirty();
            }
            return;
        }
        if !ready {
            return;
        }
        d.follow = true;
        tab.view.scroll_to_end();
        let (id, stale) = (d.id, d.alert.is_some());
        if stale {
            self.reload(id, None);
        }
    }

    /// Takip edilen dosya diskte değişti.
    pub fn on_followed(&mut self, id: DocId, now: Option<FileStamp>) {
        let Some(d) = self.ws.docs.get_mut(&id) else {
            return;
        };
        match (now, d.stamp) {
            // Günlük döndürülürken dosya kısa süre yok olabilir; geri gelince okunur.
            (None, _) => d.alert = Some(DiskAlert::Deleted),
            _ if d.growing => {}
            (Some(now), Some(old)) if now.len >= old.len && d.alert.is_none() => files::grow(&self.jobs, d),
            (Some(now), _) => {
                d.alert = Some(DiskAlert::Changed(now));
                self.reload(id, None);
            }
        }
    }

    pub fn on_grown(&mut self, key: DocKey, result: Option<Appended>) {
        let Some(d) = self.ws.docs.get_mut(&key.id) else {
            return;
        };
        d.growing = false;
        if d.key() != key || d.loading || d.saving.is_some() || d.is_dirty() {
            return;
        }
        let Some(a) = result else {
            return self.reload(key.id, None);
        };
        if a.text.is_empty() {
            d.stamp = Some(a.stamp);
            return;
        }
        let Ok(edit) = d.append(a) else {
            return self.reload(key.id, None);
        };
        let span = [EditSpan::from(&edit)];
        for t in self.ws.tabs_of(key.id) {
            let end = t.view.at_end();
            t.view.rebase_spans(&span);
            if end {
                t.view.scroll_to_end();
            }
        }
        self.find.on_edit(key, &span);
    }

    /// Etkin görünümün metni şu an değiştirilemez mi?
    pub fn is_read_only(&self) -> bool {
        self.ws
            .active()
            .is_some_and(|(t, d)| d.read_only() || t.filter.is_some())
            || self.macros.playing.is_some()
    }

    /// Takip ya da süzme açıksa kullanıcıya söyler ve `true` döndürür.
    pub fn refuse_edit(&mut self) -> bool {
        let loading = self.ws.active_doc().is_some_and(|d| d.loading);
        let refuse = !loading && self.is_read_only();
        if refuse {
            self.toasts.error(self.lang.t(T::ReadOnlyNow));
        }
        refuse
    }
}
