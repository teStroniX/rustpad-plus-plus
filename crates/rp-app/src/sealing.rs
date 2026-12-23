//! Şifreli belgeler: parola sorma, şifreleme ve şifreyi kaldırma.
use crate::app::App;
use crate::documents::{DocId, path_key};
use crate::files;
use crate::i18n::{T, fill};
use crate::jobs::{Fault, Msg};
use crate::prompts::Prompt;
use crate::vault::{self, Moved, Secret};
use age::secrecy::{ExposeSecret, SecretString};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Şifre işlemleri; parolalar yalnızca uygulama açıkken bellekte durur.
#[derive(Default)]
pub struct Sealing {
    /// Doğruluğu görülmüş parolalar; en son kullanılan başta.
    known: Vec<SecretString>,
    /// Süren şifreleme ve kaldırma işleri.
    pub running: usize,
    pub fields: Fields,
}

/// Parola penceresinin alanları.
#[derive(Default)]
pub struct Fields {
    pub text: String,
    pub again: String,
    pub show: bool,
    /// Odak ilk alana verildi.
    pub placed: bool,
}

/// `d.secret` ve yeni yazılan parola öne alınır; aynı parola iki kez denenmez.
fn merge(first: impl IntoIterator<Item = SecretString>, known: &[SecretString]) -> Vec<SecretString> {
    let mut out: Vec<SecretString> = vec![];
    for p in first.into_iter().chain(known.iter().cloned()) {
        if !out.iter().any(|o| o.expose_secret() == p.expose_secret()) {
            out.push(p);
        }
    }
    out
}

impl App {
    /// Belgenin içeriği için denenecek parolalar.
    pub fn passwords(&self, secret: Option<&Arc<Secret>>) -> Vec<SecretString> {
        merge(secret.map(|s| s.passphrase.clone()), &self.sealing.known)
    }

    /// Pencerede yazılan parola; alanlar boşalır.
    pub fn take_password(&mut self) -> SecretString {
        std::mem::take(&mut self.sealing.fields).text.into()
    }

    pub fn remember(&mut self, passphrase: &SecretString) {
        self.sealing.known = merge([passphrase.clone()], &self.sealing.known);
    }

    /// Belge parola istiyor; içeriği gelene dek yükleniyor görünür.
    pub fn ask_password(&mut self, id: DocId) {
        let Some(d) = self.ws.docs.get_mut(&id) else {
            return;
        };
        d.locked = true;
        let wrong = std::mem::take(&mut d.tried);
        self.prompts.push_back(Prompt::Unlock { doc: id, wrong });
    }

    /// Yazılan parolayı, bekleyen bütün belgelerde dener.
    pub fn unlock(&mut self, id: DocId, passphrase: SecretString) {
        let mut waiting = vec![id];
        self.prompts.retain(|p| match p {
            Prompt::Unlock { doc, .. } => {
                waiting.push(*doc);
                false
            }
            _ => true,
        });
        for w in waiting {
            let secret = self.ws.docs.get(&w).and_then(|d| d.secret.clone());
            let known = merge([passphrase.clone()], &self.passwords(secret.as_ref()));
            let Some(d) = self.ws.docs.get_mut(&w) else {
                continue;
            };
            d.locked = false;
            d.tried = w == id;
            if let Some(b) = d.backup.as_ref().filter(|_| !d.opened) {
                files::restore(&self.jobs, w, self.backup.file(&b.file), true, known);
            } else if let Some(p) = d.path.clone() {
                files::load(&self.jobs, d, p, d.encoding_manual, None, known);
            }
        }
    }

    pub fn cancel_unlock(&mut self, id: DocId) {
        let Some(d) = self.ws.docs.get_mut(&id) else {
            return;
        };
        d.locked = false;
        d.tried = false;
        self.sealing.fields = Fields::default();
        if d.opened {
            // Yeniden yükleme vazgeçildi; eldeki içerik kalır.
            d.loading = false;
            return;
        }
        // Kaydedilmemiş içerik silinmez, sonraki açılışta yeniden sorulur.
        self.backup.keep_unread(id);
        self.ws.remove_doc(id);
        self.show_active();
        self.backup.touch();
    }

    /// Şifreliyse şifresini kaldırır, değilse şifrelemek için parola sorar.
    pub fn toggle_seal(&mut self, path: PathBuf) {
        let open = self.ws.find_path(&path).and_then(|id| self.ws.docs.get(&id));
        if open.is_some_and(|d| d.loading || d.saving.is_some() || d.is_dirty()) {
            self.toasts.error(self.t(T::SealSaveFirst));
            return;
        }
        match vault::is_sealed_file(&path) {
            Ok(true) => self.start_seal(path, None, false),
            Ok(false) => self.prompts.push_back(Prompt::Seal { path }),
            Err(e) => self.seal_failed(&path, &e.into()),
        }
    }

    /// `seal` ise dosyayı `passphrase` ile şifreler; değilse şifresini kaldırır.
    pub fn start_seal(&mut self, path: PathBuf, passphrase: Option<SecretString>, seal: bool) {
        let open = self.ws.find_path(&path);
        let secret = open.and_then(|id| self.ws.docs.get(&id)?.secret.clone());
        let known = merge(passphrase.clone(), &self.passwords(secret.as_ref()));
        if let Some(d) = open.and_then(|id| self.ws.docs.get_mut(&id)) {
            if d.loading || d.saving.is_some() || d.is_dirty() {
                self.toasts.error(self.lang.t(T::SealSaveFirst));
                return;
            }
            // Bu sırada kaydetmek dosyayı eski haliyle yeniden oluştururdu.
            d.loading = true;
            d.sealing = true;
        }
        self.sealing.running += 1;
        let asked = passphrase.is_some();
        let failed = path.clone();
        self.jobs.spawn(
            move |_| {
                let result = match passphrase {
                    Some(p) if seal => vault::seal_file(&path, p),
                    _ => vault::unseal_file(&path, &known),
                };
                Msg::Sealed { path, asked, result }
            },
            move || Msg::Sealed {
                path: failed,
                asked,
                result: Err(Fault::Panic),
            },
        );
    }

    pub fn on_sealed(&mut self, path: PathBuf, asked: bool, result: Result<Moved, Fault>) {
        self.sealing.running -= 1;
        let key = path_key(&path);
        let mut docs = self.ws.docs.values_mut();
        let doc = docs.find(|d| d.sealing && d.path.as_deref().is_some_and(|p| path_key(p) == key));
        let mut stale = None;
        if let Some(d) = doc {
            d.loading = false;
            d.sealing = false;
            if let Ok(m) = &result {
                stale = (d.stamp != Some(m.before)).then_some(d.id);
                d.path = Some(m.to.clone());
                d.canonical = None;
                d.stamp = Some(m.after);
                d.secret.clone_from(&m.secret);
                d.alert = None;
                // Eski yedek şifresizdi.
                d.backup = None;
            }
        }
        match result {
            Ok(m) => {
                if let Some(s) = &m.secret {
                    self.remember(&s.passphrase);
                }
                if let Some(id) = stale {
                    self.reload(id, None);
                }
                let old = path.to_string_lossy();
                self.state.recent.retain(|r| !crate::settings::same_path(r, &old));
                self.state.add_recent(&m.to);
                let r = self.quick.renamed(&path, &m.to);
                self.quick_done(r);
                self.tree.refresh(&self.jobs);
                self.backup.touch();
                let text = if m.secret.is_some() {
                    T::Sealed
                } else {
                    T::Unsealed
                };
                let name = m.to.file_name().unwrap_or_default().to_string_lossy();
                self.toasts.info(fill(self.lang.t(text), &[&name]));
            }
            Err(Fault::Locked) => self.prompts.push_back(Prompt::Unseal { path, wrong: asked }),
            Err(e) => self.seal_failed(&path, &e),
        }
    }

    fn seal_failed(&mut self, path: &Path, e: &Fault) {
        let e = e.text(self.lang);
        let text = fill(self.t(T::SealFailed), &[&path.to_string_lossy(), &e]);
        self.toasts.error(text);
    }
}
