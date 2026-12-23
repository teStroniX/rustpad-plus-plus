//! Sistem yazı tipleri; bulunamazsa gömülü olanlar kalır.
//! CJK ve diğer yazılar için eframe sistem yazı tiplerini gerektiğinde kendisi yükler.
use egui::{FontData, FontDefinitions, FontFamily};
#[cfg(not(windows))]
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

/// Editör için seçilebilen eş aralıklı yazı tipleri ve dosyaları.
const EDITOR: [(&str, &[&str]); 21] = [
    ("Cascadia Code", &["CascadiaCode.ttf"]),
    ("Cascadia Mono", &["CascadiaMono.ttf"]),
    ("Consolas", &["consola.ttf"]),
    ("Courier New", &["cour.ttf"]),
    ("DejaVu Sans Mono", &["DejaVuSansMono.ttf"]),
    ("Fira Code", &["FiraCode-Regular.ttf", "FiraCode-VF.ttf"]),
    ("Fira Mono", &["FiraMono-Regular.ttf"]),
    ("Hack", &["Hack-Regular.ttf"]),
    ("IBM Plex Mono", &["IBMPlexMono-Regular.ttf"]),
    ("Inconsolata", &["Inconsolata-Regular.ttf"]),
    (
        "JetBrains Mono",
        &["JetBrainsMono-Regular.ttf", "JetBrainsMonoNL-Regular.ttf"],
    ),
    ("Liberation Mono", &["LiberationMono-Regular.ttf"]),
    ("Lucida Console", &["lucon.ttf"]),
    ("Menlo", &["Menlo.ttc"]),
    ("Monaco", &["Monaco.ttf"]),
    ("Monoid", &["Monoid-Regular.ttf"]),
    (
        "Noto Sans Mono",
        &["NotoSansMono-Regular.ttf", "NotoSansMono[wght].ttf"],
    ),
    ("Roboto Mono", &["RobotoMono-Regular.ttf"]),
    ("SF Mono", &["SFNSMono.ttf", "SF-Mono-Regular.otf"]),
    ("Source Code Pro", &["SourceCodePro-Regular.ttf"]),
    ("Ubuntu Mono", &["UbuntuMono-Regular.ttf", "UbuntuMono-R.ttf"]),
];

/// Yazı tipi dosyası; yalnızca bu kullanıcı için kurulmuş da olabilir.
#[cfg(windows)]
fn font_file(name: &str) -> Option<PathBuf> {
    let var = |k| std::env::var_os(k).map(PathBuf::from);
    let shared = var("WINDIR").unwrap_or_else(|| "C:/Windows".into()).join("Fonts");
    let own = var("LOCALAPPDATA").map(|d| d.join("Microsoft/Windows/Fonts"));
    [Some(shared), own]
        .into_iter()
        .flatten()
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

/// Dosyalar dağıtıma göre değişen alt klasörlerdedir; klasörler bir kez taranır.
#[cfg(not(windows))]
fn font_file(name: &str) -> Option<PathBuf> {
    use std::collections::HashMap;
    static FILES: std::sync::OnceLock<HashMap<std::ffi::OsString, PathBuf>> = std::sync::OnceLock::new();
    fn scan(dir: &Path, depth: u8, out: &mut HashMap<std::ffi::OsString, PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = e.path();
            if !path.is_dir() {
                out.entry(e.file_name()).or_insert(path);
            } else if depth > 0 {
                scan(&path, depth - 1, out);
            }
        }
    }
    let files = FILES.get_or_init(|| {
        let home = crate::platform::home();
        let dirs: Vec<PathBuf> = if cfg!(target_os = "macos") {
            vec![
                "/System/Library/Fonts".into(),
                "/Library/Fonts".into(),
                home.join("Library/Fonts"),
            ]
        } else {
            vec![
                "/usr/share/fonts".into(),
                "/usr/local/share/fonts".into(),
                home.join(".local/share/fonts"),
                home.join(".fonts"),
            ]
        };
        let mut out = HashMap::new();
        dirs.iter().for_each(|d| scan(d, 5, &mut out));
        out
    });
    files.get(std::ffi::OsStr::new(name)).cloned()
}

fn editor_file(name: &str) -> Option<PathBuf> {
    let files = EDITOR.iter().find(|f| f.0 == name)?.1;
    files.iter().find_map(|f| font_file(f))
}

/// Arayüz, editör ve simge yazı tipleri; ilk bulunan kullanılır.
#[cfg(windows)]
const OWN: [&[&str]; 3] = [
    &["segoeui.ttf"],
    &["CascadiaMono.ttf", "consola.ttf"],
    &["seguisym.ttf"],
];
#[cfg(target_os = "macos")]
const OWN: [&[&str]; 3] = [
    &["SFNS.ttf", "Helvetica.ttc"],
    &["SFNSMono.ttf", "Menlo.ttc"],
    &["Apple Symbols.ttf"],
];
#[cfg(not(any(windows, target_os = "macos")))]
const OWN: [&[&str]; 3] = [
    &[
        "NotoSans-Regular.ttf",
        "NotoSans[wght].ttf",
        "DejaVuSans.ttf",
        "LiberationSans-Regular.ttf",
    ],
    &[
        "NotoSansMono-Regular.ttf",
        "NotoSansMono[wght].ttf",
        "DejaVuSansMono.ttf",
        "LiberationMono-Regular.ttf",
    ],
    &["NotoSansSymbols2-Regular.ttf", "DejaVuSans.ttf"],
];

/// Önizlemedeki kalın yazının ailesi; kalın yazı tipi yoksa arayüzünkü kullanılır.
pub const BOLD: &str = "bold";
const BOLD_FILES: &[&str] = if cfg!(windows) {
    &["segoeuib.ttf"]
} else if cfg!(target_os = "macos") {
    &["Arial Bold.ttf", "Verdana Bold.ttf"]
} else {
    &[
        "NotoSans-Bold.ttf",
        "DejaVuSans-Bold.ttf",
        "LiberationSans-Bold.ttf",
    ]
};

/// Bilgisayarda kurulu olanlar.
pub fn installed() -> Vec<&'static str> {
    let names = EDITOR.iter().map(|f| f.0);
    names.filter(|n| editor_file(n).is_some()).collect()
}

/// `editor`: editörün yazı tipi; boşsa ya da kurulu değilse varsayılan.
pub fn install(ctx: &egui::Context, editor: &str) {
    let mut defs = definitions(font_file);
    if let Some(bytes) = editor_file(editor).and_then(|p| std::fs::read(p).ok()) {
        let key = format!("editor:{editor}");
        defs.font_data
            .insert(key.clone(), Arc::new(FontData::from_owned(bytes)));
        defs.families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, key);
    }
    ctx.set_fonts(defs);
}

fn definitions(file: impl Fn(&str) -> Option<PathBuf>) -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    let mut add = |family: FontFamily, candidates: &[&str], first: bool| {
        for name in candidates {
            if !defs.font_data.contains_key(*name) {
                let Some(bytes) = file(name).and_then(|p| std::fs::read(p).ok()) else {
                    continue;
                };
                defs.font_data
                    .insert((*name).to_owned(), Arc::new(FontData::from_owned(bytes)));
            }
            let list = defs.families.entry(family).or_default();
            list.insert(if first { 0 } else { list.len() }, (*name).to_owned());
            return;
        }
    };
    add(FontFamily::Proportional, OWN[0], true);
    add(FontFamily::Monospace, OWN[1], true);
    for f in [FontFamily::Proportional, FontFamily::Monospace] {
        add(f, OWN[2], false);
    }
    add(FontFamily::Name(BOLD.into()), BOLD_FILES, true);
    let rest = defs.families[&FontFamily::Proportional].clone();
    let bold = defs.families.entry(FontFamily::Name(BOLD.into())).or_default();
    bold.extend(rest);
    defs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fonts_fall_back_to_bundled() {
        let mut d = definitions(|_| None);
        // Tanımsız aile egui'yi çökertir; kalın yazı da her zaman bir aileye bağlıdır.
        let bold = d.families.remove(&FontFamily::Name(BOLD.into()));
        assert_eq!(bold.as_ref(), d.families.get(&FontFamily::Proportional));
        assert_eq!(d.families, FontDefinitions::default().families);
    }
}
