use super::{Env, start};
use crate::commands::Cmd;
use crate::documents::DiskAlert;
use crate::lifecycle::Quit;
use crate::prompts::Prompt;
use egui::{Key, Modifiers};
use std::fs;
use std::path::PathBuf;

const CTRL: Modifiers = Modifiers::COMMAND;

fn setup(content: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("dosya.txt");
    fs::write(&file, content).unwrap();
    let data = dir.path().join("data");
    (dir, data, file)
}

fn wait_saved(e: &mut Env) {
    e.until("kayıt", |a| a.ws.docs.values().all(|d| d.saving.is_none()));
}

#[test]
fn open_edit_save_and_focus_existing() {
    let (_d, data, file) = setup("merhaba");
    let mut e = start(&data, &[&file]);
    assert_eq!(e.app().ws.docs.len(), 1, "boş sekme yerini bırakmalı");
    e.type_text("x");
    e.app().open_path(crate::tests::other_case(&file), None);
    assert_eq!(e.app().ws.docs.len(), 1);
    e.keys(CTRL, Key::S);
    wait_saved(&mut e);
    assert_eq!(fs::read_to_string(&file).unwrap(), "xmerhaba");
    assert!(!e.dirty());
}

#[test]
fn typing_during_save_stays_dirty() {
    let (_d, data, file) = setup("");
    let mut e = start(&data, &[&file]);
    e.type_text("a");
    let frame = eframe::Frame::_new_kittest();
    let id = e.app().ws.active_id().unwrap();
    e.app().save_doc(id, &frame);
    // Kayıt sonucu işlenmeden önce yeni düzenleme.
    let edit = rp_text::Edit {
        range: 1..1,
        insert: b"b".to_vec(),
    };
    assert!(e.app().apply_edits(&[edit], vec![rp_text::Selection::caret(2)]));
    wait_saved(&mut e);
    assert_eq!(fs::read_to_string(&file).unwrap(), "a");
    assert!(e.dirty());
}

#[test]
fn close_prompt_save_as_and_cancel() {
    let (d, data, _) = setup("");
    let mut e = start(&data, &[]);
    e.type_text("içerik");
    e.keys(CTRL, Key::W);
    assert!(matches!(e.app().prompts[0], Prompt::Close { .. }));
    e.click("Cancel");
    assert_eq!(e.text(), "içerik");
    // Kaydetme penceresinden vazgeçilirse sekme kapanmaz.
    e.keys(CTRL, Key::W);
    e.dialogs.push(None);
    e.click("Save");
    assert_eq!(e.text(), "içerik");
    e.keys(CTRL, Key::W);
    let target = d.path().join("yeni.txt");
    e.dialogs.push(Some(target.clone()));
    e.click("Save");
    e.until("kapanış", |a| a.ws.active_doc().unwrap().is_pristine());
    assert_eq!(fs::read_to_string(&target).unwrap(), "içerik");
}

#[test]
fn failed_save_keeps_tab_and_reports() {
    let (d, data, _) = setup("");
    let mut e = start(&data, &[]);
    e.type_text("a");
    e.keys(CTRL, Key::W);
    e.dialogs.push(Some(d.path().join("yok").join("a.txt")));
    e.click("Save");
    e.until("hata", |a| !a.toasts.0.is_empty());
    assert_eq!(e.text(), "a");
    assert!(e.dirty());
}

#[test]
fn external_change_prompts_and_never_overwrites() {
    let (_d, data, file) = setup("bir");
    let mut e = start(&data, &[&file]);
    fs::write(&file, "dışarıdan").unwrap();
    e.until("uyarı", |a| {
        matches!(a.ws.active_doc().unwrap().alert, Some(DiskAlert::Changed(_)))
    });
    assert_eq!(e.text(), "bir", "sormadan yüklenmemeli");
    // Vazgeçilince uyarı çubuğu kalır, aynı değişiklik yeniden sorulmaz.
    e.until("soru", |a| {
        matches!(a.prompts.front(), Some(Prompt::Changed { .. }))
    });
    e.click("Cancel");
    e.h.run_steps(5);
    assert!(e.app().prompts.is_empty());
    e.type_text("x");
    e.keys(CTRL, Key::S);
    e.until("soru", |a| !a.prompts.is_empty());
    assert_eq!(fs::read_to_string(&file).unwrap(), "dışarıdan");
    e.click("Cancel");
    e.click("Reload and discard changes");
    e.until("yükleme", |a| {
        let d = a.ws.active_doc().unwrap();
        !d.loading && !d.is_dirty()
    });
    assert_eq!(e.text(), "dışarıdan");
    assert!(e.app().ws.active_doc().unwrap().alert.is_none());
    // Silinen dosyanın içeriği korunur ve kirli sayılır.
    fs::remove_file(&file).unwrap();
    e.until("silinme", |a| {
        a.ws.active_doc().unwrap().alert == Some(DiskAlert::Deleted)
    });
    assert!(e.dirty());
    e.click("Keep mine");
    e.keys(CTRL, Key::S);
    wait_saved(&mut e);
    assert_eq!(fs::read_to_string(&file).unwrap(), "dışarıdan");
}

#[test]
fn unencodable_offers_utf8() {
    let (_d, data, file) = setup("a");
    let mut e = start(&data, &[&file]);
    e.type_text("Ωл");
    let a = e.app();
    a.ws.active_mut().unwrap().1.format.encoding = encoding_rs::WINDOWS_1254;
    e.keys(CTRL, Key::S);
    e.until("soru", |a| {
        matches!(a.prompts.front(), Some(Prompt::Unencodable { .. }))
    });
    assert_eq!(fs::read_to_string(&file).unwrap(), "a");
    e.click("Save as UTF-8");
    wait_saved(&mut e);
    assert_eq!(fs::read_to_string(&file).unwrap(), "Ωлa");
}

#[test]
fn crash_restores_everything_once() {
    let (_d, data, file) = setup("satır\nikinci\n");
    let mut e = start(&data, &[&file]);
    e.keys(Modifiers::NONE, Key::ArrowDown);
    e.keys(CTRL, Key::F2);
    e.keys(CTRL, Key::N);
    e.type_text("kaydedilmedi");
    e.backup();
    // Çökme: çıkış akışı çalışmadan düşürülür.
    drop(e);
    for _ in 0..2 {
        let mut e = start(&data, &[]);
        assert_eq!(e.text(), "kaydedilmedi");
        assert!(e.dirty());
        assert_eq!(e.app().ws.docs.len(), 2);
        assert_eq!(e.app().ws.active_tab().unwrap().view.primary().head, 12);
        e.keys(CTRL, Key::Tab);
        e.h.run_steps(3);
        assert_eq!(e.text(), "satır\nikinci\n");
        assert!(!e.dirty());
        let view = &e.app().ws.active_tab().unwrap().view;
        assert_eq!((view.primary().head, view.bookmarks()), (7, &[7][..]));
        e.keys(CTRL, Key::Tab);
        e.backup();
    }
}

#[test]
fn second_instance_keeps_first_session() {
    let (_d, data, _) = setup("");
    let mut a = start(&data, &[]);
    a.type_text("A");
    a.backup();
    let mut b = start(&data, &[]);
    assert_eq!(b.text(), "");
    b.type_text("B");
    b.backup();
    drop((a, b));
    let mut c = start(&data, &[]);
    assert_eq!(c.app().ws.docs.len(), 2);
}

#[test]
fn quit_backs_up_without_asking() {
    let (_d, data, _) = setup("");
    let mut e = start(&data, &[]);
    e.type_text("taslak");
    e.request_close();
    e.until("çıkış", |a| a.quit == Quit::Done);
    drop(e);
    let e = start(&data, &[]);
    assert_eq!(e.text(), "taslak");
}

#[test]
fn quit_asks_when_session_restore_is_off() {
    let (_d, data, file) = setup("a");
    let mut e = start(&data, &[&file]);
    e.app().settings.restore_session = false;
    e.type_text("x");
    e.request_close();
    assert!(matches!(e.app().prompts[0], Prompt::Quit { .. }));
    e.click("Cancel");
    assert_eq!(e.app().quit, Quit::No);
    e.request_close();
    e.click("Save all");
    e.until("çıkış", |a| a.quit == Quit::Done);
    assert_eq!(fs::read_to_string(&file).unwrap(), "xa");
    drop(e);
    let e = start(&data, &[]);
    assert_eq!(e.text(), "", "oturum geri yüklenmemeli");
}

#[test]
fn quit_discard_drops_changes() {
    let (_d, data, file) = setup("a");
    let mut e = start(&data, &[&file]);
    e.app().settings.restore_session = false;
    e.type_text("x");
    e.request_close();
    e.click("Don't save");
    e.until("çıkış", |a| a.quit == Quit::Done);
    assert_eq!(fs::read_to_string(&file).unwrap(), "a");
}

#[test]
fn folder_search_jumps_to_hit() {
    let (d, data, _) = setup("");
    let src = d.path().join("src");
    fs::create_dir(&src).unwrap();
    fs::write(src.join("a.txt"), "x\ny iğne z\n").unwrap();
    let mut e = start(&data, &[]);
    let a = e.app();
    a.folder.root = src.to_string_lossy().into_owned();
    a.folder.query.pattern = "iğne".into();
    a.folder.open = true;
    let jobs = a.jobs.clone();
    a.folder.start(&jobs, true);
    e.until("sonuç", |a| !a.folder.running);
    assert_eq!(e.app().folder.total, 1);
    e.app().open_hit(0, 0);
    e.until("açılış", |a| !a.ws.active_doc().unwrap().loading);
    e.h.run_steps(2);
    assert_eq!(e.app().ws.active_tab().unwrap().view.primary().range(), 4..9);
    e.app().folder.root = "Q:/yok/yok".into();
    e.app().folder.start(&jobs, true);
    e.until("hata", |a| !a.folder.running);
    assert!(e.app().folder.error.is_some());
}

#[test]
fn close_all_asks_one_by_one() {
    let (_d, data, _) = setup("");
    let mut e = start(&data, &[]);
    e.type_text("1");
    e.keys(CTRL, Key::N);
    e.type_text("2");
    e.app().queue.push(Cmd::CloseAll);
    e.h.run_steps(3);
    assert_eq!(e.app().prompts.len(), 1);
    e.click("Don't save");
    assert_eq!((e.app().prompts.len(), e.app().ws.docs.len()), (1, 1));
    e.click("Cancel");
    assert_eq!(e.app().ws.docs.len(), 1);
    assert!(e.dirty());
}

#[test]
fn changed_file_is_offered_when_its_tab_is_shown() {
    let (d, data, file) = setup("bir");
    let other = d.path().join("b.txt");
    fs::write(&other, "öteki").unwrap();
    let mut e = start(&data, &[&file, &other]);
    assert_eq!(e.text(), "öteki");
    fs::write(&file, "dışarıdan").unwrap();
    e.until("uyarı", |a| a.ws.docs.values().any(|d| d.alert.is_some()));
    e.h.run_steps(5);
    assert!(e.app().prompts.is_empty(), "arka plandaki sekme için sorulmaz");
    e.app().open_target(file.clone(), None);
    e.until("soru", |a| !a.prompts.is_empty());
    e.click("Reload");
    e.until("yükleme", |a| {
        a.ws.active_doc().is_some_and(|d| !d.loading && d.alert.is_none())
    });
    assert_eq!(e.text(), "dışarıdan");
    // Kaydedilmemiş değişiklikle: bendeki kalır.
    e.type_text("x");
    fs::write(&file, "üçüncü sürüm").unwrap();
    e.until("soru", |a| !a.prompts.is_empty());
    e.click("Keep mine");
    e.h.run_steps(5);
    assert!(e.app().prompts.is_empty() && e.dirty());
    assert_eq!(e.text(), "xdışarıdan");
}

#[test]
fn tab_menu_renames_the_file() {
    use egui_kittest::kittest::Queryable;
    let (d, data, file) = setup("içerik");
    let taken = d.path().join("dolu.txt");
    fs::write(&taken, "dolu").unwrap();
    let mut e = start(&data, &[&file]);
    e.type_text("x");
    let name = file.file_name().unwrap().to_str().unwrap().to_owned();
    e.h.get_by_role_and_label(egui::accesskit::Role::Tab, &name)
        .click_secondary();
    e.h.run_steps(4);
    e.click("Rename…");
    let field = |e: &mut Env, name: &str| {
        let i = &mut e.app().renaming.as_mut().unwrap().name;
        name.clone_into(i);
        e.keys(Modifiers::NONE, Key::Enter);
    };
    // Yazılan, uzantıya dokunmadan adın yerini alır.
    e.type_text("yeni");
    assert_eq!(e.app().renaming.as_ref().unwrap().name, "yeni.txt");
    // Var olan dosyanın üzerine yazılmaz, geçersiz ad reddedilir.
    for bad in ["dolu.txt", "a/b.txt", ""] {
        field(&mut e, bad);
        assert!(e.app().renaming.as_ref().unwrap().error.is_some(), "{bad}");
    }
    assert_eq!(fs::read_to_string(&taken).unwrap(), "dolu");
    field(&mut e, "yeni.rs");
    assert!(e.app().renaming.is_none());
    let to = d.path().join("yeni.rs");
    assert!(!file.exists());
    assert_eq!(fs::read_to_string(&to).unwrap(), "içerik");
    // Yazılanlar ve kaydetme yeni adla sürer; ad değişikliği dışarıdan değişim sanılmaz.
    std::thread::sleep(std::time::Duration::from_millis(100));
    e.h.run_steps(5);
    {
        let doc = e.app().ws.active_doc().unwrap();
        assert_eq!(doc.path.as_deref(), Some(to.as_path()));
        assert_eq!(doc.hl.language().name, "Rust");
        assert!(doc.is_dirty() && doc.alert.is_none());
    }
    e.keys(CTRL, Key::S);
    wait_saved(&mut e);
    assert_eq!(fs::read_to_string(&to).unwrap(), "xiçerik");
    assert!(!file.exists());
    let recent = &e.app().state.recent;
    assert!(recent.iter().any(|r| r.ends_with("yeni.rs")) && !recent.iter().any(|r| r.ends_with(&name)));
}
