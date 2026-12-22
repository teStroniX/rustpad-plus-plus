//! Parolayla şifreli dosyalar. Biçim, açık `age` standardıdır; dosyalar `age` aracıyla da açılır.
use crate::jobs::Fault;
use age::secrecy::{ExposeSecret, SecretString};
use age::{DecryptError, pq, scrypt};
use rp_text::{FileError, FileStamp};
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const HEADER: &[u8] = b"age-encryption.org/v1\n";
/// Şifreli yedeğin başı; ardından sarılı anahtarın boyu (4 bayt), anahtar ve içerik gelir.
const BACKUP: &[u8] = b"rustpad-sealed-backup/1\n";
/// İçerik bellekte şifrelenir ve çözülür.
pub const MAX_SEALED: u64 = 256 * 1024 * 1024;
/// scrypt işi: 2^17 (128 MB, yarım saniye kadar).
const WORK: u8 = if cfg!(test) { 4 } else { 17 };
/// Yabancı bir dosya bundan çok bellek (1 GB) isteyemez.
const MAX_WORK: u8 = 20;

/// Bir belgenin parolası ve yedeklerinin anahtarı.
///
/// Paroladan anahtar üretmek bilerek yavaştır. Yedek birkaç saniyede bir yazıldığından, içeriği
/// rastgele bir anahtarla şifrelenir; o anahtar bir kez parolayla sarılır.
pub struct Secret {
    pub passphrase: SecretString,
    key: pq::Identity,
    wrapped: Vec<u8>,
}

impl Secret {
    /// Yavaştır; arka planda çağrılır.
    pub fn new(passphrase: SecretString) -> Result<Arc<Self>, Fault> {
        let key = pq::Identity::generate();
        let wrapped = seal(&passphrase, key.to_string().expose_secret().as_bytes())?;
        Ok(Arc::new(Self {
            passphrase,
            key,
            wrapped,
        }))
    }
    pub fn seal_backup(&self, plain: &[u8]) -> io::Result<Vec<u8>> {
        let body = age::encrypt(&self.key.to_public(), plain).map_err(io::Error::other)?;
        let mut out = BACKUP.to_vec();
        out.extend((self.wrapped.len() as u32).to_le_bytes());
        out.extend(&self.wrapped);
        out.extend(body);
        Ok(out)
    }
}

pub fn is_sealed(head: &[u8]) -> bool {
    head.starts_with(HEADER)
}

pub fn is_sealed_backup(head: &[u8]) -> bool {
    head.starts_with(BACKUP)
}

/// Dosyanın yalnızca başına bakar.
pub fn is_sealed_file(path: &Path) -> io::Result<bool> {
    let mut head = Vec::with_capacity(HEADER.len());
    File::open(path)?
        .take(HEADER.len() as u64)
        .read_to_end(&mut head)?;
    Ok(is_sealed(&head))
}

pub fn seal(passphrase: &SecretString, plain: &[u8]) -> Result<Vec<u8>, Fault> {
    let mut to = scrypt::Recipient::new(passphrase.clone());
    to.set_work_factor(WORK);
    age::encrypt(&to, plain).map_err(|e| io::Error::other(e).into())
}

/// Bilinen parolaları sırayla dener; açanı da döndürür.
pub fn unseal(sealed: &[u8], known: &[SecretString]) -> Result<(Vec<u8>, SecretString), Fault> {
    // Parolayla değil, anahtarla şifrelenmiş dosya hiçbir parolayla açılmaz.
    let header = age::Decryptor::new(sealed).map_err(|_| Fault::Damaged)?;
    if !header.is_scrypt() {
        return Err(Fault::Damaged);
    }
    for p in known {
        let mut id = scrypt::Identity::new(p.clone());
        id.set_max_work_factor(MAX_WORK);
        match age::decrypt(&id, sealed) {
            Ok(plain) => return Ok((plain, p.clone())),
            Err(DecryptError::KeyDecryptionFailed | DecryptError::NoMatchingKeys) => {}
            Err(DecryptError::DecryptionFailed) => {}
            Err(_) => return Err(Fault::Damaged),
        }
    }
    Err(Fault::Locked)
}

pub fn unseal_backup(sealed: &[u8], known: &[SecretString]) -> Result<(Vec<u8>, Arc<Secret>), Fault> {
    let split = || {
        let (len, rest) = sealed.strip_prefix(BACKUP)?.split_first_chunk::<4>()?;
        rest.split_at_checked(u32::from_le_bytes(*len) as usize)
    };
    let (wrapped, body) = split().ok_or(Fault::Damaged)?;
    let (key, passphrase) = unseal(wrapped, known)?;
    let key: pq::Identity = std::str::from_utf8(&key)
        .ok()
        .and_then(|k| k.parse().ok())
        .ok_or(Fault::Damaged)?;
    let plain = age::decrypt(&key, body).map_err(|_| Fault::Damaged)?;
    let wrapped = wrapped.to_vec();
    Ok((
        plain,
        Arc::new(Secret {
            passphrase,
            key,
            wrapped,
        }),
    ))
}

pub fn read_limited(path: &Path) -> Result<(Vec<u8>, FileStamp), Fault> {
    let mut f = File::open(path)?;
    let m = f.metadata()?;
    if m.len() > MAX_SEALED + MAX_SEALED / 1000 {
        return Err(Fault::TooLarge);
    }
    let mut bytes = Vec::with_capacity(m.len() as usize);
    f.read_to_end(&mut bytes)?;
    let modified = m.modified().ok();
    Ok((
        bytes,
        FileStamp {
            len: m.len(),
            modified,
        },
    ))
}

/// `notlar.txt` -> `notlar.txt.age`
pub fn sealed_path(path: &Path) -> PathBuf {
    let mut p = OsString::from(path);
    p.push(".age");
    p.into()
}

/// `.age` uzantısı atılmış yol; uzantı yoksa aynısı. Dil ve komut bu ada göre seçilir.
pub fn plain_path(path: &Path) -> &Path {
    let sealed = |t: &&str| t.to_ascii_lowercase().ends_with(".age");
    let named = path.file_name().is_some_and(|n| n.len() > 4);
    match path.to_str().filter(sealed) {
        Some(t) if named => Path::new(&t[..t.len() - 4]),
        _ => path,
    }
}

/// Şifrelenen ya da şifresi kaldırılan dosya.
pub struct Moved {
    pub to: PathBuf,
    /// Yazmadan önceki dosyanın damgası; belge bundan farklı bir hali gösteriyorsa yenilenir.
    pub before: FileStamp,
    pub after: FileStamp,
    /// `None`: artık şifresiz.
    pub secret: Option<Arc<Secret>>,
}

/// Dosyayı şifreler ve şifresiz aslını siler. Asıl dosya, şifreli kopya diskten geri okunup
/// açılmadan silinmez; hata halinde olduğu gibi kalır.
pub fn seal_file(path: &Path, passphrase: SecretString) -> Result<Moved, Fault> {
    let (plain, before) = read_own(path)?;
    if is_sealed(&plain) {
        return Err(Fault::Exists(path.to_string_lossy().into_owned()));
    }
    let secret = Secret::new(passphrase)?;
    let sealed = seal(&secret.passphrase, &plain)?;
    let to = sealed_path(path);
    let after = replace(path, before, &to, &sealed, |back| {
        let known = std::slice::from_ref(&secret.passphrase);
        unseal(back, known).is_ok_and(|(p, _)| p == plain)
    })?;
    Ok(Moved {
        to,
        before,
        after,
        secret: Some(secret),
    })
}

/// Dosyanın şifresini kaldırır; `.age` uzantısı da kalkar.
pub fn unseal_file(path: &Path, known: &[SecretString]) -> Result<Moved, Fault> {
    let (sealed, before) = read_own(path)?;
    let (plain, _) = unseal(&sealed, known)?;
    let to = plain_path(path).to_path_buf();
    let after = if to == path {
        rp_text::save_bytes(&plain, path, Some(before))?
    } else {
        replace(path, before, &to, &plain, |back| back == plain)?
    };
    Ok(Moved {
        to,
        before,
        after,
        secret: None,
    })
}

/// Bağ silinince gösterdiği dosya şifresiz kalırdı; yalnızca dosyanın kendisi kabul edilir.
fn read_own(path: &Path) -> Result<(Vec<u8>, FileStamp), Fault> {
    if std::fs::symlink_metadata(path)?.is_symlink() {
        return Err(io::Error::from(ErrorKind::Unsupported).into());
    }
    read_limited(path)
}

/// `to` dosyasını oluşturur, diskten okuyup denetler, sonra `from` dosyasını siler.
fn replace(
    from: &Path,
    before: FileStamp,
    to: &Path,
    bytes: &[u8],
    verify: impl FnOnce(&[u8]) -> bool,
) -> Result<FileStamp, Fault> {
    let mut f = match File::create_new(to) {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            return Err(Fault::Exists(to.to_string_lossy().into_owned()));
        }
        Err(e) => return Err(e.into()),
    };
    let done = (|| {
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        if !verify(&std::fs::read(to)?) {
            return Err(Fault::Damaged);
        }
        let after = FileStamp::of(to)?;
        // Bu sırada başka program yazdıysa yeni hali silinmesin.
        if FileStamp::of(from)? != before {
            return Err(FileError::Changed.into());
        }
        std::fs::remove_file(from)?;
        Ok(after)
    })();
    if done.is_err() {
        let _ = std::fs::remove_file(to);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pass(s: &str) -> SecretString {
        SecretString::from(s.to_owned())
    }

    #[test]
    fn seals_and_opens_with_any_known_password() {
        let sealed = seal(&pass("doğru şifre"), "gizli ğüş".as_bytes()).unwrap();
        assert!(is_sealed(&sealed));
        assert!(!String::from_utf8_lossy(&sealed).contains("gizli"));
        let (plain, used) = unseal(&sealed, &[pass("yanlış"), pass("doğru şifre")]).unwrap();
        assert_eq!(plain, "gizli ğüş".as_bytes());
        assert_eq!(used.expose_secret(), "doğru şifre");
        assert!(matches!(unseal(&sealed, &[pass("yanlış")]), Err(Fault::Locked)));
        assert!(matches!(unseal(&sealed, &[]), Err(Fault::Locked)));
        let mut bad = sealed.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(unseal(&bad, &[pass("doğru şifre")]).is_err());
        assert!(matches!(
            unseal(b"age-encryption.org/v1\nx", &[]),
            Err(Fault::Damaged)
        ));
        // Aynı içerik her seferinde farklı şifrelenir.
        assert_ne!(
            sealed,
            seal(&pass("doğru şifre"), "gizli ğüş".as_bytes()).unwrap()
        );
    }

    /// `age` aracının ürettiği türden: gerçek iş çarpanıyla şifreli dosya.
    #[test]
    fn opens_a_file_with_the_standard_work_factor() {
        let mut to = scrypt::Recipient::new(pass("p"));
        to.set_work_factor(15);
        let sealed = age::encrypt(&to, b"x").unwrap();
        assert_eq!(unseal(&sealed, &[pass("p")]).unwrap().0, b"x");
        let key = pq::Identity::generate();
        let other = age::encrypt(&key.to_public(), b"x").unwrap();
        assert!(matches!(unseal(&other, &[pass("p")]), Err(Fault::Damaged)));
    }

    #[test]
    fn backup_needs_the_password() {
        let s = Secret::new(pass("p")).unwrap();
        let b = s.seal_backup(b"taslak").unwrap();
        assert!(is_sealed_backup(&b) && !b.windows(6).any(|w| w == b"taslak"));
        assert!(matches!(unseal_backup(&b, &[pass("q")]), Err(Fault::Locked)));
        let (plain, again) = unseal_backup(&b, &[pass("p")]).unwrap();
        assert_eq!(plain, b"taslak");
        let b2 = again.seal_backup(b"iki").unwrap();
        assert_eq!(unseal_backup(&b2, &[pass("p")]).unwrap().0, b"iki");
        assert!(unseal_backup(&b[..40], &[pass("p")]).is_err());
    }

    #[test]
    fn file_is_replaced_only_when_safe() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.txt");
        std::fs::write(&p, "gizli").unwrap();
        let m = seal_file(&p, pass("p")).unwrap();
        assert_eq!(m.to, dir.path().join("a.txt.age"));
        assert!(!p.exists() && is_sealed_file(&m.to).unwrap());
        // Yanlış parola ve var olan hedef hiçbir şeyi değiştirmez.
        assert!(matches!(unseal_file(&m.to, &[pass("q")]), Err(Fault::Locked)));
        std::fs::write(&p, "başka").unwrap();
        assert!(matches!(unseal_file(&m.to, &[pass("p")]), Err(Fault::Exists(_))));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "başka");
        assert!(matches!(seal_file(&p, pass("p")), Err(Fault::Exists(_))));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "başka");
        std::fs::remove_file(&p).unwrap();
        assert_eq!(unseal_file(&m.to, &[pass("p")]).unwrap().to, p);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "gizli");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        // Uzantısı değiştirilmiş şifreli dosya yerinde açılır.
        let m = seal_file(&p, pass("p")).unwrap();
        let odd = dir.path().join("b.dat");
        std::fs::rename(&m.to, &odd).unwrap();
        assert_eq!(unseal_file(&odd, &[pass("p")]).unwrap().to, odd);
        assert_eq!(std::fs::read_to_string(&odd).unwrap(), "gizli");
    }

    #[test]
    fn names() {
        for (path, plain) in [
            ("a/x.py.age", "a/x.py"),
            ("x.AGE", "x"),
            ("x.py", "x.py"),
            ("a/.age", "a/.age"),
        ] {
            assert_eq!(plain_path(Path::new(path)), Path::new(plain), "{path}");
        }
    }
}
