//! Köşe bildirimleri.
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Info,
    Error,
}

pub struct Toast {
    pub kind: Kind,
    pub text: String,
    until: Instant,
}

#[derive(Default)]
pub struct Toasts(pub Vec<Toast>);

impl Toasts {
    pub fn info(&mut self, text: impl Into<String>) {
        self.push(Kind::Info, text.into(), Duration::from_secs(4));
    }
    pub fn error(&mut self, text: impl Into<String>) {
        self.push(Kind::Error, text.into(), Duration::from_secs(12));
    }
    fn push(&mut self, kind: Kind, text: String, life: Duration) {
        self.0.retain(|t| t.text != text);
        self.0.push(Toast {
            kind,
            text,
            until: Instant::now() + life,
        });
        // Ekranı kaplamasın.
        if self.0.len() > 5 {
            self.0.remove(0);
        }
    }
    /// Süresi dolanları atar; sıradakine kalan süreyi döndürür.
    pub fn expire(&mut self) -> Option<Duration> {
        let now = Instant::now();
        self.0.retain(|t| t.until > now);
        self.0.iter().map(|t| t.until - now).min()
    }
}
