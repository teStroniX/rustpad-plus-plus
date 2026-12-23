//! Tek örnek: ikinci açılış dosyalarını çalışan pencereye verip kapanır.
//!
//! Kullanıcıya, oturuma ve veri klasörüne özel adlı kanal (Windows dışında yerel soket) kullanılır; ağ soketi yoktur. Kanala
//! yalnızca aynı kullanıcı erişebilir ve gönderen, karşıdaki sürecin aynı kullanıcıya ait
//! olduğunu doğrular. İsteği arayüzün kendisi onaylar: yanıt vermeyen örnek beklenmez, istek
//! geri alınır ve yeni pencere açılır.
use crate::cli::OpenTarget;
use crate::jobs::{Jobs, Msg};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// Arayüzün isteği üstlenmesi için tanınan süre. Yeni başlayan örneğin penceresi de bu sürede açılır.
const ANSWER: Duration = Duration::from_millis(2000);
/// Gönderenin toplam bekleyişi; yanıttan uzun olmalı ki istek iki yerde birden açılmasın.
const TOTAL: Duration = Duration::from_millis(2500);
const MAX_REQUEST: u32 = 4 << 20;

const WAITING: u8 = 0;
const TAKEN: u8 = 1;
const CANCELLED: u8 = 2;

/// Yollar geçersiz UTF-16 da içerebildiğinden birim birim taşınır.
#[derive(Serialize, Deserialize)]
struct WireTarget {
    path: Vec<u16>,
    line: Option<usize>,
    column: Option<usize>,
}

/// Başka bir süreçten gelen açma isteği.
pub struct Request {
    pub targets: Vec<OpenTarget>,
    state: Arc<AtomicU8>,
    taken: Sender<()>,
}

impl Request {
    /// İsteği üstlenir; gönderen beklemekten vazgeçtiyse `false`.
    pub fn take(&self) -> bool {
        let taken = self
            .state
            .compare_exchange(WAITING, TAKEN, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok();
        if taken {
            let _ = self.taken.send(());
        }
        taken
    }
}

fn encode(targets: &[OpenTarget]) -> io::Result<Vec<u8>> {
    let wire: Vec<WireTarget> = targets
        .iter()
        .map(|t| WireTarget {
            path: sys::wide(t.path.as_os_str()),
            line: t.line,
            column: t.column,
        })
        .collect();
    serde_json::to_vec(&wire).map_err(io::Error::other)
}

fn decode(bytes: &[u8]) -> io::Result<Vec<OpenTarget>> {
    let wire: Vec<WireTarget> = serde_json::from_slice(bytes).map_err(io::Error::other)?;
    let target = |t: WireTarget| OpenTarget {
        path: sys::from_wide(&t.path).into(),
        line: t.line.filter(|&n| n > 0),
        column: t.column.filter(|&n| n > 0),
    };
    Ok(wire.into_iter().map(target).collect())
}

/// Bağlanan bir sürecin isteğini arayüze iletir ve sonucunu bildirir.
fn answer(pipe: &mut (impl Read + Write), jobs: &Jobs) -> io::Result<()> {
    let mut len = [0; 4];
    pipe.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len);
    if len > MAX_REQUEST {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut body = vec![0; len as usize];
    pipe.read_exact(&mut body)?;
    let (taken, answered): (Sender<()>, Receiver<()>) = channel();
    let state = Arc::new(AtomicU8::new(WAITING));
    let request = Request {
        targets: decode(&body)?,
        state: state.clone(),
        taken,
    };
    jobs.send(Msg::Open(request));
    // Arayüz kapandıysa kanal hemen kopar.
    let _ = answered.recv_timeout(ANSWER);
    let ok = state
        .compare_exchange(WAITING, CANCELLED, Ordering::SeqCst, Ordering::SeqCst)
        .is_err();
    pipe.write_all(&[u8::from(ok)])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sent {
    Taken,
    /// Çalışan örnek yok.
    NoServer,
    /// Örnek var ama zamanında üstlenmedi.
    Refused,
}

/// Dosyaları çalışan örneğe verir.
fn send(name: &str, targets: &[OpenTarget], total: Duration) -> Sent {
    let Ok(body) = encode(targets) else {
        return Sent::Refused;
    };
    let name = name.to_owned();
    let (done, result) = channel();
    // Kanal işlemleri bloklayabilir; süre dolunca iş parçacığı bırakılır.
    std::thread::spawn(move || {
        let ask = || -> io::Result<Sent> {
            let mut pipe = match sys::connect(&name, Instant::now() + total) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Sent::NoServer),
                r => r?,
            };
            pipe.write_all(&(body.len() as u32).to_le_bytes())?;
            pipe.write_all(&body)?;
            let mut ok = [0];
            pipe.read_exact(&mut ok)?;
            Ok(if ok[0] == 1 { Sent::Taken } else { Sent::Refused })
        };
        let _ = done.send(ask().unwrap_or(Sent::Refused));
    });
    result.recv_timeout(total).unwrap_or(Sent::Refused)
}

pub enum Start {
    /// Dosyalar çalışan pencerede açıldı; bu süreç kapanmalı.
    Forwarded,
    /// Bu süreç kendi penceresini açmalı. Kanal kurulabildiyse sonraki açılışları da karşılar.
    Own(Option<Server>),
}

pub struct Server(sys::Listener);

impl Server {
    pub fn bind(data_dir: &Path) -> io::Result<Self> {
        sys::Listener::bind(&sys::name(data_dir)?).map(Self)
    }
    /// İstekleri arka planda dinler.
    pub fn run(self, jobs: Jobs) {
        std::thread::spawn(move || {
            self.0.serve(|mut pipe| {
                // Takılan bir istemci diğerlerini bekletmesin.
                let jobs = jobs.clone();
                std::thread::spawn(move || {
                    let _ = answer(&mut pipe, &jobs);
                    pipe.finish();
                });
            });
        });
    }
}

pub fn start(data_dir: &Path, targets: &[OpenTarget], new_window: bool) -> Start {
    let Ok(name) = sys::name(data_dir) else {
        return Start::Own(None);
    };
    let ask = || {
        if new_window {
            Sent::Refused
        } else {
            send(&name, targets, TOTAL)
        }
    };
    let first = ask();
    if first == Sent::Taken {
        return Start::Forwarded;
    }
    match Server::bind(data_dir) {
        Ok(s) => Start::Own(Some(s)),
        // Aynı anda başlayan başka süreç kanalı bizden önce kurdu. Yanıt vermeyene yeniden sorulmaz.
        Err(_) if first == Sent::NoServer && until_ready(ask) == Sent::Taken => Start::Forwarded,
        Err(_) => Start::Own(None),
    }
}

/// Kanalı kuran süreç henüz dinlemeye başlamamış olabilir.
fn until_ready(ask: impl Fn() -> Sent) -> Sent {
    for _ in 0..20 {
        match ask() {
            Sent::NoServer => std::thread::sleep(Duration::from_millis(25)),
            s => return s,
        }
    }
    Sent::NoServer
}

#[cfg(windows)]
mod sys {
    use super::{Duration, Instant, OsString, Path};
    use std::ffi::OsStr;
    use std::fs::{File, OpenOptions};
    use std::hash::{DefaultHasher, Hash, Hasher};
    use std::io::{self, Read, Write};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{
        ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE, LocalFree,
    };
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::{
        GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, FlushFileBuffers, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
    };
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeServerProcessId, PIPE_READMODE_BYTE,
        PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };
    use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

    pub fn wide(s: &OsStr) -> Vec<u16> {
        s.encode_wide().collect()
    }
    pub fn from_wide(s: &[u16]) -> OsString {
        OsString::from_wide(s)
    }
    fn terminated(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    fn check(ok: i32) -> io::Result<()> {
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    /// Sürecin kullanıcısının SID'i. Başka kullanıcının süreci açılamaz, hata döner.
    fn user_of(pid: u32) -> io::Result<String> {
        // SAFETY: tüm çıktı işaretçileri yaşayan yerel değişkenlere; tutamaçlar hemen sahiplenilir.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return Err(io::Error::last_os_error());
            }
            let process = OwnedHandle::from_raw_handle(process);
            let mut token: HANDLE = null_mut();
            check(OpenProcessToken(process.as_raw_handle(), TOKEN_QUERY, &mut token))?;
            let token = OwnedHandle::from_raw_handle(token);
            // TOKEN_USER işaretçi hizası ister; SID en çok 68 bayttır.
            let mut buf = [0u64; 32];
            let mut len = 0;
            check(GetTokenInformation(
                token.as_raw_handle(),
                TokenUser,
                buf.as_mut_ptr().cast(),
                size_of_val(&buf) as u32,
                &mut len,
            ))?;
            let sid = (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid;
            let mut text = null_mut();
            check(ConvertSidToStringSidW(sid, &mut text))?;
            let n = (0..).take_while(|&i| *text.add(i) != 0).count();
            let out = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
            LocalFree(text.cast());
            Ok(out)
        }
    }

    pub fn name(data_dir: &Path) -> io::Result<String> {
        let pid = std::process::id();
        let mut session = 0;
        // SAFETY: çıktı yerel değişkene yazılır.
        check(unsafe { ProcessIdToSessionId(pid, &mut session) })?;
        let mut h = DefaultHasher::new();
        crate::documents::path_key(data_dir).hash(&mut h);
        // Uzak masaüstündeki pencere başka oturumda görünmez; oturumlar ayrı tutulur.
        Ok(format!(
            r"\\.\pipe\rustpad-{}-{session}-{:016x}",
            user_of(pid)?,
            h.finish()
        ))
    }

    pub struct Listener {
        name: Vec<u16>,
        first: Pipe,
    }

    pub struct Pipe(File);

    impl Read for Pipe {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.0.read(buf)
        }
    }
    impl Write for Pipe {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.write(buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    impl Pipe {
        /// Yanıt okunmadan tutamaç kapanırsa veri kaybolur.
        pub fn finish(self) {
            // SAFETY: tutamaç `self` yaşadıkça geçerlidir.
            unsafe { FlushFileBuffers(self.0.as_raw_handle()) };
        }
    }

    fn create(name: &[u16], first: bool) -> io::Result<Pipe> {
        // Yalnızca bu kullanıcı; devralınan izin yok.
        let sddl = terminated(&format!("D:P(A;;GA;;;{})", user_of(std::process::id())?));
        // SAFETY: tanımlayıcı çağrı boyunca yaşar ve sonra LocalFree ile bırakılır; `name` sıfırla biter.
        unsafe {
            let mut descriptor = null_mut();
            check(ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            ))?;
            let attributes = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor,
                bInheritHandle: 0,
            };
            // İlk örnek bayrağı, adı bizden önce alan bir kanala ortak olmayı engeller.
            let flag = if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 };
            let h = CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX | flag,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                64,
                64 * 1024,
                0,
                &attributes,
            );
            let error = io::Error::last_os_error();
            LocalFree(descriptor);
            if h == INVALID_HANDLE_VALUE {
                return Err(error);
            }
            Ok(Pipe(File::from_raw_handle(h)))
        }
    }

    impl Listener {
        pub fn bind(name: &str) -> io::Result<Self> {
            let name = terminated(name);
            let first = create(&name, true)?;
            Ok(Self { name, first })
        }
        pub fn serve(self, handle: impl Fn(Pipe)) {
            let mut pipe = self.first;
            loop {
                // SAFETY: tutamaç geçerli, eşzamanlı (overlapped olmayan) kanal.
                let ok = unsafe { ConnectNamedPipe(pipe.0.as_raw_handle(), null_mut()) } != 0;
                let error = io::Error::last_os_error().raw_os_error();
                let connected = ok || error == Some(ERROR_PIPE_CONNECTED as i32);
                // Sıradaki, eldeki verilmeden kurulur; ad hiç sahipsiz kalmaz.
                let Ok(next) = create(&self.name, false) else {
                    return;
                };
                let current = std::mem::replace(&mut pipe, next);
                if connected {
                    handle(current);
                }
            }
        }
    }

    pub fn connect(name: &str, until: Instant) -> io::Result<File> {
        let pipe = loop {
            // Sunucu, bağlanan sürecin kimliğine bürünemesin.
            let mut options = OpenOptions::new();
            options
                .read(true)
                .write(true)
                .security_qos_flags(SECURITY_IDENTIFICATION);
            match options.open(name) {
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                r => break r?,
            }
        };
        let mut pid = 0;
        // SAFETY: tutamaç geçerli, çıktı yerel değişkene yazılır.
        check(unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) })?;
        // Adı başka bir kullanıcı kapmış olabilir; dosya yolları ona verilmez.
        if user_of(pid)? != user_of(std::process::id())? {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        // Öne gelme hakkı kullanıcının başlattığı bu süreçtedir; pencereye devredilir.
        // SAFETY: yan etkisiz sistem çağrısı.
        unsafe { AllowSetForegroundWindow(pid) };
        Ok(pipe)
    }
}

/// Veri klasöründeki yerel soket. Klasöre ve sokete yalnızca aynı kullanıcı yazabilir. Dinleyen
/// süreç kilit dosyasını tutar; çökerse kilidi sistem bırakır, geride kalan soket silinir.
#[cfg(not(windows))]
mod sys {
    use super::{Instant, OsString, Path};
    use std::fs::{File, OpenOptions};
    use std::io::{self, Read, Write};
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};

    /// Yollar bayttır; her birim bir bayt taşır.
    pub fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.as_bytes().iter().map(|&b| b.into()).collect()
    }
    pub fn from_wide(s: &[u16]) -> OsString {
        OsString::from_vec(s.iter().map(|&u| u as u8).collect())
    }
    pub fn name(data_dir: &Path) -> io::Result<String> {
        let path = std::path::absolute(data_dir)?.join("instance.sock");
        path.into_os_string()
            .into_string()
            .map_err(|_| io::ErrorKind::InvalidFilename.into())
    }
    pub fn connect(name: &str, _: Instant) -> io::Result<Pipe> {
        match UnixStream::connect(name) {
            // Dinleyeni ölmüş soket.
            Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => Err(io::ErrorKind::NotFound.into()),
            r => r.map(Pipe),
        }
    }

    pub struct Listener {
        socket: UnixListener,
        _lock: File,
    }
    pub struct Pipe(UnixStream);

    impl Read for Pipe {
        fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
            self.0.read(b)
        }
    }
    impl Write for Pipe {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.0.write(b)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.0.flush()
        }
    }
    impl Pipe {
        pub fn finish(self) {}
    }
    impl Listener {
        pub fn bind(name: &str) -> io::Result<Self> {
            let path = Path::new(name);
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let lock = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .open(path.with_extension("lock"))?;
            lock.try_lock()?;
            match std::fs::remove_file(path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
            let socket = UnixListener::bind(path)?;
            std::fs::set_permissions(path, PermissionsExt::from_mode(0o600))?;
            Ok(Self { socket, _lock: lock })
        }
        pub fn serve(self, each: impl Fn(Pipe)) {
            for stream in self.socket.incoming() {
                match stream {
                    Ok(s) => each(Pipe(s)),
                    // Dosya tutamacı kalmaması gibi geçici hatalar işlemciyi meşgul etmesin.
                    Err(_) => std::thread::sleep(super::Duration::from_millis(100)),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn target(p: &str) -> OpenTarget {
        OpenTarget {
            path: PathBuf::from(p),
            line: Some(3),
            column: None,
        }
    }

    #[test]
    fn no_or_dead_or_hung_instance_does_not_block() {
        let dir = tempfile::tempdir().unwrap();
        let short = Duration::from_millis(300);
        let name = sys::name(dir.path()).unwrap();
        let t = Instant::now();
        assert_eq!(send(&name, &[target("a")], short), Sent::NoServer);
        assert!(t.elapsed() < short, "kanal yoksa beklenmez");
        // Kanalı var ama kimse dinlemiyor.
        let server = Server::bind(dir.path()).unwrap();
        let t = Instant::now();
        assert_eq!(send(&name, &[target("a")], short), Sent::Refused);
        assert!(t.elapsed() < short * 4);
        // Ad başkasındayken ikinci sunucu kurulamaz.
        assert!(Server::bind(dir.path()).is_err());
        drop(server);
        assert!(matches!(start(dir.path(), &[], false), Start::Own(Some(_))));
    }

    #[test]
    fn hung_window_gives_the_request_back() {
        let dir = tempfile::tempdir().unwrap();
        let (jobs, rx) = Jobs::new(egui::Context::default());
        Server::bind(dir.path()).unwrap().run(jobs);
        let name = sys::name(dir.path()).unwrap();
        // Kanal dinleniyor ama arayüz iletiyi işlemiyor.
        assert_eq!(send(&name, &[target("a")], TOTAL), Sent::Refused);
        let Ok(Msg::Open(late)) = rx.recv() else { panic!() };
        assert!(!late.take(), "geri alınan istek sonradan açılmaz");
        // Arayüz işleyince üstlenilir; birden çok istemci sıra beklemez.
        let ui = std::thread::spawn(move || {
            let mut got = vec![];
            for _ in 0..8 {
                let Ok(Msg::Open(r)) = rx.recv() else { panic!() };
                assert!(r.take());
                got.extend(r.targets);
            }
            got
        });
        let all: Vec<_> = (0..8)
            .map(|i| {
                let name = name.clone();
                std::thread::spawn(move || send(&name, &[target(&format!(r"C:\ş {i}"))], TOTAL))
            })
            .collect();
        assert!(all.into_iter().all(|t| t.join().unwrap() == Sent::Taken));
        let mut got = ui.join().unwrap();
        got.sort_by(|a, b| a.path.cmp(&b.path));
        assert_eq!(got[7], target(r"C:\ş 7"));
    }

    #[test]
    fn data_directories_are_separate() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        assert_ne!(sys::name(a.path()).unwrap(), sys::name(b.path()).unwrap());
        let _a = Server::bind(a.path()).unwrap();
        assert!(Server::bind(b.path()).is_ok());
    }
}
