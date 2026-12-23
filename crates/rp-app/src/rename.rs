//! Açık dosyanın diskteki adını değiştirme.
use crate::app::App;
use crate::documents::{DocId, path_key};
use crate::i18n::{T, fill};
use crate::jobs::Fault;
use rp_text::FileStamp;
use std::io::ErrorKind;
use std::path::Path;

/// Yeni adın yazıldığı pencere.
pub struct Renaming {
    pub doc: DocId,
    pub name: String,
    pub error: Option<String>,
    /// Ad seçilip odak verildi.
    pub placed: bool,
}

/// Uzantısız bölümün karakter sayısı; pencere açılınca yalnız o seçilir.
pub fn stem_len(name: &str) -> usize {
    let stem = Path::new(name).file_stem().unwrap_or_default();
    stem.to_string_lossy().chars().count()
}

/// Ad tek bir dosyayı mı gösteriyor? Klasör değiştiren ya da sistemin başka anlam yüklediği
/// adlar (`..`, Windows'ta `a:b`) kabul edilmez.
fn is_valid(name: &str) -> bool {
    let banned = if cfg!(windows) { r#"<>:"/\|?*"# } else { "/" };
    !name.is_empty()
        && !matches!(name, "." | "..")
        && !(cfg!(windows) && name.ends_with('.'))
        && !name.chars().any(|c| c.is_control() || banned.contains(c))
}

/// Yalnız harf büyüklüğü değişen ad, harf ayırmayan sistemlerde aynı dosyayı gösterir.
fn is_same_file(a: &Path, b: &Path) -> bool {
    let lower = |p: &Path| p.to_string_lossy().to_lowercase();
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    lower(a) == lower(b) && real(a).is_some() && real(a) == real(b)
}

/// Dosyayı taşır; var olan başka bir dosyanın üzerine yazmaz.
fn move_file(from: &Path, to: &Path) -> Result<(), Fault> {
    match std::fs::symlink_metadata(to) {
        Ok(_) if !is_same_file(from, to) => return Err(Fault::Exists(to.to_string_lossy().into_owned())),
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    Ok(std::fs::rename(from, to)?)
}

impl App {
    pub fn open_rename(&mut self) {
        let Some(d) = self.ws.active_doc() else { return };
        if let Some(name) = d.file_name().filter(|_| self.can_rename(d.id)) {
            self.renaming = Some(Renaming {
                doc: d.id,
                name,
                error: None,
                placed: false,
            });
        }
    }

    /// Yazma sürerken ad değişirse dosya eski adıyla yeniden oluşurdu.
    pub fn can_rename(&self, id: DocId) -> bool {
        let doc = self.ws.docs.get(&id);
        doc.is_some_and(|d| d.path.is_some() && !d.loading && d.saving.is_none())
    }

    /// Pencere kapanabilirse `None`, yoksa gösterilecek hata.
    pub fn rename(&mut self, id: DocId, name: &str) -> Option<String> {
        if !self.can_rename(id) {
            return Some(self.t(T::RenameBusy).to_owned());
        }
        let from = self.ws.docs.get(&id)?.path.clone()?;
        let name = name.trim();
        if from.file_name().is_some_and(|n| n.to_string_lossy() == name) {
            return None;
        }
        if !is_valid(name) {
            return Some(self.t(T::RenameInvalid).to_owned());
        }
        let to = from.with_file_name(name);
        match self.rename_to(id, &from, &to) {
            Ok(()) => None,
            Err(e) => {
                let e = e.text(self.lang);
                Some(fill(self.t(T::RenameFailed), &[&e]))
            }
        }
    }

    fn rename_to(&mut self, id: DocId, from: &Path, to: &Path) -> Result<(), Fault> {
        // Aynı yola kaydedilecek ama henüz oluşturulmamış bir sekme de olabilir.
        if self.ws.find_path(to).is_some_and(|o| o != id) {
            return Err(Fault::Exists(to.to_string_lossy().into_owned()));
        }
        let Some(d) = self.ws.docs.get_mut(&id) else {
            return Ok(());
        };
        // Damgası olmayan dosya henüz diskte yoktur; yalnızca yolu değişir.
        if let Some(stamp) = d.stamp {
            let before = FileStamp::of(from)?;
            move_file(from, to)?;
            // Dışarıda değişmiş dosyanın uyarısı kaybolmasın.
            if stamp == before {
                d.stamp = FileStamp::of(to).ok().or(d.stamp);
            }
        }
        d.path = Some(to.to_path_buf());
        d.canonical = None;
        let kind = |p: &Path| p.extension().map(|e| e.to_ascii_lowercase());
        if kind(from) != kind(to) {
            d.reset_language();
        }
        let old = path_key(from);
        self.closed.retain(|p| path_key(p) != old);
        if d.stamp.is_some() {
            let old = from.to_string_lossy();
            self.state.recent.retain(|r| !crate::settings::same_path(r, &old));
            self.state.add_recent(to);
        }
        let r = self.quick.renamed(from, to);
        self.quick_done(r);
        self.tree.refresh(&self.jobs);
        self.backup.touch();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        for ok in ["a.txt", "çok uzun ad", ".gitignore", "a.b.c"] {
            assert!(is_valid(ok), "{ok}");
        }
        for bad in ["", ".", "..", "a/b", "../a", "a\nb"] {
            assert!(!is_valid(bad), "{bad}");
        }
        assert_eq!(is_valid("a:b"), !cfg!(windows));
        assert_eq!(is_valid(r"a\b"), !cfg!(windows));
        assert_eq!(
            [stem_len("şey.txt"), stem_len(".env"), stem_len("a.tar.gz")],
            [3, 4, 5]
        );
    }

    #[test]
    fn moving_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let p = |n: &str| dir.path().join(n);
        std::fs::write(p("a.txt"), "a").unwrap();
        std::fs::write(p("b.txt"), "b").unwrap();
        assert!(matches!(
            move_file(&p("a.txt"), &p("b.txt")),
            Err(Fault::Exists(_))
        ));
        assert_eq!(std::fs::read_to_string(p("b.txt")).unwrap(), "b");
        // Yalnız harf büyüklüğü.
        move_file(&p("a.txt"), &p("A.txt")).unwrap();
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert!(
            names.contains(&"A.txt".to_owned()) && names.len() == 2,
            "{names:?}"
        );
    }
}
