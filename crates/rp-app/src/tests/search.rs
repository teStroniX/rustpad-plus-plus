//! Klasörde arama ve değiştirme.
use super::{Env, start};
use crate::commands::Cmd;
use crate::folder_replace::What;
use crate::folder_search::Row;
use crate::settings::SidebarView;
use egui::{Key, Modifiers};
use std::fs;
use std::path::{Path, PathBuf};

const CTRL: Modifiers = Modifiers::COMMAND;

/// `src` klasöründe verilen dosyalar; klasör panelde açıktır.
fn setup(files: &[(&str, &[u8])], open: &[&str]) -> (tempfile::TempDir, PathBuf, Env) {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src");
    for (n, t) in files {
        let p = src.join(n);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, t).unwrap();
    }
    let open: Vec<_> = open.iter().map(|n| src.join(n)).collect();
    let open: Vec<&Path> = open.iter().map(PathBuf::as_path).collect();
    let mut e = start(&dir.path().join("data"), &open);
    e.app().set_folder(src.clone());
    (dir, src, e)
}

fn settle(e: &mut Env) {
    e.until("arama", |a| {
        let f = &a.folder;
        f.due.is_none() && !f.running && !f.replacing && f.is_synced()
    });
    e.until("kayıt", |a| a.ws.docs.values().all(|d| d.saving.is_none()));
}

fn search(e: &mut Env, pattern: &str) {
    e.keys(CTRL | Modifiers::SHIFT, Key::F);
    e.keys(CTRL, Key::A);
    e.type_text(pattern);
    settle(e);
}

/// Görünen eşleşmelerin dosyası ve satırı.
fn shown(e: &mut Env) -> Vec<String> {
    let f = &e.app().folder;
    let hit = |r: &Row| match *r {
        Row::Hit(g, h) => Some(format!("{}:{}", f.groups[g].name, f.groups[g].hits[h].hit.text)),
        Row::File(_) => None,
    };
    f.rows.iter().filter_map(hit).collect()
}

fn read(p: &Path) -> String {
    String::from_utf8(fs::read(p).unwrap()).unwrap()
}

#[test]
fn typing_searches_and_results_open() {
    let files: &[(&str, &[u8])] = &[
        ("a.txt", b"x\ny igne z\n"),
        ("alt/b.txt", b"igne\nigne"),
        ("c.md", b"bos"),
    ];
    let (_d, _, mut e) = setup(files, &[]);
    search(&mut e, "igne");
    assert_eq!(e.app().settings.sidebar_view, SidebarView::Search);
    assert_eq!(shown(&mut e), ["a.txt:y igne z", "b.txt:igne", "b.txt:igne"]);
    assert_eq!(e.app().folder.groups[1].dir, "alt");
    // F4 sırayla gezer ve sonda başa döner; odak editöre geçer.
    let place = |e: &mut Env| {
        e.until("açılış", |a| !a.ws.active_doc().unwrap().loading);
        e.h.run_steps(2);
        let (tab, doc) = e.app().ws.active().unwrap();
        (doc.file_name().unwrap(), tab.view.primary().range())
    };
    e.keys(Modifiers::NONE, Key::F4);
    assert_eq!(place(&mut e), ("a.txt".into(), 4..8));
    e.keys(Modifiers::NONE, Key::F4);
    e.keys(Modifiers::NONE, Key::F4);
    assert_eq!(place(&mut e), ("b.txt".into(), 5..9));
    e.keys(Modifiers::NONE, Key::F4);
    assert_eq!(place(&mut e).0, "a.txt");
    e.keys(Modifiers::SHIFT, Key::F4);
    assert_eq!(place(&mut e), ("b.txt".into(), 5..9));
    // Kalıplar ve olmayan klasör.
    e.app().folder.exclude = "alt".into();
    e.app().start_folder_search();
    settle(&mut e);
    assert_eq!(shown(&mut e), ["a.txt:y igne z"]);
    e.app().folder.root = Some("Q:/yok/yok".into());
    e.app().start_folder_search();
    settle(&mut e);
    assert!(e.app().folder.error.is_some() && e.app().folder.rows.is_empty());
}

#[test]
fn results_follow_unsaved_text() {
    let (_d, _, mut e) = setup(&[("a.txt", b"igne\nson"), ("b.txt", b"igne")], &["a.txt"]);
    e.type_text("igne ");
    search(&mut e, "igne");
    assert_eq!(
        shown(&mut e),
        ["a.txt:igne igne", "a.txt:igne igne", "b.txt:igne"]
    );
    e.app().folder.dismiss(Row::Hit(0, 1));
    // Yazdıkça sonuçlar değişir, listeden çıkarılan geri gelmez.
    let edit = rp_text::Edit {
        range: 0..0,
        insert: b"yeni igne\n".to_vec(),
    };
    assert!(e.app().apply_edits(&[edit], vec![rp_text::Selection::caret(0)]));
    e.h.step();
    assert!(!e.app().folder.is_synced());
    settle(&mut e);
    assert_eq!(
        shown(&mut e),
        ["a.txt:yeni igne", "a.txt:igne igne", "b.txt:igne"]
    );
    // Kaydedilmeden kapatılınca diskteki hali aranır.
    let id = e.app().ws.active_id().unwrap();
    e.app().ws.remove_doc(id);
    settle(&mut e);
    assert_eq!(shown(&mut e), ["a.txt:igne", "b.txt:igne"]);
}

#[test]
fn replace_all_and_undo() {
    let files: &[(&str, &[u8])] = &[
        ("acik.txt", b"foo 1\r\n"),
        ("degisen.txt", b"foo 2"),
        ("eski.txt", b"\xFEFoo\xFD foo\r\nfoo"),
        ("kirli.txt", b"foo 3"),
        ("kod.rs", b"foo_a FOO foo"),
    ];
    let (_d, src, mut e) = setup(files, &["kirli.txt", "acik.txt"]);
    e.app().ws.panes[0].active = 0;
    e.h.run_steps(2);
    e.type_text("x");
    search(&mut e, "foo");
    e.keys(CTRL | Modifiers::SHIFT, Key::H);
    assert_eq!(e.app().folder.total, 10 - 1);
    // Aramadan sonra dışarıda değişen dosyaya dokunulmaz.
    fs::write(src.join("degisen.txt"), "foo 2 ve foo").unwrap();
    // Listeden çıkarılan eşleşme değişmez.
    let kod = e
        .app()
        .folder
        .groups
        .iter()
        .position(|g| g.name == "kod.rs")
        .unwrap();
    e.app().folder.dismiss(Row::Hit(kod, 2));
    let r = &mut e.app().folder.replacement;
    (r.text, r.preserve_case) = ("foobar".into(), true);
    e.app().ask_folder_replace();
    e.h.run_steps(3);
    e.click("Replace");
    settle(&mut e);
    assert_eq!(read(&src.join("acik.txt")), "foobar 1\r\n");
    assert_eq!(read(&src.join("degisen.txt")), "foo 2 ve foo");
    assert_eq!(
        fs::read(src.join("eski.txt")).unwrap(),
        b"\xFEFoobar\xFD foobar\r\nfoobar"
    );
    assert_eq!(read(&src.join("kod.rs")), "foobar_a FOOBAR foo");
    // Kaydedilmemiş belge editörde değişir ama diske yazılmaz.
    assert_eq!(read(&src.join("kirli.txt")), "foo 3");
    assert_eq!((e.text().as_str(), e.dirty()), ("xfoobar 3", true));
    // Yeni metin de aranan sözcüğü içeriyor; yazılanlar yeniden listelenmez.
    assert_eq!(
        shown(&mut e),
        ["degisen.txt:foo 2 ve foo", "degisen.txt:foo 2 ve foo"]
    );

    e.click("Undo the last replace");
    settle(&mut e);
    for (n, t) in files.iter().filter(|f| f.0 != "degisen.txt") {
        assert_eq!(&fs::read(src.join(n)).unwrap(), t, "{n}");
    }
    assert_eq!((e.text().as_str(), e.dirty()), ("xfoo 3", true));
    assert!(e.app().folder.undo.is_none());
    assert_eq!(e.app().folder.total, 10);
}

#[test]
fn single_replacements_use_groups() {
    let (_d, src, mut e) = setup(&[("a.txt", b"ab-1 ab-2 ab-3"), ("b.txt", b"ab-4")], &[]);
    e.app().folder.query.regex = true;
    e.app().folder.replacement.text = "$1:ab-$1".into();
    search(&mut e, r"ab-(\d)");
    e.app().replace_in_folder(What::Hit(0, 1));
    settle(&mut e);
    assert_eq!(read(&src.join("a.txt")), "ab-1 2:ab-2 ab-3");
    assert_eq!(e.app().folder.total, 3);
    // Kalan eşleşmeler yeni yerlerinde değişir.
    e.app().replace_in_folder(What::File(0));
    settle(&mut e);
    assert_eq!(read(&src.join("a.txt")), "1:ab-1 2:ab-2 3:ab-3");
    assert_eq!(read(&src.join("b.txt")), "ab-4");
    // Yalnızca son değiştirme geri alınır; sonradan değişen dosya olduğu gibi kalır.
    fs::write(src.join("a.txt"), "başkası yazdı").unwrap();
    e.click("Undo the last replace");
    settle(&mut e);
    assert_eq!(read(&src.join("a.txt")), "başkası yazdı");
}

#[test]
fn tree_menu_limits_the_search() {
    let (_d, src, mut e) = setup(&[("bir/a.txt", b"igne"), ("iki/a.txt", b"igne")], &[]);
    search(&mut e, "igne");
    assert_eq!(e.app().folder.total, 2);
    e.app().search_in(&src.join("iki"));
    settle(&mut e);
    assert_eq!(e.app().folder.groups.len(), 1);
    assert_eq!(e.app().folder.groups[0].dir, "iki");
    e.app().queue.push(Cmd::Sidebar);
    e.h.run_steps(3);
    assert_eq!(e.app().settings.sidebar_view, SidebarView::Folder);
}
