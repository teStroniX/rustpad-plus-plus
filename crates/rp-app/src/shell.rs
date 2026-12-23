//! Uygulama içindeki terminal: kabuk süreci, ekran içeriği ve klavye çevirisi.
#[cfg(windows)]
use crate::run::system;
use crate::terminal::Plan;
use alacritty_terminal::event::{Event as TermEvent, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg, State};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Osc52, Term, TermMode};
use alacritty_terminal::tty::{self, Options, Pty, Shell};
use egui::{Event, ImeEvent, Key, Modifiers};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::Instant;

const HISTORY: usize = 10_000;
const MAC: bool = cfg!(target_os = "macos");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

impl Size {
    fn window(self) -> WindowSize {
        WindowSize {
            num_lines: self.rows,
            num_cols: self.cols,
            cell_width: 1,
            cell_height: 1,
        }
    }
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows.into()
    }
    fn screen_lines(&self) -> usize {
        self.rows.into()
    }
    fn columns(&self) -> usize {
        self.cols.into()
    }
}

/// Okuma iş parçacığının arayüze bildirdikleri.
struct Shared {
    ctx: egui::Context,
    tx: OnceLock<EventLoopSender>,
    /// Görünmeyen terminalin çıktısı ekranı yeniletmez.
    visible: AtomicBool,
    code: Mutex<Option<i32>>,
    /// F5 ile çalışan program bitti, kabuk tuş bekliyor.
    finished: AtomicBool,
    /// Kabuktan ilk çıktı geldi.
    ready: AtomicBool,
}

#[derive(Clone)]
pub struct Proxy(Arc<Shared>);

impl EventListener for Proxy {
    fn send_event(&self, event: TermEvent) {
        match event {
            TermEvent::PtyWrite(text) => {
                if let Some(tx) = self.0.tx.get() {
                    let _ = tx.send(Msg::Input(text.into_bytes().into()));
                }
            }
            TermEvent::Wakeup => {
                self.0.ready.store(true, Ordering::Relaxed);
                if self.0.visible.load(Ordering::Relaxed) {
                    self.0.ctx.request_repaint();
                }
            }
            TermEvent::ChildExit(status) => {
                *self.0.code.lock().unwrap_or_else(PoisonError::into_inner) = status.code();
            }
            TermEvent::Title(t) if t.ends_with(crate::run::FINISHED) => {
                self.0.finished.store(true, Ordering::Relaxed);
            }
            TermEvent::Exit => self.0.ctx.request_repaint(),
            _ => {}
        }
    }
}

type Worker = JoinHandle<(EventLoop<Pty, Proxy>, State)>;

pub struct Session {
    pub name: String,
    pub dir: PathBuf,
    pub term: Arc<FairMutex<Term<Proxy>>>,
    pub started: Instant,
    /// F5 ile çalıştırılan dosya.
    pub file: Option<PathBuf>,
    /// Satıra tamamlanmamış tekerlek hareketi.
    pub wheel: f32,
    /// Fare raporu isteyen programa son bildirilen hücre ve düğme.
    pub reported: Option<(u8, usize, usize)>,
    /// Son basışın zamanı, hücresi ve art arda kaçıncı olduğu.
    pub clicks: (f64, (usize, usize), u8),
    size: Size,
    shared: Arc<Shared>,
    tx: EventLoopSender,
    worker: Option<Worker>,
}

/// Uygulamanın yapacağı pano işi.
#[derive(Debug, PartialEq, Eq)]
pub enum Clipboard {
    Copy(String),
    Paste,
}

impl Session {
    pub fn start(
        ctx: &egui::Context,
        plan: &Plan,
        extra: Vec<(String, String)>,
        name: String,
        size: Size,
    ) -> io::Result<Self> {
        // Kütüphane `conpty.dll` dosyasını çalışma klasöründe de arar; o klasör, "Rustpad++ ile
        // aç" denen dosyanınki olabilir ve içindeki yabancı bir DLL yüklenmemelidir.
        #[cfg(windows)]
        std::env::set_current_dir(system(""))?;
        // Bizi başlatan program Ctrl+C'yi kapatmış olabilir (ör. arka plan işi); kabuklar da bunu
        // devralır ve içlerindeki program durdurulamazdı.
        #[cfg(windows)]
        // SAFETY: İşleyici verilmez, yalnız sürecin "Ctrl+C'yi yok say" ayarı kaldırılır.
        unsafe {
            windows_sys::Win32::System::Console::SetConsoleCtrlHandler(None, 0);
        }
        let shared = Arc::new(Shared {
            ctx: ctx.clone(),
            tx: OnceLock::new(),
            visible: AtomicBool::new(true),
            code: Mutex::new(None),
            finished: AtomicBool::new(false),
            ready: AtomicBool::new(false),
        });
        let mut env = vec![
            ("TERM", "xterm-256color"),
            ("COLORTERM", "truecolor"),
            // Git Bash kullanıcı klasörüne geçmesin.
            ("CHERE_INVOKING", "1"),
        ];
        // Finder'dan açılan uygulamada dil ayarı yoktur; kabuk Türkçe karakterleri bozardı.
        if cfg!(target_os = "macos")
            && ["LC_ALL", "LC_CTYPE", "LANG"]
                .iter()
                .all(|k| std::env::var_os(k).is_none())
        {
            env.push(("LC_CTYPE", "UTF-8"));
        }
        let mut program = plan.program.display().to_string();
        if cfg!(windows) {
            // Kütüphane program yolunu tırnaklamaz.
            program = format!("\"{program}\"");
        }
        let options = Options {
            shell: Some(Shell::new(program, plan.args.clone())),
            working_directory: Some(plan.dir.clone()),
            drain_on_exit: true,
            env: env
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .chain(extra)
                .collect(),
            #[cfg(windows)]
            escape_args: false,
        };
        let config = Config {
            scrolling_history: HISTORY,
            // Terminaldeki program panoyu değiştiremez.
            osc52: Osc52::Disabled,
            ..Config::default()
        };
        let pty = tty::new(&options, size.window(), 0)?;
        let proxy = Proxy(shared.clone());
        let term = Arc::new(FairMutex::new(Term::new(config, &size, proxy.clone())));
        let events = EventLoop::new(term.clone(), proxy, pty, true, false)?;
        let tx = events.channel();
        let _ = shared.tx.set(tx.clone());
        Ok(Self {
            name,
            dir: plan.dir.clone(),
            term,
            started: Instant::now(),
            file: None,
            wheel: 0.0,
            reported: None,
            clicks: (0.0, (0, 0), 0),
            size,
            shared,
            tx,
            worker: Some(events.spawn()),
        })
    }

    /// Kabuk kapandı mı?
    pub fn ended(&self) -> bool {
        self.worker.as_ref().is_none_or(JoinHandle::is_finished)
    }
    /// Çalıştırılan program bitti mi? Ctrl+C, beklemeyi atlayıp kabuğu da kapatabilir.
    pub fn finished(&self) -> bool {
        self.shared.finished.load(Ordering::Relaxed) || self.ended()
    }
    /// Çalıştırılan dosyanın sekmesi, sonucu okunmadan kapanmaz.
    pub fn keeps_result(&self) -> bool {
        self.file.is_some() && !self.shared.finished.load(Ordering::Relaxed)
    }
    /// Kabuğu kapatır; dönen iş bittiğinde süreçler de bitmiştir.
    pub fn stop(mut self) -> Option<JoinHandle<()>> {
        let _ = self.tx.send(Msg::Shutdown);
        let w = self.worker.take()?;
        Some(std::thread::spawn(move || drop(w.join())))
    }
    pub fn exit_code(&self) -> Option<i32> {
        *self.shared.code.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub fn set_visible(&self, on: bool) {
        self.shared.visible.store(on, Ordering::Relaxed);
    }

    /// Her karede çağrılır. Windows, kabuk açılırken verilen boyutu kaybedebilir; bu yüzden ilk
    /// çıktı beklenir.
    pub fn resize(&mut self, size: Size) {
        let ready = self.shared.ready.load(Ordering::Relaxed);
        if ready && size != self.size && size.cols > 1 && size.rows > 0 {
            self.size = size;
            self.term.lock().resize(size);
            let _ = self.tx.send(Msg::Resize(size.window()));
        }
    }

    pub fn write(&self, bytes: impl Into<Vec<u8>>) {
        let bytes = bytes.into();
        if !bytes.is_empty() {
            let _ = self.tx.send(Msg::Input(bytes.into()));
        }
    }

    /// Yazılan metin: görünüm en alta iner, seçim kalkar.
    fn typed(&self, bytes: impl Into<Vec<u8>>) {
        let mut t = self.term.lock();
        t.scroll_display(Scroll::Bottom);
        t.selection = None;
        drop(t);
        self.write(bytes);
    }

    pub fn paste(&self, text: &str) {
        let bracketed = self.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        self.typed(pasted(text, bracketed));
    }

    /// Seçili metni alır ve seçimi kaldırır.
    pub fn take_selection(&self) -> Option<String> {
        let mut t = self.term.lock();
        let text = t.selection_to_string().filter(|s| !s.is_empty());
        t.selection = None;
        text
    }

    /// Klavye olaylarını kabuğa iletir; pano gerektiren işleri döndürür.
    pub fn feed(&self, events: &[Event]) -> Vec<Clipboard> {
        let mut out = vec![];
        let mut skip = false;
        for (i, e) in events.iter().enumerate() {
            if std::mem::take(&mut skip) {
                continue;
            }
            match e {
                Event::Text(t) => self.typed(t.as_bytes()),
                Event::Ime(ImeEvent::Commit(t)) => self.typed(t.as_bytes()),
                // Ctrl+C: seçim varsa kopyalar, yoksa programı keser.
                Event::Copy => match self.take_selection() {
                    Some(text) => out.push(Clipboard::Copy(text)),
                    // macOS'ta bu olay ⌘C'dir; kesme tuşu Ctrl+C ayrı gelir.
                    None if MAC => {}
                    None => self.typed([3]),
                },
                Event::Cut if MAC => {}
                Event::Cut => self.typed([0x18]),
                Event::Paste(t) => self.paste(t),
                Event::Key {
                    key,
                    pressed: true,
                    modifiers: m,
                    ..
                } => {
                    if m.ctrl && m.shift && !m.alt && *key == Key::C {
                        out.extend(self.take_selection().map(Clipboard::Copy));
                        continue;
                    }
                    if m.ctrl && m.shift && !m.alt && *key == Key::V {
                        out.push(Clipboard::Paste);
                        continue;
                    }
                    if let Some(Event::Text(t)) = events.get(i + 1) {
                        // Karakteri metin olayı yazar (AltGr dahil); Alt+harf, Esc önekiyle gider.
                        if m.alt && !m.ctrl && !MAC {
                            self.typed(format!("\x1b{t}"));
                            skip = true;
                        }
                        continue;
                    }
                    let page = self.size.rows.saturating_sub(1).max(1).into();
                    let scroll = match key {
                        Key::PageUp if m.shift => Some(Scroll::Delta(page)),
                        Key::PageDown if m.shift => Some(Scroll::Delta(-page)),
                        _ => None,
                    };
                    if let Some(s) = scroll {
                        self.term.lock().scroll_display(s);
                        continue;
                    }
                    let app = self.term.lock().mode().contains(TermMode::APP_CURSOR);
                    if let Some(bytes) = encode(*key, *m, app) {
                        self.typed(bytes);
                    }
                }
                _ => {}
            }
        }
        out
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Shutdown);
        // Sanal konsolun kapanması bekletebilir; arayüz beklemez.
        if let Some(w) = self.worker.take() {
            std::thread::spawn(move || drop(w.join()));
        }
    }
}

fn pasted(text: &str, bracketed: bool) -> String {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    // Panodaki kaçış dizileri terminale komut veremez.
    let keep = |c: &char| !c.is_control() || matches!(c, '\r' | '\t');
    let text: String = text.chars().filter(keep).collect();
    if bracketed {
        format!("\x1b[200~{text}\x1b[201~")
    } else {
        text
    }
}

/// Metin üretmeyen tuşun xterm karşılığı. `app`: imleç tuşları uygulama kipinde.
fn encode(key: Key, m: Modifiers, app: bool) -> Option<Vec<u8>> {
    let code = 1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.ctrl);
    let letter = |c: char| match (code, app) {
        (1, true) => format!("\x1bO{c}"),
        (1, false) => format!("\x1b[{c}"),
        _ => format!("\x1b[1;{code}{c}"),
    };
    let tilde = |n: u8| match code {
        1 => format!("\x1b[{n}~"),
        _ => format!("\x1b[{n};{code}~"),
    };
    let f = |c: char| match code {
        1 => format!("\x1bO{c}"),
        _ => format!("\x1b[1;{code}{c}"),
    };
    let esc = |s: &str| if m.alt { format!("\x1b{s}") } else { s.to_owned() };
    let text = match key {
        Key::ArrowUp => letter('A'),
        Key::ArrowDown => letter('B'),
        Key::ArrowRight => letter('C'),
        Key::ArrowLeft => letter('D'),
        Key::Home => letter('H'),
        Key::End => letter('F'),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::F1 => f('P'),
        Key::F2 => f('Q'),
        Key::F3 => f('R'),
        Key::F4 => f('S'),
        Key::F5 => tilde(15),
        Key::F6 => tilde(17),
        Key::F7 => tilde(18),
        Key::F8 => tilde(19),
        Key::F9 => tilde(20),
        Key::F10 => tilde(21),
        Key::F11 => tilde(23),
        Key::F12 => tilde(24),
        Key::Enter => esc("\r"),
        Key::Escape => esc("\x1b"),
        Key::Tab if m.shift => "\x1b[Z".into(),
        Key::Tab => esc("\t"),
        Key::Backspace if m.ctrl => esc("\x08"),
        Key::Backspace => esc("\x7f"),
        _ if m.ctrl => {
            let c = match key {
                Key::Space => 0,
                Key::OpenBracket => 0x1b,
                Key::Backslash => 0x1c,
                Key::CloseBracket => 0x1d,
                Key::Slash | Key::Minus => 0x1f,
                _ => match key.name().as_bytes() {
                    [c @ b'A'..=b'Z'] => c & 0x1f,
                    _ => return None,
                },
            };
            esc(&char::from(c).to_string())
        }
        _ => return None,
    };
    Some(text.into_bytes())
}

/// Ekranın görünen metni.
#[cfg(test)]
pub fn screen(s: &Session) -> String {
    let t = s.term.lock();
    let mut out = String::new();
    for c in t.grid().display_iter() {
        if c.point.column.0 == 0 {
            out.push('\n');
        }
        out.push(c.c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    use std::time::Duration;

    #[test]
    fn keys_follow_xterm() {
        let none = Modifiers::NONE;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        for (key, m, app, want) in [
            (Key::ArrowUp, none, false, "\x1b[A"),
            (Key::ArrowUp, none, true, "\x1bOA"),
            (Key::ArrowLeft, ctrl, true, "\x1b[1;5D"),
            (Key::Home, Modifiers::SHIFT, false, "\x1b[1;2H"),
            (Key::Delete, none, false, "\x1b[3~"),
            (Key::F5, ctrl, false, "\x1b[15;5~"),
            (Key::C, ctrl, false, "\x03"),
            (Key::Space, ctrl, false, "\0"),
            (Key::Tab, Modifiers::SHIFT, false, "\x1b[Z"),
            (Key::Backspace, none, false, "\x7f"),
            (Key::Enter, none, false, "\r"),
        ] {
            assert_eq!(encode(key, m, app).unwrap(), want.as_bytes(), "{key:?}");
        }
        assert_eq!(encode(Key::A, none, false), None);
    }

    #[test]
    fn pasted_text_cannot_send_escapes() {
        assert_eq!(pasted("a\r\nb\nc\td", false), "a\rb\rc\td");
        assert_eq!(pasted("x\x1b[201~y\x03", true), "\x1b[200~x[201~y\x1b[201~");
    }

    #[test]
    #[cfg(windows)]
    fn shell_runs_in_the_folder_and_ends() {
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().join("a b & ş");
        std::fs::create_dir(&at).unwrap();
        let plan = Plan {
            program: system("cmd.exe"),
            args: vec!["/d /q".into()],
            dir: at,
        };
        let size = Size { cols: 120, rows: 20 };
        let mut s = Session::start(&egui::Context::default(), &plan, vec![], "cmd".into(), size).unwrap();
        let wait = |s: &Session, what: &str| {
            for _ in 0..300 {
                if screen(s).contains(what) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            panic!("{what}: {}", screen(s));
        };
        wait(&s, "a b & ş>");
        s.resize(Size { cols: 100, rows: 12 });
        s.paste("echo one^two ğ\r\n");
        wait(&s, "\nonetwo ğ");
        let key = |key, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        s.feed(&[Event::Text("exit 7".into()), key(Key::Enter, Modifiers::NONE)]);
        for _ in 0..300 {
            if s.ended() {
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        assert!(s.ended());
        assert_eq!(s.exit_code(), Some(7));
    }

    /// Kabuk açılırken değişen boyut kaybolursa kabuk ile panel farklı boyutta kalır; `cls`
    /// sonrasında istem ekranın dışına kayar.
    #[test]
    #[cfg(windows)]
    fn size_set_while_starting_reaches_the_shell() {
        let run = || {
            let plan = Plan {
                program: system("cmd.exe"),
                args: vec!["/d /q".into()],
                dir: system(""),
            };
            let size = Size { cols: 100, rows: 14 };
            let mut s = Session::start(&egui::Context::default(), &plan, vec![], "cmd".into(), size).unwrap();
            // Panel boyutu her karede bildirir.
            let mut wait = |what: &str| {
                for _ in 0..1000 {
                    s.resize(Size { cols: 120, rows: 12 });
                    if screen(&s).contains(what) {
                        return s.write("mode con\r");
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                panic!("{what}: {}", screen(&s));
            };
            wait(">");
            wait("Columns:        120");
        };
        std::thread::scope(|scope| {
            for _ in 0..12 {
                scope.spawn(run);
            }
        });
    }
}
