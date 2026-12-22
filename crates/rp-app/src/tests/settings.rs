//! Ayarlar sayfası, kısayollar ve kaydederken yapılan düzeltmeler.
use super::{Env, start};
use crate::commands::{Cmd, find};
use crate::settings::{NewEncoding, NewEol, SqlKeywords};
use crate::terminal::{Plan, StartIn, Terminal};
use crate::ui::settings_page::Page;
use egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use std::fs;
use std::path::{Path, PathBuf};

const CTRL: Modifiers = Modifiers::COMMAND;

fn setup(name: &str, text: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(name);
    fs::write(&file, text).unwrap();
    let data = dir.path().join("data");
    (dir, data, file)
}

fn save(e: &mut Env, file: &Path) -> String {
    e.keys(CTRL, Key::S);
    e.until("kayıt", |a| {
        a.ws.docs.values().all(|d| d.saving.is_none() && !d.is_dirty())
    });
    fs::read_to_string(file).unwrap()
}

fn open(e: &mut Env, page: Page) {
    e.app().open_settings(page);
    e.h.run_steps(3);
}

#[test]
fn page_covers_the_window_and_returns_to_the_editor() {
    let (_d, data, file) = setup("a.txt", "x");
    let mut e = start(&data, &[&file]);
    e.keys(CTRL, Key::Comma);
    assert!(e.app().settings_open);
    assert!(e.h.query_by_label("Editor").is_some(), "kategori listesi görünür");
    assert!(
        e.h.query_by_label_contains("TAB:").is_none(),
        "durum çubuğu gizlenir"
    );
    // Belgeye yazılmaz ve belge komutları çalışmaz.
    e.type_text("y");
    e.keys(CTRL, Key::N);
    assert_eq!((e.text().as_str(), e.app().ws.docs.len()), ("x", 1));
    e.click("Appearance");
    e.click("Status bar");
    assert!(!e.app().settings.status_bar);
    for (page, _) in Page::ALL {
        open(&mut e, page);
        assert_eq!(e.app().run_rows.is_some(), page == Page::Run);
    }
    e.keys(Modifiers::NONE, Key::Escape);
    assert!(!e.app().settings_open);
    e.type_text("y");
    assert_eq!(e.text(), "yx");
    // Kısayolu sayfayı kapatır da.
    e.keys(CTRL, Key::Comma);
    e.keys(CTRL, Key::Comma);
    assert!(!e.app().settings_open);
    // Başka programdan dosya açılınca belge görünür.
    open(&mut e, Page::Look);
    e.app().open_target(file, None);
    assert!(!e.app().settings_open);
}

#[test]
fn page_can_be_reset() {
    let (_d, data, file) = setup("a.txt", "x");
    let mut e = start(&data, &[&file]);
    open(&mut e, Page::Editor);
    e.click("Close brackets and quotes");
    assert!(e.app().settings.auto_close);
    e.app().settings.toolbar = false;
    e.h.run_steps(2);
    e.h.get_by_label("Reset this page to defaults").scroll_to_me();
    e.h.run_steps(20);
    e.click("Reset this page to defaults");
    assert!(!e.app().settings.auto_close && !e.app().settings.toolbar);
}

#[test]
fn shortcuts_are_captured_and_saved() {
    let (_d, data, file) = setup("a.txt", "x");
    let mut e = start(&data, &[&file]);
    open(&mut e, Page::Keys);
    e.h.get_by_label("Search commands or keys").focus();
    e.h.run_steps(2);
    e.type_text("reopen closed");
    e.h.run_steps(2);
    e.click("Reopen closed file: Ctrl+Shift+T");
    // Olamayacak tuşlar beklemeyi bitirmez.
    for (m, k) in [(Modifiers::NONE, Key::A), (Modifiers::ALT, Key::K)] {
        e.keys(m, k);
        assert!(e.app().settings_ui.capture.is_some());
    }
    e.keys(CTRL, Key::K);
    assert!(e.app().settings_ui.capture.is_none());
    let keys = |e: &mut Env| e.app().settings.keys.clone();
    assert_eq!(keys(&mut e)["ReopenClosed"], ["Ctrl+K"]);
    // Başka komuttaki tuş ancak onayla alınır.
    e.click("Add shortcut: Reopen closed file");
    e.keys(CTRL, Key::N);
    assert_eq!(keys(&mut e).len(), 1);
    e.click("Use it here");
    assert_eq!(keys(&mut e)["ReopenClosed"], ["Ctrl+K", "Ctrl+N"]);
    assert!(keys(&mut e)["New"].is_empty());
    // Esc önce beklemeyi, sonra sayfayı kapatır.
    e.click("Reopen closed file: Ctrl+K");
    e.keys(Modifiers::NONE, Key::Escape);
    assert!(e.app().settings_open && e.app().settings_ui.capture.is_none());
    e.click("Reopen closed file: Ctrl+K");
    e.click("Remove");
    assert_eq!(keys(&mut e)["ReopenClosed"], ["Ctrl+N"]);
    e.keys(Modifiers::NONE, Key::Escape);
    e.keys(CTRL, Key::N);
    assert_eq!(e.app().ws.docs.len(), 1, "Ctrl+N artık yeni belge açmaz");
    let saved = fs::read_to_string(data.join("settings.toml")).unwrap();
    assert!(saved.contains("[keys]") && saved.contains("New = []"), "{saved}");
    drop(e);
    // Yeni oturumda da geçerli; tek düğmeyle geri döner.
    let mut e = start(&data, &[]);
    assert_eq!(find(Cmd::New).unwrap().shortcut_text(), "");
    open(&mut e, Page::Keys);
    e.click("Reset all shortcuts");
    assert!(keys(&mut e).is_empty());
    e.keys(Modifiers::NONE, Key::Escape);
    let before = e.app().ws.docs.len();
    e.keys(CTRL, Key::N);
    assert_eq!(e.app().ws.docs.len(), before + 1);
}

#[test]
fn saving_formats_and_cleans() {
    let (_d, data, file) = setup("a.sql", "select a,b from t  ");
    let mut e = start(&data, &[&file]);
    assert_eq!(
        save(&mut e, &file),
        "select a,b from t  ",
        "varsayılanda dokunulmaz"
    );
    let s = &mut e.app().settings;
    (s.format.on_save, s.trim_on_save, s.final_newline) = (true, true, true);
    (s.format.sql_keywords, s.format.sql_columns) = (SqlKeywords::Upper, false);
    e.type_text("-- x \n");
    assert_eq!(save(&mut e, &file), "-- x\r\nSELECT a, b\r\nFROM t\r\n");
    // Geçersiz içerik olduğu gibi, uyarıyla kaydedilir; tür kapalıysa biçimlenmez.
    e.app()
        .ws
        .active_mut()
        .unwrap()
        .0
        .view
        .set_selections(vec![rp_text::Selection::caret(0)]);
    e.type_text(")");
    assert!(save(&mut e, &file).starts_with(")-- x\r\n"));
    assert_eq!(e.app().toasts.0.len(), 1);
    e.keys(CTRL, Key::Z);
    e.app().settings.format.types.sql = false;
    e.type_text("select  1\n");
    assert!(save(&mut e, &file).starts_with("select  1\n"));
}

#[test]
fn save_as_formats_by_the_new_name_and_background_tabs_stay_put() {
    let (d, data, file) = setup("a.json", "[1]");
    let mut e = start(&data, &[&file]);
    e.app().settings.format.on_save = true;
    e.type_text(" ");
    e.keys(CTRL, Key::N);
    e.type_text("{\"a\":1}");
    let new = d.path().join("b.json");
    e.dialogs.push(Some(new.clone()));
    // Tümünü kaydet arka plandaki sekmeyi de biçimlendirir, etkin sekme değişmez.
    e.keys(CTRL | Modifiers::SHIFT, Key::S);
    e.until("kayıt", |a| {
        a.ws.docs.values().all(|d| d.saving.is_none() && !d.is_dirty())
    });
    assert_eq!(fs::read_to_string(&new).unwrap(), "{\r\n    \"a\": 1\r\n}");
    assert_eq!(fs::read_to_string(&file).unwrap(), " [\r\n    1\r\n]");
    assert_eq!(e.text(), "{\r\n    \"a\": 1\r\n}");
}

#[test]
fn new_documents_use_the_chosen_format() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("settings.toml"),
        "new_eol = \"lf\"\nnew_encoding = \"utf8-bom\"\n",
    )
    .unwrap();
    let mut e = start(dir.path(), &[]);
    let f = |e: &mut Env| e.app().ws.active_doc().unwrap().format;
    let first = f(&mut e);
    assert_eq!((first.eol, first.bom), (rp_text::Eol::Lf, true));
    assert!(!e.dirty());
    // Dokunulmamış belge değişikliği izler, yazılmış olan izlemez.
    e.app().settings.new_eol = NewEol::CrLf;
    e.h.run_steps(2);
    assert_eq!(f(&mut e).eol, rp_text::Eol::CrLf);
    e.type_text("a");
    e.app().settings.new_encoding = NewEncoding::Windows1254;
    e.h.run_steps(2);
    assert_eq!(f(&mut e).encoding, encoding_rs::UTF_8);
    e.keys(CTRL, Key::N);
    assert_eq!(f(&mut e).encoding, encoding_rs::WINDOWS_1254);
}

#[test]
fn clean_files_reload_without_asking() {
    let (_d, data, file) = setup("a.txt", "bir");
    let mut e = start(&data, &[&file]);
    e.app().settings.auto_reload = true;
    fs::write(&file, "ikinci").unwrap();
    let text = |a: &crate::app::App| {
        let s = a.ws.active_doc().unwrap().buffer.snapshot();
        String::from_utf8(s.read(0..s.len())).unwrap()
    };
    e.until("yenileme", |a| {
        text(a) == "ikinci" && a.ws.active_doc().unwrap().alert.is_none()
    });
    e.type_text("x");
    fs::write(&file, "üçüncü").unwrap();
    e.until("uyarı", |a| a.ws.active_doc().unwrap().alert.is_some());
    assert!(e.dirty());
}

#[test]
fn chosen_font_is_applied() {
    let (_d, data, file) = setup("a.txt", "x");
    let mut e = start(&data, &[&file]);
    let first = |e: &Env| {
        e.h.ctx
            .fonts(|f| f.definitions().families[&egui::FontFamily::Monospace][0].clone())
    };
    let own = first(&e);
    // Kurulu olmayan ad varsayılanı bozmaz.
    e.app().settings.font = "Yok".into();
    e.h.run_steps(3);
    assert_eq!(first(&e), own);
    if crate::fonts::installed().contains(&"Consolas") {
        e.app().settings.font = "Consolas".into();
        e.h.run_steps(3);
        assert_eq!(first(&e), "editor:Consolas");
    }
}

#[test]
fn terminal_opens_where_the_settings_say() {
    use std::sync::{Arc, Mutex};
    let (dir, data, file) = setup("a.txt", "x");
    let folder = dir.path().join("work");
    fs::create_dir(&folder).unwrap();
    let mut e = start(&data, &[&file]);
    let runs: Arc<Mutex<Vec<Plan>>> = Default::default();
    let log = runs.clone();
    e.app().open_terminal = Box::new(move |p| {
        log.lock().unwrap().push(p.clone());
        Ok(())
    });
    let last = || runs.lock().unwrap().last().cloned().unwrap();
    e.keys(Modifiers::SHIFT, Key::F5);
    assert_eq!(last().dir, dir.path());
    // Klasör seçiliyken panelde klasör yoksa dosyanınki kalır.
    e.app().settings.terminal_start = StartIn::Folder;
    e.app().settings.terminal = Terminal::CommandPrompt;
    e.keys(Modifiers::SHIFT, Key::F5);
    assert_eq!(last().dir, dir.path());
    assert!(last().program.ends_with("cmd.exe"));
    e.app().tree.root = Some(folder.clone());
    e.keys(Modifiers::SHIFT, Key::F5);
    assert_eq!(last().dir, folder);
    // Başka terminal bir kez için seçilir; ayar değişmez.
    e.app().queue.push(Cmd::PickTerminal);
    e.h.run_steps(3);
    e.type_text("windows powershell");
    e.keys(Modifiers::NONE, Key::Enter);
    assert!(last().program.ends_with("powershell.exe"));
    assert_eq!(e.app().settings.terminal, Terminal::CommandPrompt);
    let count = runs.lock().unwrap().len();
    assert_eq!(count, 4);
    // Boş özel komut açıklanır; sayfada yazılan komut kullanılır.
    e.app().settings.terminal = Terminal::Custom;
    e.keys(Modifiers::SHIFT, Key::F5);
    assert!(e.app().toasts.0.last().unwrap().text.contains("empty"));
    open(&mut e, Page::Terminal);
    let inputs = e.h.get_all_by_label("Custom command");
    inputs.last().unwrap().focus();
    e.h.run_steps(2);
    e.type_text("cmd /k dir {dir}");
    e.keys(Modifiers::NONE, Key::Escape);
    e.keys(Modifiers::SHIFT, Key::F5);
    assert_eq!(last().args, format!("/k dir \"{}\"", folder.display()));
    let saved = fs::read_to_string(data.join("settings.toml")).unwrap();
    assert!(saved.contains("terminal = \"custom\""), "{saved}");
}
