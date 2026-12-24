//! Uygulama içinden güncelleme; ağ yerine sahte kaynak kullanılır.
use super::{Env, start};
use crate::commands::Cmd;
use crate::update::tests::json;
use crate::update::{Problem, Source};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// `found` sürümünü yayımlayan kaynakla açılmış uygulama; denetim sayısını da verir.
fn setup(dir: &Path, found: &'static str) -> (Env, Arc<AtomicUsize>) {
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    let mut e = start(&dir.join("data"), &[]);
    let exe = dir.join("rustpad.exe");
    fs::write(&exe, "eski").unwrap();
    let u = &mut e.app().updates;
    u.exe = Some(exe);
    u.source = Source {
        latest: Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
            Ok(json(found, b"yeni"))
        }),
        fetch: Arc::new(|_, to, _| fs::write(to, "yeni").map_err(|e| Problem::Place(e.to_string()))),
    };
    (e, asked)
}

#[test]
fn a_new_version_is_offered_and_installed_on_approval() {
    let d = tempfile::tempdir().unwrap();
    let (mut e, _) = setup(d.path(), "99.0.0");
    let exe = d.path().join("rustpad.exe");
    e.app().check_updates();
    e.until("denetim", |a| a.updates.found.is_some());
    e.h.run_steps(3);
    // Sorulmadan pencere açılmaz ve hiçbir şey indirilmez.
    assert!(!e.app().updates.open);
    e.click("New version: 99.0.0");
    e.h.run_steps(3);
    let installed = format!("Installed version: {}", env!("CARGO_PKG_VERSION"));
    assert!(e.sees(&installed));
    e.click("Later");
    e.h.run_steps(3);
    assert!(!e.app().has_modal());
    assert_eq!(fs::read(&exe).unwrap(), b"eski");
    e.app().queue.push(Cmd::Updates);
    e.h.run_steps(3);
    e.click("Download and install");
    e.until("kurulum", |a| a.updates.ready);
    assert_eq!(fs::read(&exe).unwrap(), b"yeni");
    e.h.run_steps(3);
    e.click("Later");
    e.h.run_steps(3);
    assert!(e.sees("Restart"));
}

#[test]
fn a_bad_download_leaves_the_program() {
    let d = tempfile::tempdir().unwrap();
    let (mut e, _) = setup(d.path(), "99.0.0");
    e.app().updates.source.fetch =
        Arc::new(|_, to, _| fs::write(to, "yanl").map_err(|e| Problem::Place(e.to_string())));
    e.app().open_updates();
    e.until("denetim", |a| a.updates.found.is_some());
    e.app().install_update();
    e.until("hata", |a| a.updates.problem == Some(Problem::Mismatch));
    assert_eq!(fs::read(d.path().join("rustpad.exe")).unwrap(), b"eski");
    assert!(!e.app().updates.ready);
}

#[test]
fn versions_are_checked_once_a_day_and_only_if_allowed() {
    let d = tempfile::tempdir().unwrap();
    // Zamanı gelmiş denetimi yapar ve toplamı verir.
    let round = |allowed: bool, found| {
        let (mut e, asked) = setup(d.path(), found);
        e.app().settings.update_check = allowed;
        e.app().check_updates_now();
        e.h.run_steps(3);
        e.until("bitsin", |a| !a.updates.checking);
        asked.load(Ordering::SeqCst)
    };
    assert_eq!(round(false, "0.0.1"), 0);
    assert_eq!(round(true, "0.0.1"), 1);
    // Yeni açılışta da gün dolmadan sorulmaz.
    assert_eq!(round(true, "0.0.1"), 0);
    let state = d.path().join("data/state.toml");
    let text = fs::read_to_string(&state).unwrap();
    let old: String = text
        .lines()
        .map(|l| {
            if l.starts_with("update_checked") {
                "update_checked = 5\n".to_owned()
            } else {
                format!("{l}\n")
            }
        })
        .collect();
    fs::write(&state, old).unwrap();
    assert_eq!(round(true, "99.0.0"), 1);
    // Yeni sürüm biliniyorsa sonraki açılışta hemen gösterilir.
    assert_eq!(round(true, "99.0.0"), 1);
}
