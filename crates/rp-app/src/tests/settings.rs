//! Ayarlar sayfası, kısayollar ve kaydederken yapılan düzeltmeler.
use super::{Env, MAC, native, start};
use crate::commands::{Cmd, find};
use crate::settings::{NewEncoding, NewEol, SqlKeywords};
#[cfg(windows)]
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
    assert_eq!(save(&mut e, &file), native("-- x\r\nSELECT a, b\r\nFROM t\r\n"));
    // Geçersiz içerik olduğu gibi, uyarıyla kaydedilir; tür kapalıysa biçimlenmez.
    e.app()
        .ws
        .active_mut()
        .unwrap()
        .0
        .view
        .set_selections(vec![rp_text::Selection::caret(0)]);
    e.type_text(")");
    assert!(save(&mut e, &file).starts_with(&native(")-- x\r\n")));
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
    assert_eq!(fs::read_to_string(&file).unwrap(), native(" [\r\n    1\r\n]"));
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

#[cfg(windows)]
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
    e.app().settings.terminal_inside = false;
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
    assert_eq!(last().args, [format!("/k dir \"{}\"", folder.display())]);
    let saved = fs::read_to_string(data.join("settings.toml")).unwrap();
    assert!(saved.contains("terminal = \"custom\""), "{saved}");
}

#[cfg(windows)]
#[test]
fn terminal_runs_inside_the_window() {
    use crate::shell::screen;
    let (dir, data, file) = setup("a.txt", "x");
    let mut e = start(&data, &[&file]);
    e.app().settings.terminal = Terminal::CommandPrompt;
    e.h.run_steps(2);
    let text = |a: &crate::app::App| screen(&a.terminals.list[a.terminals.active]);
    e.keys(Modifiers::SHIFT, Key::F5);
    let folder = dir.path().file_name().unwrap().to_string_lossy().into_owned();
    e.until("istem", |a| {
        text(a).replace('\n', "").contains(&format!("{folder}>"))
    });
    assert!(e.app().terminals.focused);
    // Yazılanlar kabuğa gider; belge değişmez, Ctrl+W sekmeyi kapatmaz.
    e.type_text("echo one^two");
    e.keys(CTRL, Key::W);
    e.keys(Modifiers::NONE, Key::Escape);
    e.type_text("echo in^side");
    e.keys(Modifiers::NONE, Key::Enter);
    e.until("çıktı", |a| text(a).contains("\ninside"));
    assert_eq!(e.text(), "x");
    // Aynı tuş gizler ve editöre döner; kabuk çalışmaya devam eder.
    e.keys(Modifiers::SHIFT, Key::F5);
    e.h.run_steps(3);
    assert!(!e.app().terminals.open);
    e.type_text("y");
    assert_eq!(e.text(), "yx");
    e.keys(Modifiers::SHIFT, Key::F5);
    e.h.run_steps(3);
    assert_eq!(e.app().terminals.list.len(), 1);
    assert!(text(e.app()).contains("\ninside"));
    // İkinci terminal; kabuk kapanınca sekmesi de kapanır.
    e.keys(CTRL | Modifiers::SHIFT, Key::F5);
    e.h.run_steps(3);
    assert_eq!((e.app().terminals.list.len(), e.app().terminals.active), (2, 1));
    e.type_text("exit");
    e.keys(Modifiers::NONE, Key::Enter);
    e.until("kapanma", |a| a.terminals.list.len() == 1);
    e.click("Close terminal");
    e.h.run_steps(3);
    assert!(e.app().terminals.list.is_empty() && !e.app().terminals.open);
    e.type_text("z");
    assert_eq!(e.text(), "yzx");
}

#[cfg(windows)]
#[test]
fn terminal_text_is_selected_copied_and_scrolled() {
    use crate::shell::screen;
    use egui::{Event, MouseWheelUnit, OutputCommand, PointerButton, TouchPhase, vec2};
    let (_d, data, file) = setup("a.txt", "x");
    let mut e = start(&data, &[&file]);
    e.app().settings.terminal = Terminal::CommandPrompt;
    e.keys(Modifiers::SHIFT, Key::F5);
    e.until("istem", |a| screen(&a.terminals.list[0]).contains('>'));
    e.type_text("for /l %i in (1,1,60) do @echo row^_%i");
    e.keys(Modifiers::NONE, Key::Enter);
    // İstem de dönsün; sonradan gelirse satırlar seçimden sonra bir kez daha kayar.
    e.until("çıktı", |a| {
        let shown = screen(&a.terminals.list[0]);
        shown
            .split_once("row_60")
            .is_some_and(|(_, rest)| rest.contains('>'))
    });
    e.h.run_steps(3);
    let area = e.h.get_by_label("cmd").rect();
    // İlk satır, sürüklenerek seçilir.
    let start = area.min + vec2(7.0, 8.0);
    for (pos, pressed) in [(start, true), (start + vec2(200.0, 0.0), false)] {
        e.h.event(Event::PointerMoved(pos));
        e.h.step();
        e.h.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        e.h.step();
    }
    e.h.event(Event::Copy);
    e.h.step();
    let copied =
        e.h.output()
            .platform_output
            .commands
            .iter()
            .find_map(|c| match c {
                OutputCommand::CopyText(t) => Some(t.clone()),
                _ => None,
            });
    let first = copied.expect("kopyalanan metin").trim().to_owned();
    assert!(first.starts_with("row_"), "{first}");
    e.h.event(Event::MouseWheel {
        unit: MouseWheelUnit::Line,
        delta: vec2(0.0, 2.0),
        modifiers: Modifiers::NONE,
        phase: TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    });
    e.h.run_steps(2);
    let row = |t: &str| t.trim_start_matches("row_").parse::<u32>().unwrap();
    let top = screen(&e.app().terminals.list[0]);
    assert_eq!(row(top.lines().nth(1).unwrap().trim()), row(&first) - 6);
}

#[cfg(windows)]
#[test]
fn run_uses_the_panel_and_its_tab_again() {
    use crate::shell::screen;
    let text = "@echo in^put\r\n@set /p V=\r\n@echo got-%V%\r\n@exit /b 3";
    let (dir, data, file) = setup("a & b.bat", text);
    let mut e = start(&data, &[&file]);
    e.app().settings.terminal = Terminal::CommandPrompt;
    let shown = |a: &crate::app::App, i: usize| {
        let list = &a.terminals.list;
        list.get(i).map_or(String::new(), screen)
    };
    e.keys(Modifiers::NONE, Key::F5);
    e.until("çalışma", |a| shown(a, 0).contains("\ninput"));
    assert_eq!(e.app().terminals.list[0].name, "▶ a & b.bat");
    assert!(!e.app().terminals.list[0].finished());
    // Odak editörde kalır. Çalışırken yeniden F5, aynı sekmede baştan başlatır.
    e.type_text(" ");
    assert!(e.text().starts_with(" @echo"));
    let first = e.app().terminals.list[0].started;
    let size = e.app().terminals.size;
    e.keys(Modifiers::NONE, Key::F5);
    e.until("yeniden", |a| {
        a.terminals.list.first().is_some_and(|s| s.started > first) && shown(a, 0).contains("\ninput")
    });
    assert_eq!(e.app().terminals.list.len(), 1);
    assert_eq!(e.app().terminals.size, size, "panel küçülmez");
    // Terminale geçip yanıt yazılır; çıkış kodu görünür ve sekme kalır.
    e.keys(Modifiers::SHIFT, Key::F5);
    e.h.run_steps(3);
    e.type_text("yes");
    e.keys(Modifiers::NONE, Key::Enter);
    e.until("bitiş", |a| {
        a.terminals.list[0].finished() && shown(a, 0).contains("Exit code: 3")
    });
    assert!(shown(e.app(), 0).contains("got-yes"));
    // Başka dosya, biten çalıştırmanın sekmesini kullanır; F5 terminaldeyken de geçerlidir.
    let other = dir.path().join("c.bat");
    fs::write(&other, "@echo oth^er").unwrap();
    e.app().open_target(other, None);
    e.until("açılış", |a| a.ws.active_doc().is_some_and(|d| !d.loading));
    e.keys(Modifiers::NONE, Key::F5);
    e.until("diğeri", |a| {
        shown(a, 0).contains("\nother") && a.terminals.list[0].finished()
    });
    assert_eq!(e.app().terminals.list.len(), 1);
    // Bir tuş sekmeyi, sonuncusuysa paneli de kapatır.
    e.app().terminals.focus = true;
    e.h.run_steps(3);
    close_with_a_key(&mut e);
}

/// Bitiş bildirimi, kabuk tuş beklemeye başlamadan az önce gelir; o arada basılan tuş yutulabilir.
#[cfg(windows)]
fn close_with_a_key(e: &mut Env) {
    for _ in 0..50 {
        e.keys(Modifiers::NONE, Key::Enter);
        for _ in 0..20 {
            if e.app().terminals.list.is_empty() {
                assert!(!e.app().terminals.open);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            e.h.step();
        }
    }
    panic!("sekme kapanmadı");
}

#[cfg(windows)]
#[test]
fn interrupted_run_keeps_its_output_until_a_key() {
    use crate::shell::screen;
    let (_d, data, file) = setup("a.ps1", "'rea' + 'dy'; Start-Sleep 60");
    let mut e = start(&data, &[&file]);
    e.keys(Modifiers::NONE, Key::F5);
    e.until("çalışma", |a| {
        a.terminals
            .list
            .first()
            .is_some_and(|s| screen(s).contains("ready"))
    });
    e.app().terminals.focus = true;
    e.h.run_steps(3);
    // Seçim yokken Ctrl+C programı durdurur.
    e.h.event(egui::Event::Copy);
    e.until("durma", |a| a.terminals.list[0].finished());
    e.h.run_steps(5);
    assert!(screen(&e.app().terminals.list[0]).contains("ready"));
    close_with_a_key(&mut e);
}

#[cfg(windows)]
#[test]
fn file_types_are_turned_on_and_off() {
    // Testler sistemin değil, sürece özel kayıt bölümünü değiştirir.
    use crate::filetypes::{Store, TEXT};
    let (_d, data, file) = setup("a.txt", "x");
    let mut e = start(&data, &[&file]);
    open(&mut e, Page::Types);
    let on = |name: &str| {
        let rows = Store::system().rows(TEXT);
        rows.iter().find(|r| r.family.types == name).unwrap().on
    };
    e.click("Plain text");
    assert!(on(".txt") && !on(".log"));
    e.click("Open text and code with Rustpad++");
    assert!(on(".txt") && on(".log"));
    // Windows'un seçim penceresinden dönen örnek dosya sekme açmaz, sayfayı kapatmaz.
    e.app()
        .open_target(r"C:\Temp\rustpad-file-type\sample.txt".into(), None);
    e.h.run_steps(2);
    assert!(e.app().settings_open && e.app().ws.docs.len() == 1);
    e.click("Turn all off");
    assert!(!on(".txt") && !on(".log"));
    Store::system().forget();
}

#[test]
fn indent_guides_are_switched_from_the_toolbar_and_the_settings() {
    let (_d, data, file) = setup("a.txt", "x");
    let mut e = start(&data, &[&file]);
    assert!(e.app().settings.indent_guides);
    e.click("Indent guides");
    assert!(!e.app().settings.indent_guides);
    open(&mut e, Page::Editor);
    e.h.get_by_label("Indent guides").scroll_to_me();
    e.h.run_steps(20);
    e.click("Indent guides");
    assert!(e.app().settings.indent_guides);
}

#[test]
fn blocks_fold_with_the_shortcut() {
    let (_d, data, file) = setup("a.txt", "f {\n    a\n    b\n}\n");
    let mut e = start(&data, &[&file]);
    let first = |e: &Env| e.h.state().ws.active_tab().unwrap().view.primary();
    let m = if MAC {
        egui::Modifiers::ALT
    } else {
        egui::Modifiers::NONE
    };
    e.keys(egui::Modifiers::COMMAND | m, egui::Key::M);
    e.keys(egui::Modifiers::NONE, egui::Key::ArrowDown);
    // Kapalı bloğun iki satırı atlanır.
    assert_eq!(first(&e).head, e.text().find('}').unwrap());
}
