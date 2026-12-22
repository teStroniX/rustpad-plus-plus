//! Windows yazı tipleri; bulunamazsa gömülü olanlar kalır.
//! CJK ve diğer yazılar için eframe sistem yazı tiplerini gerektiğinde kendisi yükler.
use egui::{FontData, FontDefinitions, FontFamily};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Editör için seçilebilen eş aralıklı yazı tipleri ve dosyaları.
const EDITOR: [(&str, &[&str]); 16] = [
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
    ("Lucida Console", &["lucon.ttf"]),
    ("Monoid", &["Monoid-Regular.ttf"]),
    ("Roboto Mono", &["RobotoMono-Regular.ttf"]),
    ("Source Code Pro", &["SourceCodePro-Regular.ttf"]),
    ("Ubuntu Mono", &["UbuntuMono-Regular.ttf", "UbuntuMono-R.ttf"]),
];

fn windows_fonts() -> PathBuf {
    let dir = std::env::var_os("WINDIR").map_or_else(|| PathBuf::from("C:/Windows"), PathBuf::from);
    dir.join("Fonts")
}

/// Yazı tipinin dosyası; yalnızca bu kullanıcı için kurulmuş da olabilir.
fn editor_file(name: &str) -> Option<PathBuf> {
    let files = EDITOR.iter().find(|f| f.0 == name)?.1;
    let own = std::env::var_os("LOCALAPPDATA").map(|d| Path::new(&d).join("Microsoft/Windows/Fonts"));
    let dirs = [Some(windows_fonts()), own];
    dirs.iter()
        .flatten()
        .flat_map(|d| files.iter().map(|f| d.join(f)))
        .find(|p| p.is_file())
}

/// Bilgisayarda kurulu olanlar.
pub fn installed() -> Vec<&'static str> {
    let names = EDITOR.iter().map(|f| f.0);
    names.filter(|n| editor_file(n).is_some()).collect()
}

/// `editor`: editörün yazı tipi; boşsa ya da kurulu değilse varsayılan.
pub fn install(ctx: &egui::Context, editor: &str) {
    let mut defs = definitions(&windows_fonts());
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

pub fn definitions(dir: &Path) -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    let mut add = |family: FontFamily, candidates: &[&str], first: bool| {
        for name in candidates {
            if !defs.font_data.contains_key(*name) {
                let Ok(bytes) = std::fs::read(dir.join(name)) else {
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
    add(FontFamily::Proportional, &["segoeui.ttf"], true);
    add(FontFamily::Monospace, &["CascadiaMono.ttf", "consola.ttf"], true);
    for f in [FontFamily::Proportional, FontFamily::Monospace] {
        add(f, &["seguisym.ttf"], false);
    }
    defs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fonts_fall_back_to_bundled() {
        let d = definitions(Path::new("yok"));
        assert_eq!(d.families, FontDefinitions::default().families);
    }
}
