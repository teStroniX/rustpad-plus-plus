//! Şifreli dosyalar ve kolay erişim paneli.
use super::{Env, start};
use crate::commands::Cmd;
use crate::lifecycle::Quit;
use crate::prompts::Prompt;
use crate::vault;
use age::secrecy::SecretString;
use egui::{Key, Modifiers, PointerButton, Pos2};
use egui_kittest::kittest::Queryable;
use std::fs;
use std::path::{Path, PathBuf};

const CTRL: Modifiers = Modifiers::COMMAND;
const NONE: Modifiers = Modifiers::NONE;

fn pass(p: &str) -> SecretString {
    SecretString::from(p.to_owned())
}

/// Klasör, veri klasörü ve şifreli dosya.
fn sealed(text: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let file = dir.path().join("not.py.age");
    fs::write(&file, vault::seal(&pass("elma"), text.as_bytes()).unwrap()).unwrap();
    (dir, data, file)
}

fn read(file: &Path) -> String {
    let (plain, _) = vault::unseal(&fs::read(file).unwrap(), &[pass("elma")]).unwrap();
    String::from_utf8(plain).unwrap()
}

/// Klasördeki hiçbir dosyada metin açıkta durmamalı.
fn assert_nowhere(dir: &Path, text: &str) {
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            assert_nowhere(&p, text);
        } else if let Ok(b) = fs::read(&p) {
            let found = b.windows(text.len()).any(|w| w == text.as_bytes());
            assert!(!found, "{} şifresiz metin içeriyor", p.display());
        }
    }
}

fn unlock(e: &mut Env, p: &str) {
    e.type_text(p);
    e.keys(NONE, Key::Enter);
}

fn ready(e: &mut Env) {
    e.until("açılsın", |a| {
        a.prompts.is_empty() && a.ws.docs.values().all(|d| !d.loading)
    });
}

fn wrong(e: &Env) -> bool {
    matches!(
        e.h.state().prompts.front(),
        Some(Prompt::Unlock { wrong: true, .. } | Prompt::Unseal { wrong: true, .. })
    )
}

#[test]
fn opens_with_password_and_saves_encrypted() {
    let (dir, data, file) = sealed("import os");
    let mut e = start(&data, &[&file]);
    assert_eq!(e.app().prompts.len(), 1);
    unlock(&mut e, "armut");
    e.until("yanlış parola", |a| !a.prompts.is_empty());
    assert!(wrong(&e));
    unlock(&mut e, "elma");
    ready(&mut e);
    assert_eq!(e.text(), "import os");
    // Dil, `.age` atılmış ada göre seçilir.
    assert_eq!(e.app().ws.active_doc().unwrap().hl.language().name, "Python");
    e.type_text("gizlimetin ");
    e.backup();
    assert_nowhere(dir.path(), "gizlimetin");
    e.keys(CTRL, Key::S);
    e.until("kaydet", |a| !a.ws.active_doc().unwrap().is_dirty());
    assert_eq!(read(&file), "gizlimetin import os");
    e.backup();
    assert_nowhere(dir.path(), "gizlimetin");
}

#[test]
fn save_as_keeps_the_encryption() {
    let (dir, data, file) = sealed("gizlimetin");
    let mut e = start(&data, &[&file]);
    unlock(&mut e, "elma");
    ready(&mut e);
    let other = dir.path().join("kopya.txt");
    e.dialogs.push(Some(other.clone()));
    e.app().queue.push(Cmd::SaveAs);
    e.until("kaydet", |a| {
        a.ws.active_doc().unwrap().path.as_deref() == Some(&*other)
    });
    e.until("bitsin", |a| a.ws.active_doc().unwrap().saving.is_none());
    assert_eq!(read(&other), "gizlimetin");
}

#[test]
fn one_password_opens_every_waiting_file() {
    let (dir, data, file) = sealed("bir");
    let second = dir.path().join("iki.age");
    fs::copy(&file, &second).unwrap();
    let mut e = start(&data, &[&file, &second]);
    assert_eq!(e.app().prompts.len(), 2);
    unlock(&mut e, "elma");
    ready(&mut e);
    assert!(e.app().ws.docs.values().all(|d| d.opened));
    // Aynı oturumda açılan başka dosya artık sormaz.
    let third = dir.path().join("uc.age");
    fs::copy(&file, &third).unwrap();
    e.app().open_path(third, None);
    e.until("üçüncü", |a| a.ws.active_doc().unwrap().opened);
    assert!(e.app().prompts.is_empty());
}

#[test]
fn unsaved_text_survives_restarts_and_a_cancelled_prompt() {
    let (dir, data, file) = sealed("asıl");
    let mut e = start(&data, &[&file]);
    unlock(&mut e, "elma");
    ready(&mut e);
    e.type_text("gizlimetin ");
    e.request_close();
    e.until("çıkış", |a| a.quit == Quit::Done);
    drop(e);
    assert_nowhere(dir.path(), "gizlimetin");
    // Vazgeçince sekme kapanır, taslak silinmez.
    let mut e = start(&data, &[]);
    assert!(matches!(e.app().prompts.front(), Some(Prompt::Unlock { .. })));
    e.keys(NONE, Key::Escape);
    e.until("kapanış", |a| a.prompts.is_empty());
    e.backup();
    e.request_close();
    e.until("çıkış", |a| a.quit == Quit::Done);
    drop(e);
    // Parola sorulurken çıkılırsa da kalır.
    let mut e = start(&data, &[]);
    assert_eq!(e.app().prompts.len(), 1);
    e.backup();
    e.request_close();
    e.until("çıkış", |a| a.quit == Quit::Done);
    drop(e);
    let mut e = start(&data, &[]);
    unlock(&mut e, "elma");
    ready(&mut e);
    assert_eq!(e.text(), "gizlimetin asıl");
    assert!(e.dirty());
    assert_eq!(read(&file), "asıl");
}

#[test]
fn cancelled_clean_file_is_not_asked_again() {
    let (_dir, data, file) = sealed("asıl");
    let mut e = start(&data, &[&file]);
    e.keys(NONE, Key::Escape);
    e.until("kapanış", |a| a.prompts.is_empty());
    e.backup();
    e.request_close();
    e.until("çıkış", |a| a.quit == Quit::Done);
    drop(e);
    assert!(start(&data, &[]).app().prompts.is_empty());
}

#[test]
fn encrypts_the_open_file_and_decrypts_it_again() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let file = dir.path().join("not.txt");
    let to = dir.path().join("not.txt.age");
    fs::write(&file, "gizlimetin").unwrap();
    let mut e = start(&data, &[&file]);
    e.app().add_quick(std::slice::from_ref(&file), None);
    e.app().queue.push(Cmd::Encrypt);
    e.h.run_steps(3);
    e.type_text("elma");
    e.keys(NONE, Key::Enter);
    // Parolalar aynı değilken şifrelenmez.
    e.type_text("elm");
    e.keys(NONE, Key::Enter);
    assert_eq!(e.app().prompts.len(), 1);
    assert!(file.exists());
    e.type_text("a");
    e.keys(NONE, Key::Enter);
    e.until("şifrele", |a| a.prompts.is_empty() && a.sealing.running == 0);
    assert!(!file.exists());
    assert_eq!(read(&to), "gizlimetin");
    assert_eq!(e.app().ws.active_doc().unwrap().path.as_deref(), Some(&*to));
    assert_eq!(e.app().quick.rows()[0].path.as_deref(), Some(&*to));
    // Düzenlenip kaydedilen hali de şifreli.
    e.keys(CTRL, Key::Home);
    e.app().show_active();
    e.h.run_steps(3);
    e.type_text("x");
    e.keys(CTRL, Key::S);
    e.until("kaydet", |a| !a.ws.active_doc().unwrap().is_dirty());
    assert_eq!(read(&to), "xgizlimetin");
    // Parola bilindiği için sorulmadan kalkar.
    e.app().queue.push(Cmd::Decrypt);
    e.until("kaldır", |_| file.exists() && !to.exists());
    e.until("bitsin", |a| a.sealing.running == 0);
    assert_eq!(fs::read_to_string(&file).unwrap(), "xgizlimetin");
    let d = e.app().ws.active_doc().unwrap();
    assert!(d.secret.is_none() && !d.is_dirty() && d.alert.is_none());
    e.keys(CTRL, Key::End);
    e.type_text("y");
    e.keys(CTRL, Key::S);
    e.until("kaydet", |a| !a.ws.active_doc().unwrap().is_dirty());
    assert_eq!(fs::read_to_string(&file).unwrap(), "xgizlimetiny");
}

#[test]
fn unsaved_file_is_not_encrypted_and_existing_target_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("not.txt");
    let to = dir.path().join("not.txt.age");
    fs::write(&file, "bir").unwrap();
    fs::write(&to, "başkası").unwrap();
    let mut e = start(&dir.path().join("data"), &[&file]);
    e.type_text("x");
    e.app().queue.push(Cmd::Encrypt);
    e.h.run_steps(3);
    assert!(e.app().prompts.is_empty());
    e.keys(CTRL, Key::Z);
    e.until("geri al", |a| !a.ws.active_doc().unwrap().is_dirty());
    e.app().start_seal(file.clone(), Some(pass("elma")), true);
    e.until("bitsin", |a| a.sealing.running == 0);
    assert_eq!(fs::read_to_string(&file).unwrap(), "bir");
    assert_eq!(fs::read_to_string(&to).unwrap(), "başkası");
    let d = e.app().ws.active_doc().unwrap();
    assert!(!d.loading && d.secret.is_none());
}

#[test]
fn decrypting_a_closed_file_asks_for_the_password() {
    let (dir, data, file) = sealed("asıl");
    let mut e = start(&data, &[]);
    e.app().toggle_seal(file.clone());
    e.until("soru", |a| {
        matches!(a.prompts.front(), Some(Prompt::Unseal { wrong: false, .. }))
    });
    unlock(&mut e, "armut");
    e.until("yanlış", |a| {
        matches!(a.prompts.front(), Some(Prompt::Unseal { wrong: true, .. }))
    });
    assert!(file.exists());
    unlock(&mut e, "elma");
    e.until("kaldır", |a| a.prompts.is_empty() && a.sealing.running == 0);
    assert_eq!(fs::read_to_string(dir.path().join("not.py")).unwrap(), "asıl");
    assert!(!file.exists());
}

#[test]
fn encrypted_file_is_not_run() {
    let (_dir, data, file) = sealed("print(1)");
    let mut e = start(&data, &[&file]);
    unlock(&mut e, "elma");
    ready(&mut e);
    e.app().queue.push(Cmd::Run);
    e.h.run_steps(3);
    assert!(!e.app().toasts.0.is_empty() && e.app().terminals.list.is_empty());
}

fn names(e: &Env) -> Vec<String> {
    let rows = e.h.state().quick.rows();
    rows.iter().map(|r| "-".repeat(r.depth) + &r.name).collect()
}

fn centre(e: &Env, label: &str) -> Pos2 {
    e.h.get_by_label(label).rect().center()
}

fn drag(e: &mut Env, from: Pos2, to: Pos2) {
    let press = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: NONE,
    };
    e.h.event(egui::Event::PointerMoved(from));
    e.h.event(press(from, true));
    e.h.run_steps(2);
    e.h.event(egui::Event::PointerMoved(from.lerp(to, 0.5)));
    e.h.run_steps(1);
    e.h.event(egui::Event::PointerMoved(to));
    e.h.run_steps(2);
    e.h.event(press(to, false));
    e.h.run_steps(3);
}

#[test]
fn quick_access_panel() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let (a, b) = (dir.path().join("a.txt"), dir.path().join("b.txt"));
    fs::write(&a, "AAA").unwrap();
    fs::write(&b, "BBB").unwrap();
    let mut e = start(&data, &[&a]);
    e.app().queue.push(Cmd::QuickAccess);
    e.h.run_steps(3);
    e.dialogs.push(Some(b.clone()));
    e.click("Choose files…");
    e.until("eklendi", |a| !a.quick.is_empty());
    // Yeni klasör, adı yazılmak üzere açılır.
    e.click("Add");
    e.click("New folder");
    e.type_text("İşler");
    e.keys(NONE, Key::Enter);
    assert_eq!(names(&e), ["b.txt", "İşler"]);
    e.click("Add");
    e.click("Add the open file");
    assert_eq!(names(&e), ["b.txt", "İşler", "a.txt"]);
    // Klasörün üstüne bırakılan dosya içine girer.
    let (from, to) = (centre(&e, "b.txt"), centre(&e, "İşler"));
    drag(&mut e, from, to);
    assert_eq!(names(&e), ["İşler", "-b.txt", "a.txt"]);
    e.click("b.txt");
    e.until("açıldı", |a| a.ws.active_doc().is_some_and(|d| d.opened));
    assert_eq!(e.text(), "BBB");
    // Kapanıp açılınca liste ve panel kalır.
    e.request_close();
    e.until("çıkış", |a| a.quit == Quit::Done);
    drop(e);
    let mut e = start(&data, &[]);
    assert_eq!(names(&e), ["İşler", "-b.txt", "a.txt"]);
    // Dolu klasör sorulmadan silinmez; dosyalara dokunulmaz.
    e.h.get_by_label("İşler").click_secondary();
    e.h.run_steps(4);
    e.click("Remove from the list");
    assert!(matches!(
        e.app().prompts.front(),
        Some(Prompt::RemoveFolder { .. })
    ));
    e.click("Remove from the list");
    assert_eq!(names(&e), ["a.txt"]);
    assert!(b.exists());
}

#[test]
fn files_dropped_on_the_panel_are_added() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a.txt"), dir.path().join("b.txt"));
    fs::write(&a, "AAA").unwrap();
    fs::write(&b, "BBB").unwrap();
    let mut e = start(&dir.path().join("data"), &[]);
    let r = e.app().quick.add_folder("K", None);
    r.unwrap();
    e.app().quick.finish_rename().unwrap();
    e.app().queue.push(Cmd::QuickAccess);
    e.h.run_steps(3);
    let at = centre(&e, "K");
    e.app().drop_files(vec![a.clone()], Some(at));
    assert_eq!(names(&e), ["K", "-a.txt"]);
    let docs = e.app().ws.docs.len();
    e.app().drop_files(vec![b.clone()], Some(Pos2::new(800.0, 300.0)));
    e.until("açıldı", |a| a.ws.active_doc().is_some_and(|d| d.opened));
    assert_eq!(e.text(), "BBB");
    assert_eq!(names(&e).len(), 2);
    assert!(e.app().ws.docs.len() >= docs);
}

#[test]
fn open_tabs_in_the_sidebar() {
    let dir = tempfile::tempdir().unwrap();
    let files = ["a.txt", "b.txt", "c.txt"].map(|n| dir.path().join(n));
    for f in &files {
        fs::write(f, f.file_name().unwrap().to_str().unwrap()).unwrap();
    }
    let mut e = start(&dir.path().join("data"), &files.each_ref().map(|f| &**f));
    e.app().queue.push(Cmd::OpenTabs);
    e.h.run_steps(3);
    let at = |e: &Env, n: &str| {
        let mut all = e.h.get_all_by_role_and_label(egui::accesskit::Role::ListItem, n);
        all.next().unwrap().rect().center()
    };
    let order = |e: &Env| -> Vec<String> {
        let ws = &e.h.state().ws;
        let tabs = ws.panes[0].tabs.iter();
        tabs.map(|t| ws.docs[&t.doc].file_name().unwrap()).collect()
    };
    let click = |e: &mut Env, pos, button| {
        for pressed in [true, false] {
            e.h.event(egui::Event::PointerMoved(pos));
            e.h.event(egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: NONE,
            });
            e.h.run_steps(2);
        }
    };
    let b = at(&e, "b.txt");
    click(&mut e, b, PointerButton::Primary);
    assert_eq!(e.text(), "b.txt");
    let (a, c) = (at(&e, "a.txt"), at(&e, "c.txt"));
    drag(&mut e, a, c + egui::vec2(0.0, 4.0));
    assert_eq!(order(&e), ["b.txt", "c.txt", "a.txt"]);
    let c = at(&e, "c.txt");
    click(&mut e, c, PointerButton::Middle);
    assert_eq!(order(&e), ["b.txt", "a.txt"]);
    // Sekmeler tek yerde görünür: panel kapanınca ya da değişince çubuk geri gelir.
    let bar = |e: &Env| e.h.query_all_by_role(egui::accesskit::Role::Tab).count();
    assert_eq!(bar(&e), 0);
    e.app().queue.push(Cmd::QuickAccess);
    e.h.run_steps(3);
    assert_eq!(bar(&e), 2);
    e.app().queue.push(Cmd::OpenTabs);
    e.h.run_steps(3);
    assert_eq!(bar(&e), 0);
    e.app().queue.push(Cmd::OpenTabs);
    e.h.run_steps(3);
    assert!(!e.app().settings.sidebar);
    assert_eq!(bar(&e), 2);
}
