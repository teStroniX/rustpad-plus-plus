//! İncelemede bulunan veri kaybı hatalarının tekrarı.
use super::{Env, start};
use crate::commands::Cmd;
use crate::documents::DiskAlert;
use crate::files::SaveOutcome;
use crate::jobs::{DialogResult, Fault};
use crate::lifecycle::Quit;
use crate::prompts::{Answer, Prompt};
use egui::{Key, Modifiers};
use rp_text::Eol;
use std::fs;
use std::path::{Path, PathBuf};

const CTRL: Modifiers = Modifiers::COMMAND;

pub struct Dir {
    _tmp: tempfile::TempDir,
    pub data: PathBuf,
    pub file: PathBuf,
}

pub fn dir(content: &str) -> Dir {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("dosya.txt");
    fs::write(&file, content).unwrap();
    Dir {
        data: tmp.path().join("data"),
        file,
        _tmp: tmp,
    }
}

fn save(e: &mut Env) {
    e.keys(CTRL, Key::S);
    e.until("kayıt", |a| {
        a.ws.docs.values().all(|d| d.saving.is_none() && !d.is_dirty())
    });
}

/// Normal çıkış; soru sorulmadan bitmeli.
fn quit(mut e: Env) {
    e.request_close();
    e.until("çıkış", |a| a.quit == Quit::Done);
}

fn restart(data: &Path) -> Env {
    start(data, &[])
}

#[test]
fn n1a_deleted_after_save_survives_quit() {
    let d = dir("");
    let mut e = start(&d.data, &[&d.file]);
    e.type_text("önemli");
    e.backup();
    save(&mut e);
    e.backup();
    fs::remove_file(&d.file).unwrap();
    e.until("silinme", |a| {
        a.ws.active_doc().unwrap().alert == Some(DiskAlert::Deleted)
    });
    quit(e);
    let e = restart(&d.data);
    assert_eq!(e.text(), "önemli");
    assert!(e.dirty());
}

#[test]
fn n1a_keep_mine_after_save_survives_quit() {
    let d = dir("");
    let mut e = start(&d.data, &[&d.file]);
    e.type_text("benim");
    e.backup();
    save(&mut e);
    e.backup();
    fs::write(&d.file, "başkasının").unwrap();
    e.until("değişim", |a| a.ws.active_doc().unwrap().alert.is_some());
    e.click("Keep mine");
    quit(e);
    assert_eq!(restart(&d.data).text(), "benim");
}

#[test]
fn n1b_undo_after_save_survives_quit() {
    let d = dir("");
    let mut e = start(&d.data, &[&d.file]);
    e.type_text("x");
    e.backup();
    e.keys(CTRL, Key::D);
    save(&mut e);
    e.backup();
    e.keys(CTRL, Key::Z);
    assert_eq!(e.text(), "x");
    quit(e);
    assert_eq!(restart(&d.data).text(), "x");
}

#[test]
fn n1c_format_change_after_save_survives_quit() {
    let d = dir("");
    let mut e = start(&d.data, &[&d.file]);
    e.type_text("x");
    e.backup();
    save(&mut e);
    e.backup();
    e.app().queue.push(Cmd::Eol(Eol::Cr));
    e.h.run_steps(3);
    quit(e);
    let mut e = restart(&d.data);
    assert_eq!(e.text(), "x");
    assert_eq!(e.app().ws.active_doc().unwrap().format.eol, Eol::Cr);
    assert!(e.dirty());
}

#[test]
fn n2_unreadable_backup_does_not_block_others() {
    let d = dir("");
    let first = start(&d.data, &[]);
    let mut second = start(&d.data, &[]);
    second.type_text("sağlam");
    second.keys(CTRL, Key::N);
    second.type_text("bozuk");
    second.backup();
    let id = second.app().ws.active_id().unwrap();
    let file = second.app().ws.docs[&id].backup.clone().unwrap().file;
    drop((first, second));
    // Yedeğin yerinde okunamayan bir şey var.
    let bad = d.data.join("backup").join("slot-1").join(file);
    fs::remove_file(&bad).unwrap();
    fs::create_dir(&bad).unwrap();
    let mut e = restart(&d.data);
    assert_eq!(e.text(), "sağlam");
    assert!(!e.app().toasts.0.is_empty(), "kullanıcıya söylenmeli");
    e.backup();
    assert!(bad.exists());
    drop(e);
    // Sorun düzelince içerik sonraki açılışta gelir; ilki yinelenmez.
    fs::remove_dir(&bad).unwrap();
    fs::write(&bad, "bozuk").unwrap();
    let mut e = restart(&d.data);
    let mut lens: Vec<_> = e
        .app()
        .ws
        .docs
        .values()
        .map(|d| d.buffer.snapshot().len())
        .collect();
    lens.sort_unstable();
    assert_eq!(lens, ["bozuk".len(), "sağlam".len()]);
}

#[test]
fn n5_cancelled_quit_restores_backup() {
    let d = dir("");
    let mut e = start(&d.data, &[]);
    e.type_text("vazgeçildi");
    let id = e.app().ws.active_id().unwrap();
    let ctx = e.h.ctx.clone();
    let frame = eframe::Frame::_new_kittest();
    e.app()
        .answer(Prompt::Quit { docs: vec![id] }, Answer::Secondary, &ctx, &frame);
    let error = String::new();
    e.app()
        .answer(Prompt::BackupFailed { error }, Answer::Cancel, &ctx, &frame);
    e.backup();
    drop(e);
    assert_eq!(restart(&d.data).text(), "vazgeçildi");
}

#[test]
fn n6_undo_restores_line_ending_format() {
    let d = dir("a\r\nb");
    let mut e = start(&d.data, &[&d.file]);
    let eol = |e: &mut Env| e.app().ws.active_doc().unwrap().format.eol;
    let convert = |e: &mut Env, to| {
        e.app().queue.push(Cmd::Eol(to));
        e.h.run_steps(3);
    };
    assert_eq!(eol(&mut e), Eol::CrLf);
    for to in [Eol::Lf, Eol::Cr] {
        convert(&mut e, to);
        assert_eq!((e.text().as_str(), eol(&mut e)), ("a\nb", to));
        e.keys(CTRL, Key::Z);
        assert_eq!((e.text().as_str(), eol(&mut e)), ("a\r\nb", Eol::CrLf));
        assert!(!e.dirty());
        e.keys(CTRL, Key::Y);
        assert_eq!((e.text().as_str(), eol(&mut e)), ("a\nb", to));
        e.keys(CTRL, Key::Z);
    }
    // Geri alınca yeni satırlar da eski biçimde yazılır.
    e.keys(Modifiers::NONE, Key::Enter);
    assert_eq!(e.text(), "\r\na\r\nb");
    e.keys(CTRL, Key::Z);
    // LF -> CR metni değiştirmez; sonraki yazmanın geri alınması biçimi bozmaz.
    convert(&mut e, Eol::Lf);
    e.type_text("x");
    convert(&mut e, Eol::Cr);
    e.keys(CTRL, Key::Z);
    assert_eq!((e.text().as_str(), eol(&mut e)), ("a\nb", Eol::Cr));
    // LF -> CRLF yönü.
    e.keys(CTRL, Key::Z);
    convert(&mut e, Eol::Lf);
    convert(&mut e, Eol::CrLf);
    e.keys(CTRL, Key::Z);
    assert_eq!((e.text().as_str(), eol(&mut e)), ("a\nb", Eol::Lf));
    e.keys(CTRL, Key::Y);
    assert_eq!((e.text().as_str(), eol(&mut e)), ("a\r\nb", Eol::CrLf));
}

#[test]
fn n7_quit_waits_for_loading_backup() {
    let d = dir("");
    let mut e = start(&d.data, &[]);
    e.type_text("taslak");
    e.backup();
    e.app().ws.active_mut().unwrap().1.loading = true;
    e.request_close();
    e.h.run_steps(5);
    assert_eq!(e.app().quit, Quit::Pending);
    e.app().ws.active_mut().unwrap().1.loading = false;
    e.until("çıkış", |a| a.quit == Quit::Done);
    drop(e);
    assert_eq!(restart(&d.data).text(), "taslak");
}

#[test]
fn n10_save_as_survives_failed_running_save() {
    let d = dir("");
    let mut e = start(&d.data, &[&d.file]);
    e.type_text("a");
    let id = e.app().ws.active_id().unwrap();
    let old = d.file.clone();
    let new = d.file.with_file_name("yeni.txt");
    let frame = eframe::Frame::_new_kittest();
    e.app().ws.active_mut().unwrap().1.begin_save(old).unwrap();
    e.app()
        .on_dialog(DialogResult::SaveAs(id, Some(new.clone())), &frame);
    e.app().on_saved(id, SaveOutcome::Failed(Fault::Panic));
    e.until("farklı kaydet", |a| {
        a.ws.active_doc().unwrap().path.as_ref() == Some(&new)
    });
    assert_eq!(fs::read_to_string(&new).unwrap(), "a");
}

#[test]
fn n11_targets_are_probed_in_background() {
    let d = dir("içerik");
    let mut e = start(&d.data, &[]);
    let missing = d.file.with_file_name("olmayan.rs");
    let root = d.file.parent().unwrap().to_path_buf();
    for p in [&d.file, &missing, &root] {
        e.app().open_target(p.clone(), None);
        // Diskin yanıtı beklenmez.
        assert!(e.app().ws.active_doc().unwrap().loading);
    }
    e.until("açılış", |a| a.ws.docs.values().all(|d| !d.loading));
    assert_eq!(e.app().tree.root.as_ref(), Some(&root));
    assert_eq!(e.app().ws.docs.len(), 2);
    let id = e.app().ws.find_path(&missing).unwrap();
    let new = &e.app().ws.docs[&id];
    assert!(!new.is_dirty() && new.stamp.is_none());
    assert_eq!(new.hl.language().name, "Rust");
}
