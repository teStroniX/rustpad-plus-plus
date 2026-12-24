//! Hangi dosya türlerinin çift tıklanınca Rustpad++ ile açılacağı.
#[cfg(windows)]
pub use list::{Family, Name, OTHER, TEXT};
#[cfg(windows)]
pub use windows::{Row, Store, is_sample};

#[cfg(windows)]
mod windows {
    use super::{Family, OTHER, TEXT};
    use crate::i18n::Lang;
    use std::io;
    use std::path::{Path, PathBuf};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    };
    use windows_sys::Win32::UI::Shell::{
        ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_FRIENDLYAPPNAME, AssocQueryStringW, SEE_MASK_FLAG_NO_UI,
        SEE_MASK_INVOKEIDLIST, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, SHELLEXECUTEINFOW,
        ShellExecuteExW, ShellExecuteW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    // Kurulum betiği aynı adları kullanır ve kaldırırken temizler.
    const PROG_ID: &str = "RustpadPlusPlus.File";
    const APP: &str = "Rustpad++";
    const SAMPLES: &str = "rustpad-file-type";

    /// Bir ailenin şu anki durumu.
    pub struct Row {
        pub family: &'static Family,
        /// Değiştirilebilen türlerin tümü bizde.
        pub on: bool,
        /// Kullanıcının Windows'ta seçmediği, buradan değiştirilebilen tür var.
        pub free: bool,
        /// Kullanıcının Windows'ta başka uygulama seçtiği türler; onları yalnızca Windows değiştirir.
        pub locked: Vec<&'static str>,
        /// Bizde olmayan türleri açan uygulamalar.
        pub apps: Vec<String>,
    }

    /// Kullanıcının kayıt bölümü; testler ayrı bir kök kullanır.
    pub struct Store {
        root: String,
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn done(code: u32) -> io::Result<()> {
        match code {
            ERROR_SUCCESS => Ok(()),
            c => Err(io::Error::from_raw_os_error(c as i32)),
        }
    }

    impl Store {
        pub fn system() -> Self {
            Self::at(if cfg!(test) {
                format!("Software\\RustpadPlusPlusTest\\{}", std::process::id())
            } else {
                "Software".to_owned()
            })
        }

        pub(super) fn at(root: String) -> Self {
            Self { root }
        }

        /// Boş ad, anahtarın varsayılan değeridir.
        pub(super) fn get(&self, path: &str, name: &str) -> Option<String> {
            let (path, name) = (wide(&format!("{}\\{path}", self.root)), wide(name));
            let mut buf = [0u16; 512];
            let mut size = size_of_val(&buf) as u32;
            // SAFETY: Metinler sıfırla biter; tampon ve boyutu çağrı boyunca geçerlidir.
            let code = unsafe {
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    path.as_ptr(),
                    name.as_ptr(),
                    RRF_RT_REG_SZ,
                    null_mut(),
                    buf.as_mut_ptr().cast(),
                    &mut size,
                )
            };
            let text = &buf[..(size as usize / 2).min(buf.len())];
            let text = String::from_utf16_lossy(text);
            let text = text.trim_end_matches('\0');
            (code == ERROR_SUCCESS && !text.is_empty()).then(|| text.to_owned())
        }

        pub(super) fn put(&self, path: &str, name: &str, value: &str) -> io::Result<()> {
            let (path, name) = (wide(&format!("{}\\{path}", self.root)), wide(name));
            let value = wide(value);
            // SAFETY: Metinler sıfırla biter ve çağrı boyunca yaşar; boyut bayt olarak verilir.
            done(unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    path.as_ptr(),
                    name.as_ptr(),
                    REG_SZ,
                    value.as_ptr().cast(),
                    (value.len() * 2) as u32,
                )
            })
        }

        fn remove(&self, path: &str, name: &str) -> io::Result<()> {
            let (path, name) = (wide(&format!("{}\\{path}", self.root)), wide(name));
            // SAFETY: Metinler sıfırla biter ve çağrı boyunca yaşar.
            match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, path.as_ptr(), name.as_ptr()) } {
                ERROR_FILE_NOT_FOUND => Ok(()),
                c => done(c),
            }
        }

        /// Kullanıcının Windows'ta kendisinin seçtiği uygulama. Programlar değiştiremez.
        fn choice(&self, ext: &str) -> Option<String> {
            let path = format!("Microsoft\\Windows\\CurrentVersion\\Explorer\\FileExts\\{ext}\\UserChoice");
            self.get(&path, "ProgId")
        }

        pub fn rows(&self, families: &'static [Family]) -> Vec<Row> {
            families.iter().map(|f| self.row(f)).collect()
        }

        fn row(&self, family: &'static Family) -> Row {
            let mut r = Row {
                family,
                on: true,
                free: false,
                locked: vec![],
                apps: vec![],
            };
            for ext in family.types.split(' ') {
                let choice = self.choice(ext);
                let ours = match &choice {
                    Some(c) => c == PROG_ID || c.eq_ignore_ascii_case("Applications\\rustpad.exe"),
                    None => self.get(&format!("Classes\\{ext}"), "").as_deref() == Some(PROG_ID),
                };
                if choice.is_none() {
                    r.free = true;
                    r.on &= ours;
                } else if !ours {
                    r.locked.push(ext);
                }
                if !ours && let Some(app) = app_name(ext).filter(|a| !r.apps.contains(a)) {
                    r.apps.push(app);
                }
            }
            // Hepsi Windows'ta seçilmişse açık sayılması için bizde olmaları gerekir.
            r.on &= r.free || r.locked.is_empty();
            r
        }

        /// Uygulamayı Windows'a tanıtır: "Birlikte aç" ve Ayarlar'daki uygulama listesi.
        pub fn register(&self, lang: Lang) -> io::Result<()> {
            use crate::i18n::T;
            let exe = std::env::current_exe()?;
            let exe = exe.display();
            let class = format!("Classes\\{PROG_ID}");
            self.put(&class, "", lang.t(T::TypeOwn))?;
            self.put(&format!("{class}\\DefaultIcon"), "", &format!("\"{exe}\",0"))?;
            let command = format!("\"{exe}\" \"%1\"");
            self.put(&format!("{class}\\shell\\open\\command"), "", &command)?;
            let caps = "RustpadPlusPlus\\Capabilities";
            self.put(caps, "ApplicationName", APP)?;
            self.put(caps, "ApplicationDescription", lang.t(T::TypeAbout))?;
            for ext in TEXT.iter().chain(OTHER).flat_map(|f| f.types.split(' ')) {
                self.put(&format!("{caps}\\FileAssociations"), ext, PROG_ID)?;
                self.put(&format!("Classes\\{ext}\\OpenWithProgids"), PROG_ID, "")?;
            }
            self.put("RegisteredApplications", APP, &format!("{}\\{caps}", self.root))
        }

        /// Ailelerin değiştirilebilen türlerini üstlenir ya da önceki uygulamaya bırakır.
        pub fn set<'a>(
            &self,
            families: impl IntoIterator<Item = &'a Family>,
            on: bool,
            lang: Lang,
        ) -> io::Result<()> {
            if on {
                self.register(lang)?;
            }
            // Kurulum betiği güncellemede yeniden sormasın.
            self.put("RustpadPlusPlus", "Default", if on { "yes" } else { "no" })?;
            for ext in families.into_iter().flat_map(|f| f.types.split(' ')) {
                let class = format!("Classes\\{ext}");
                let now = self.get(&class, "");
                let ours = now.as_deref() == Some(PROG_ID);
                if on && !ours && self.choice(ext).is_none() {
                    match now {
                        Some(before) => self.put("RustpadPlusPlus\\Before", ext, &before)?,
                        None => self.remove("RustpadPlusPlus\\Before", ext)?,
                    }
                    self.put(&class, "", PROG_ID)?;
                } else if !on && ours {
                    match self.get("RustpadPlusPlus\\Before", ext) {
                        Some(before) => self.put(&class, "", &before)?,
                        None => self.remove(&class, "")?,
                    }
                }
            }
            if !cfg!(test) {
                // SAFETY: Bu bildirim ek veri istemez.
                unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, null(), null()) };
            }
            Ok(())
        }

        /// Windows'un bu tür için uygulama seçme penceresini, olmazsa Ayarlar sayfasını açar.
        /// Seçimi yalnızca kullanıcı yapabilir; Windows başkasının yazdığını geçersiz sayar.
        pub fn choose_in_windows(&self, ext: &str, lang: Lang) -> io::Result<()> {
            self.register(lang)?;
            if let Ok(sample) = sample(ext)
                && ask(&sample)
            {
                return Ok(());
            }
            Self::open_windows_settings()
        }

        fn open_windows_settings() -> io::Result<()> {
            let page = wide("ms-settings:defaultapps?registeredAppUser=Rustpad%2B%2B");
            let verb = wide("open");
            // SAFETY: Metinler sıfırla biter ve çağrı boyunca yaşar; ötekiler boş olabilir.
            let code = unsafe {
                ShellExecuteW(
                    null_mut(),
                    verb.as_ptr(),
                    page.as_ptr(),
                    null(),
                    null(),
                    SW_SHOWNORMAL,
                )
            };
            // 32'den büyük değerler başarıdır.
            if code as usize > 32 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            }
        }
    }

    /// Pencere bir dosya ister; seçilen uygulama da onu açar. Boş bir örnek verilir.
    fn sample(ext: &str) -> io::Result<PathBuf> {
        let dir = std::env::temp_dir().join(SAMPLES);
        std::fs::create_dir_all(&dir)?;
        let file = dir.join(format!("sample{ext}"));
        std::fs::write(&file, "")?;
        Ok(file)
    }

    /// Rustpad++ seçilince geri gelen örnek mi? Sekme olarak açılmamalı.
    pub fn is_sample(path: &Path) -> bool {
        let dir = path.parent().and_then(Path::file_name);
        dir.is_some_and(|d| d == SAMPLES) && path.file_stem().is_some_and(|s| s == "sample")
    }

    /// Dosya Gezgini'ndeki "Başka bir uygulama seç". `rundll32` ile açılan pencerede
    /// "her zaman kullan" seçeneği olmaz.
    fn ask(file: &Path) -> bool {
        use std::os::windows::ffi::OsStrExt;
        let file: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
        let verb = wide("openas");
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_INVOKEIDLIST | SEE_MASK_FLAG_NO_UI,
            lpVerb: verb.as_ptr(),
            lpFile: file.as_ptr(),
            nShow: SW_SHOWNORMAL,
            ..Default::default()
        };
        // SAFETY: Yapının boyutu verilir; metinler sıfırla biter ve çağrı boyunca yaşar.
        unsafe { ShellExecuteExW(&mut info) != 0 }
    }

    /// Türü şu anda açan uygulamanın adı.
    fn app_name(ext: &str) -> Option<String> {
        let ext = wide(ext);
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        // SAFETY: Uzantı sıfırla biter; tampon ve uzunluğu çağrı boyunca geçerlidir.
        let hr = unsafe {
            AssocQueryStringW(
                ASSOCF_INIT_IGNOREUNKNOWN,
                ASSOCSTR_FRIENDLYAPPNAME,
                ext.as_ptr(),
                null(),
                buf.as_mut_ptr(),
                &mut len,
            )
        };
        let end = buf.iter().position(|&c| c == 0).unwrap_or(0);
        let name = String::from_utf16_lossy(&buf[..end]);
        // Bazıları adın ardına tanıtım cümlesi ekler: "Ad : açıklama".
        let name = name.split(" : ").next().unwrap_or_default().trim();
        // Seçilmese de başka uygulama yoksa Windows bizi önerir; kapalı satırda adımız görünmesin.
        (hr == 0 && !name.is_empty() && name != APP).then(|| name.to_owned())
    }

    #[cfg(test)]
    impl Store {
        /// Testin kendi kökünü siler.
        pub fn forget(&self) {
            use windows_sys::Win32::System::Registry::RegDeleteTreeW;
            assert!(self.root.starts_with("Software\\RustpadPlusPlusTest\\"));
            let root = wide(&self.root);
            // SAFETY: Metin sıfırla biter ve çağrı boyunca yaşar.
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, root.as_ptr()) };
        }
    }
}

#[cfg(windows)]
mod list {
    use crate::i18n::T;

    pub enum Name {
        Text(T),
        Plain(&'static str),
    }

    /// Birlikte açılıp kapatılan uzantılar.
    pub struct Family {
        pub name: Name,
        /// Boşlukla ayrılmış, noktalı.
        pub types: &'static str,
    }

    const fn plain(name: &'static str, types: &'static str) -> Family {
        let name = Name::Plain(name);
        Family { name, types }
    }
    const fn named(name: T, types: &'static str) -> Family {
        let name = Name::Text(name);
        Family { name, types }
    }

    /// `scripts/install.ps1` içindeki `$types` ile aynı uzantılar.
    pub const TEXT: &[Family] = &[
        named(T::TypeText, ".txt"),
        named(T::TypeLog, ".log"),
        plain("Markdown", ".md .markdown"),
        plain("TSV", ".tsv"),
        named(
            T::TypeConfig,
            ".ini .cfg .conf .config .properties .env .editorconfig .toml",
        ),
        plain("Git", ".gitignore .gitattributes .diff .patch"),
        plain("JSON", ".json .jsonc .json5"),
        plain("HTTP", ".http .rest"),
        plain("XML", ".xml .xsd .xsl"),
        plain("YAML", ".yaml .yml"),
        plain("SQL", ".sql"),
        plain("CSS", ".css .scss .less"),
        plain("JavaScript", ".js .mjs .cjs .jsx"),
        plain("TypeScript", ".ts .tsx"),
        plain("Vue, Svelte", ".vue .svelte"),
        plain("Rust", ".rs"),
        plain("Go", ".go"),
        plain("C, C++", ".c .h .cpp .cc .cxx .hpp .cmake .mk"),
        plain("C#, Visual Basic", ".cs .csproj .vb"),
        plain("Java, Kotlin", ".java .kt .kts .gradle"),
        plain("Swift", ".swift"),
        plain("Dart", ".dart"),
        plain("Ruby", ".rb"),
        plain("PHP", ".php"),
        plain("Perl", ".pl .pm"),
        plain("Lua", ".lua"),
        plain("R, Julia", ".r .jl"),
        plain("Shell", ".sh .bash .zsh .fish"),
        plain("PowerShell", ".ps1 .psm1 .psd1"),
        plain("LaTeX", ".tex"),
        named(T::TypeSubtitles, ".srt"),
        plain("Protobuf, GraphQL, Terraform", ".proto .graphql .tf"),
        named(T::TypeSealed, ".age"),
    ];

    /// Çoğunlukla başka programın açtığı ya da çalıştırdığı türler (`$offered`); topluca açılmaz.
    pub const OTHER: &[Family] = &[
        plain("CSV", ".csv"),
        plain("HTML", ".html .htm"),
        plain("SVG", ".svg"),
        plain("Python", ".py .pyw"),
        plain("Batch", ".bat .cmd"),
        plain("Registry, VBScript", ".reg .vbs"),
    ];
}

/// Linux masaüstlerinin ortak aracı; kurulumun eklediği menü kaydını kullanır.
#[cfg(target_os = "linux")]
pub mod linux {
    use std::io;
    use std::process::Command;

    const ENTRY: &str = "rustpad-plus-plus.desktop";
    /// `packaging/linux/rustpad-plus-plus.desktop` içindekiler; HTML tarayıcıda kalır.
    pub const MIME: &str = "text/plain text/markdown text/csv text/x-log text/x-python text/x-csrc \
        text/x-c++src text/css application/json application/xml application/yaml application/toml \
        application/sql application/javascript application/x-shellscript";

    pub fn is_default() -> bool {
        let out = Command::new("xdg-mime")
            .args(["query", "default", "text/plain"])
            .output();
        out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == ENTRY)
    }

    pub fn make_default() -> io::Result<()> {
        let out = Command::new("xdg-mime")
            .args(["default", ENTRY])
            .args(MIME.split_whitespace())
            .output()?;
        if out.status.success() {
            Ok(())
        } else {
            Err(io::Error::other(
                String::from_utf8_lossy(&out.stderr).trim().to_owned(),
            ))
        }
    }
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use super::*;

    #[cfg(windows)]
    fn all(families: &'static [Family]) -> Vec<&'static str> {
        let mut v: Vec<_> = families.iter().flat_map(|f| f.types.split(' ')).collect();
        v.sort_unstable();
        v
    }

    #[cfg(windows)]
    #[test]
    fn installer_lists_the_same_types() {
        let script = include_str!("../../../scripts/install.ps1");
        let list = |start: &str, end: &str| {
            let at = script.find(start).unwrap() + start.len();
            let text = &script[at..at + script[at..].find(end).unwrap()];
            let mut v: Vec<_> = text.split_whitespace().collect();
            v.sort_unstable();
            v
        };
        assert_eq!(all(TEXT), list("$types = -split @'", "'@"));
        assert_eq!(all(OTHER), list("$offered = -split '", "'"));
        let mut every = [all(TEXT), all(OTHER)].concat();
        every.sort_unstable();
        let count = every.len();
        every.dedup();
        assert_eq!(every.len(), count, "bir tür iki yerde olamaz");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn menu_entry_lists_the_same_types() {
        let entry = include_str!("../../../packaging/linux/rustpad-plus-plus.desktop");
        let line = entry.lines().find_map(|l| l.strip_prefix("MimeType=")).unwrap();
        let types: Vec<_> = line
            .split(';')
            .filter(|t| !t.is_empty() && *t != "text/html")
            .collect();
        assert_eq!(linux::MIME.split_whitespace().collect::<Vec<_>>(), types);
    }

    #[cfg(windows)]
    #[test]
    fn only_the_sample_is_recognized() {
        let is = |p: &str| is_sample(std::path::Path::new(p));
        assert!(is(r"C:\Temp\rustpad-file-type\sample.txt"));
        assert!(!is(r"C:\Temp\sample.txt") && !is(r"C:\rustpad-file-type\a.txt") && !is("sample.txt"));
    }

    #[cfg(windows)]
    #[test]
    fn types_are_taken_and_given_back() {
        use crate::i18n::Lang;
        let s = Store::at(format!(
            "Software\\RustpadPlusPlusTest\\unit{}",
            std::process::id()
        ));
        let choice =
            |e: &str| format!("Microsoft\\Windows\\CurrentVersion\\Explorer\\FileExts\\{e}\\UserChoice");
        s.put("Classes\\.xml", "", "other.xml").unwrap();
        s.put(&choice(".txt"), "ProgId", "txtfile").unwrap();
        s.put(&choice(".yml"), "ProgId", "other.yml").unwrap();
        s.put(&choice(".sql"), "ProgId", "RustpadPlusPlus.File").unwrap();
        let row = |types: &str| {
            s.rows(TEXT)
                .into_iter()
                .find(|r| r.family.types == types)
                .unwrap()
        };
        assert!(!row(".xml .xsd .xsl").on && row(".xml .xsd .xsl").free);

        s.set(TEXT, true, Lang::En).unwrap();
        assert!(row(".xml .xsd .xsl").on);
        assert_eq!(
            s.get("Classes\\.xml", "").as_deref(),
            Some("RustpadPlusPlus.File")
        );
        // Kullanıcının Windows'ta seçtiğine dokunulmaz.
        let txt = row(".txt");
        assert!(!txt.on && !txt.free && txt.locked == [".txt"]);
        assert_eq!(s.get("Classes\\.txt", ""), None);
        let yaml = row(".yaml .yml");
        assert!(yaml.on && yaml.free && yaml.locked == [".yml"]);
        let sql = row(".sql");
        assert!(sql.on && !sql.free && sql.locked.is_empty());
        assert!(!s.rows(OTHER).iter().any(|r| r.on));

        // İkinci kez açmak önceki uygulamayı unutturmaz.
        s.set(TEXT, true, Lang::En).unwrap();
        s.set(TEXT, false, Lang::En).unwrap();
        assert_eq!(s.get("Classes\\.xml", "").as_deref(), Some("other.xml"));
        assert_eq!(s.get("Classes\\.xsd", ""), None);
        assert!(!row(".xml .xsd .xsl").on);
        s.forget();
    }
}
