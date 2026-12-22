//! Windows yazı tipleri; bulunamazsa gömülü olanlar kalır.
//! CJK ve diğer yazılar için eframe sistem yazı tiplerini gerektiğinde kendisi yükler.
use egui::{FontData, FontDefinitions, FontFamily};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub fn install(ctx: &egui::Context) {
    let dir = std::env::var_os("WINDIR").map_or_else(|| PathBuf::from("C:/Windows"), PathBuf::from);
    ctx.set_fonts(definitions(&dir.join("Fonts")));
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
