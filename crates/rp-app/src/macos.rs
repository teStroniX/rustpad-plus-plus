//! macOS'un uygulamaya gönderdiği istekler: Finder'dan dosya açma ve çıkış (⌘Q, Dock, oturum
//! kapatma). Pencere kitaplığı bunları iletmez; çıkışta süreci soru sormadan bitirirdi.
use egui::Context;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSApplicationWillFinishLaunchingNotification};
use objc2_foundation::{
    NSAppleEventDescriptor, NSAppleEventManager, NSNotification, NSNotificationCenter, NSObject,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

static OPENED: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
static QUIT: AtomicBool = AtomicBool::new(false);
static CONTEXT: OnceLock<Context> = OnceLock::new();

const fn code(c: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*c)
}

define_class!(
    // SAFETY: NSObject'in alt sınıf koşulu yoktur; Drop uygulanmaz.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RustpadRequests"]
    struct Requests;

    impl Requests {
        /// İlk açılışın dosyaları açılış bitmeden gelir; dinleyici ondan önce kurulmalıdır.
        #[unsafe(method(willFinishLaunching:))]
        fn will_finish_launching(&self, _: &NSNotification) {
            let manager = NSAppleEventManager::sharedAppleEventManager();
            for (selector, id) in [
                (sel!(openFiles:withReply:), code(b"odoc")),
                (sel!(quit:withReply:), code(b"quit")),
            ] {
                // SAFETY: Seçiciler aşağıda iki olay tanımlayıcısı alacak biçimde tanımlıdır; nesne
                // süreç boyunca yaşar.
                let _: () = unsafe {
                    msg_send![
                        &*manager,
                        setEventHandler: self,
                        andSelector: selector,
                        forEventClass: code(b"aevt"),
                        andEventID: id
                    ]
                };
            }
        }

        #[unsafe(method(openFiles:withReply:))]
        fn open_files(&self, event: &NSAppleEventDescriptor, _: &NSAppleEventDescriptor) {
            // SAFETY: `keyDirectObject` parametresi; olmayabilir.
            let list: Option<Retained<NSAppleEventDescriptor>> =
                unsafe { msg_send![event, paramDescriptorForKeyword: code(b"----")] };
            let Some(list) = list else { return };
            // Tek dosya liste olmadan gelebilir.
            let count = list.numberOfItems();
            let all: Vec<_> = if count > 0 {
                (1..=count).filter_map(|i| list.descriptorAtIndex(i)).collect()
            } else {
                vec![list]
            };
            let paths = all.iter().filter_map(|d| d.fileURLValue()?.to_file_path());
            OPENED
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend(paths);
            wake();
        }

        #[unsafe(method(quit:withReply:))]
        fn quit_event(&self, _: &NSAppleEventDescriptor, _: &NSAppleEventDescriptor) {
            quit();
        }

        #[unsafe(method(quitFromMenu:))]
        fn quit_from_menu(&self, _: Option<&AnyObject>) {
            quit();
        }
    }
);

fn wake() {
    if let Some(c) = CONTEXT.get() {
        c.request_repaint();
    }
}

fn quit() {
    QUIT.store(true, Ordering::Relaxed);
    wake();
}

thread_local! {
    static REQUESTS: OnceLock<Retained<Requests>> = const { OnceLock::new() };
}

/// Pencere açılmadan önce ana iş parçacığında çağrılır.
pub fn install() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    // SAFETY: NSObject'in `init` yöntemi.
    let requests: Retained<Requests> = unsafe { msg_send![Requests::alloc(mtm), init] };
    // SAFETY: Seçici tek bildirim alır; gözlemci süreç boyunca yaşar.
    unsafe {
        NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
            &requests,
            sel!(willFinishLaunching:),
            Some(NSApplicationWillFinishLaunchingNotification),
            None,
        );
    }
    REQUESTS.with(|r| {
        let _ = r.set(requests);
    });
}

/// Finder'ın açılmasını istediği dosyalar.
pub fn take_opened(ctx: &Context) -> Vec<PathBuf> {
    if CONTEXT.set(ctx.clone()).is_ok() {
        adopt_quit_item();
    }
    std::mem::take(&mut *OPENED.lock().unwrap_or_else(PoisonError::into_inner))
}

pub fn take_quit() -> bool {
    QUIT.swap(false, Ordering::Relaxed)
}

/// Menüdeki "Quit" süreci hemen bitirirdi; kaydedilmemiş belgeleri soran yola bağlanır.
fn adopt_quit_item() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let menu = NSApplication::sharedApplication(mtm)
        .mainMenu()
        .and_then(|m| m.itemAtIndex(0)?.submenu());
    let Some(menu) = menu else { return };
    for i in 0..menu.numberOfItems() {
        let Some(item) = menu.itemAtIndex(i) else { continue };
        if item.action() == Some(sel!(terminate:)) {
            REQUESTS.with(|r| {
                // SAFETY: Hedef süreç boyunca yaşar ve seçiciyi tanımlar.
                unsafe {
                    item.setTarget(r.get().map(|r| &***r as &AnyObject));
                    item.setAction(Some(sel!(quitFromMenu:)));
                }
            });
        }
    }
}
