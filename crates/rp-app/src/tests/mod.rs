//! Kabuğun uçtan uca testleri: gerçek `App`, penceresiz egui.
mod compare;
mod complete;
mod encode;
mod files;
mod follow;
mod git;
mod history;
mod http;
mod json_tree;
mod jump;
mod last;
mod macros;
mod preview;
mod regress;
mod scm;
mod sealed;
mod search;
mod settings;
mod shell;
mod snippets;
mod table;
mod ui;
#[cfg(not(windows))]
mod unix;
mod update;

use crate::app::{App, Config};
use crate::cli::OpenTarget;
use crate::files::{DialogRequest, Dialogs};
use crate::jobs::{DialogResult, Jobs, Msg};
use egui_kittest::Harness;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Sıradaki yanıtı veren sahte sistem penceresi.
#[derive(Clone, Default)]
pub struct FakeDialogs(Arc<Mutex<VecDeque<Option<PathBuf>>>>);

impl FakeDialogs {
    pub fn push(&self, p: Option<PathBuf>) {
        self.0.lock().unwrap().push_back(p);
    }
}

impl Dialogs for FakeDialogs {
    fn show(&mut self, req: DialogRequest, jobs: &Jobs, _: &eframe::Frame) {
        let p = self.0.lock().unwrap().pop_front().expect("beklenmeyen pencere");
        jobs.send(Msg::Dialog(match req {
            DialogRequest::Open { .. } => DialogResult::Open(p.into_iter().collect()),
            DialogRequest::Folder { .. } => DialogResult::Folder(p),
            DialogRequest::SearchFolder { .. } => DialogResult::SearchFolder(p),
            DialogRequest::SaveAs { doc, .. } => DialogResult::SaveAs(doc, p),
            DialogRequest::Compare { doc, .. } => DialogResult::Compare(doc, p),
            DialogRequest::Quick { folder, .. } => DialogResult::Quick(p.into_iter().collect(), folder),
        }));
    }
}

pub struct Env {
    pub h: Harness<'static, App>,
    pub dialogs: FakeDialogs,
}

pub fn start(data: &Path, files: &[&Path]) -> Env {
    start_with(data, files, None, false)
}

pub fn start_with(
    data: &Path,
    files: &[&Path],
    server: Option<crate::instance::Server>,
    missing_glyphs: bool,
) -> Env {
    // Testler yalnızca verilen klasöre yazar; dil makineye bağlı olmasın.
    let settings = data.join("settings.toml");
    if !settings.exists() {
        std::fs::create_dir_all(data).unwrap();
        std::fs::write(settings, "language = \"english\"\nnew_eol = \"crlf\"\n").unwrap();
    }
    let dialogs = FakeDialogs::default();
    let cfg = Config {
        data_dir: data.to_path_buf(),
        targets: files
            .iter()
            .map(|p| OpenTarget {
                path: p.to_path_buf(),
                line: None,
                column: None,
            })
            .collect(),
        dialogs: Box::new(dialogs.clone()),
        watch_interval: Duration::from_millis(30),
        server,
    };
    let mut b = Harness::builder().with_size([1100.0, 700.0]).with_max_steps(60);
    if missing_glyphs {
        b = b.allow_missing_glyphs();
    }
    let h = b.build_eframe(move |cc| App::new(&cc.egui_ctx, cfg));
    let mut e = Env { h, dialogs };
    e.until("belgeler yüklensin", |a| {
        a.ws.docs.values().all(|d| !d.loading || d.locked)
    });
    e
}

impl Env {
    pub fn app(&mut self) -> &mut App {
        self.h.state_mut()
    }
    /// Arka plan işleri bitene dek kare işler.
    pub fn until(&mut self, what: &str, mut ok: impl FnMut(&App) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            self.h.step();
            if ok(self.h.state()) {
                break;
            }
            assert!(Instant::now() < end, "zaman aşımı: {what}");
            std::thread::sleep(Duration::from_millis(3));
        }
        self.h.step();
    }
    pub fn keys(&mut self, m: egui::Modifiers, k: egui::Key) {
        self.h.key_press_modifiers(m, k);
        self.h.run_steps(3);
    }
    pub fn type_text(&mut self, t: &str) {
        self.h.event(egui::Event::Text(t.into()));
        self.h.run_steps(2);
    }
    pub fn text(&self) -> String {
        let s = self.h.state().ws.active_doc().unwrap().buffer.snapshot();
        String::from_utf8(s.read(0..s.len())).unwrap()
    }
    pub fn dirty(&self) -> bool {
        self.h.state().ws.active_doc().unwrap().is_dirty()
    }
    pub fn press_at(&mut self, pos: egui::Pos2) {
        self.h.hover_at(pos);
        self.h.step();
        for pressed in [true, false] {
            self.h.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            self.h.step();
        }
        self.h.run_steps(2);
    }
    pub fn sees(&self, label: &str) -> bool {
        use egui_kittest::kittest::Queryable;
        self.h.query_by_label(label).is_some()
    }
    pub fn click(&mut self, label: &str) {
        use egui_kittest::kittest::Queryable;
        self.h.get_by_label(&local(label)).click();
        self.h.run_steps(4);
    }
    /// Yedeği hemen yazdırır ve bitmesini bekler.
    pub fn backup(&mut self) {
        self.app().backup.touch_now();
        self.until("yedek", |a| a.backup.is_idle());
    }
    /// Pencerenin kapatma düğmesine basar.
    pub fn request_close(&mut self) {
        let vp = self.h.input_mut().viewports.get_mut(&egui::ViewportId::ROOT);
        vp.unwrap().events.push(egui::ViewportEvent::Close);
        self.h.run_steps(3);
    }
}

/// Aynı dosyanın Windows'ta büyük harfle yazılmış yolu; öteki sistemler harfleri ayırır.
fn other_case(p: &std::path::Path) -> std::path::PathBuf {
    if cfg!(windows) {
        p.to_string_lossy().to_uppercase().into()
    } else {
        p.to_path_buf()
    }
}

const MAC: bool = cfg!(target_os = "macos");

/// Etiketteki kısayolun bu sistemdeki yazılışı.
fn local(label: &str) -> String {
    if MAC {
        label.replace("Ctrl+Shift+", "⇧⌘").replace("Ctrl+", "⌘")
    } else {
        label.into()
    }
}

/// Satıra git ve değiştir macOS'ta başka tuşlardadır.
fn goto_line() -> (egui::Modifiers, egui::Key) {
    let more = if MAC {
        egui::Modifiers::ALT
    } else {
        egui::Modifiers::NONE
    };
    (egui::Modifiers::COMMAND | more, egui::Key::G)
}
fn replace() -> (egui::Modifiers, egui::Key) {
    if MAC {
        (egui::Modifiers::COMMAND | egui::Modifiers::ALT, egui::Key::F)
    } else {
        (egui::Modifiers::COMMAND, egui::Key::H)
    }
}

/// Satır sonu içermeyen dosyaya eklenen satırlar sistemin satır sonunu alır.
fn native(crlf: &str) -> String {
    if rp_text::Eol::NATIVE == rp_text::Eol::CrLf {
        crlf.into()
    } else {
        crlf.replace("\r\n", "\n")
    }
}
