//! `cargo run --release -p rp-syntax --example bench`: yükleme süresi ve satır/saniye.
use rp_syntax::{Highlighter, detect, languages};
use rp_text::{Buffer, Edit, Snapshot};
use std::path::Path;
use std::time::{Duration, Instant};

const RUST: &str = "/// Belge\npub fn add<'a>(x: &'a str, n: usize) -> Option<u32> {\n    let s = format!(\"{} \\n\", x); // not\n    if n > 0x1F && s.len() == 3 { return Some(n as u32 + 1); }\n    /* blok\n       yorum */\n    None\n}\n\n";
const JSON: &str =
    "{\"id\": 123, \"ad\": \"Rustpad\\n\", \"ok\": true, \"liste\": [1.5, null, {\"k\": \"v\"}]},\n";
const PY: &str = "@dec\ndef foo(a: int, *b) -> str:\n    \"\"\"Belge\n    satiri\"\"\"\n    x = f\"hi {a + 1}\" if a else None\n    return self.y(x, len(b))\n\n";
const CS: &str = "using System;\npublic class Foo : Bar {\n    private int _x = 5; // not\n    void M(string s) { Console.WriteLine($\"a {s}\\n\"); if (s == null) return; }\n}\n";
const LOG: &str =
    "2026-12-22 12:00:00,123 ERROR [main] com.foo.Bar - istek \"GET /a\" 10.0.0.1 basarisiz: 500\n";
const PS: &str = "function Get-Foo {\n  param([string]$Name)\n  $x = Get-ChildItem -Path \"C:\\$Name\" | Where-Object { $_.Length -gt 10 } # not\n}\n";

fn snapshot(sample: &str, bytes: usize) -> Snapshot {
    Buffer::from_bytes(sample.repeat(bytes / sample.len() + 1).into_bytes()).snapshot()
}

fn until_done(h: &mut Highlighter, s: &Snapshot, line: usize, budget: Duration) -> (usize, Duration) {
    let (mut calls, mut worst) = (0, Duration::ZERO);
    loop {
        let t = Instant::now();
        let pending = h.highlight(s, line..line + 60, budget).1;
        worst = worst.max(t.elapsed());
        calls += 1;
        if !pending {
            return (calls, worst);
        }
    }
}

fn main() {
    let t = Instant::now();
    let count = languages().len();
    println!("dil kümesi yükleme: {:.1?} ({count} dil)", t.elapsed());

    for (file, sample) in [
        ("a.rs", RUST),
        ("a.json", JSON),
        ("a.py", PY),
        ("a.cs", CS),
        ("a.log", LOG),
        ("a.ps1", PS),
    ] {
        let language = detect(Some(Path::new(file)), "");
        let s = snapshot(sample, 512 * 1024);
        let mut h = Highlighter::new(language);
        let t = Instant::now();
        h.highlight(&s, 0..60, Duration::MAX);
        let cold = t.elapsed();
        let t = Instant::now();
        h.highlight(&s, s.line_count() - 60..s.line_count(), Duration::MAX);
        let full = t.elapsed();
        let t = Instant::now();
        for _ in 0..100 {
            h.highlight(&s, s.line_count() - 60..s.line_count(), Duration::MAX);
        }
        println!(
            "{:<12} ilk ekran {:>8.1?} | {:>8.0} satır/sn, {:>4.1} MB/sn | önbellekten {:.1?}/kare",
            language.name,
            cold,
            s.line_count() as f64 / full.as_secs_f64(),
            s.len() as f64 / 1048576.0 / full.as_secs_f64(),
            t.elapsed() / 100,
        );
    }

    // 4 ms bütçeyle 3 MB dosyanın sonuna atlama ve başa yazma.
    let mut buffer = Buffer::from_bytes(RUST.repeat(3 * 1024 * 1024 / RUST.len()).into_bytes());
    let s = buffer.snapshot();
    let mut h = Highlighter::new(detect(Some(Path::new("a.rs")), ""));
    let end = s.line_count() - 60;
    let t = Instant::now();
    h.highlight(&s, end..end + 60, Duration::from_millis(4));
    let first = t.elapsed();
    let t = Instant::now();
    let (calls, worst) = until_done(&mut h, &s, end, Duration::from_millis(4));
    println!(
        "3 MB sona atlama: ilk kare {first:.1?}, kesin sonuç {:.1?} ({calls} çağrı, en uzun {worst:.1?})",
        t.elapsed()
    );
    for (name, insert) in [("harf", "x"), ("blok yorum açma", "/*")] {
        let edit = [Edit {
            range: 0..0,
            insert: insert.into(),
        }];
        buffer.edit(&edit, &[], &[], false).unwrap();
        let after = buffer.snapshot();
        let t = Instant::now();
        h.edited(&s, &edit, &after);
        let edited = t.elapsed();
        let t = Instant::now();
        h.highlight(&after, 0..60, Duration::from_millis(4));
        println!("başa {name}: edited {edited:.1?}, ekran {:.1?}", t.elapsed());
        let t = Instant::now();
        let (calls, _) = until_done(&mut h, &after, end, Duration::from_millis(4));
        println!("  sondaki ekran {:.1?} ({calls} çağrı)", t.elapsed());
        buffer.undo();
        h = Highlighter::new(h.language());
        until_done(&mut h, &s, end, Duration::MAX);
    }

    // Bir milyon düzenleme.
    let step = s.len() / 1_000_000;
    let edits: Vec<Edit> = (0..1_000_000)
        .map(|i| Edit {
            range: i * step..i * step + 1,
            insert: b"ab".to_vec(),
        })
        .collect();
    buffer.edit(&edits, &[], &[], false).unwrap();
    let after = buffer.snapshot();
    let t = Instant::now();
    h.edited(&s, &edits, &after);
    println!("1 milyon düzenleme: edited {:.1?}", t.elapsed());

    // 200 MB dosya: indeksleme arkada sürerken açılış ve ortaya atlama.
    let path = std::env::temp_dir().join(format!("rp-syntax-bench-{}.rs", std::process::id()));
    std::fs::write(&path, RUST.repeat(200 * 1024 * 1024 / RUST.len())).unwrap();
    let file = rp_text::open(&path, None).unwrap();
    let mut h = Highlighter::new(h.language());
    let t = Instant::now();
    let s = file.buffer.snapshot();
    let (_, worst) = until_done(&mut h, &s, 0, Duration::from_millis(4));
    println!(
        "200 MB ilk ekran: {:.1?} (en uzun çağrı {worst:.1?}, indeks hazır: {})",
        t.elapsed(),
        s.index_ready()
    );
    while !file.buffer.snapshot().index_ready() {
        std::thread::sleep(Duration::from_millis(1));
    }
    let s = file.buffer.snapshot();
    let middle = s.line_count() / 2;
    let t = Instant::now();
    let (_, worst) = until_done(&mut h, &s, middle, Duration::from_millis(4));
    println!("200 MB ortası: {:.1?} (en uzun çağrı {worst:.1?})", t.elapsed());
    let t = Instant::now();
    for i in 1..=200 {
        until_done(&mut h, &s, middle + 3 * i, Duration::from_millis(4));
    }
    println!(
        "200 MB içinde 3 satırlık kaydırma: {:.1?}/adım",
        t.elapsed() / 200
    );
    drop((s, file));
    let _ = std::fs::remove_file(path);

    // Tek satırda geri izlemeyi patlatan girdi arayüzü bekletmemeli.
    let s = Buffer::from_bytes(" ".repeat(16_000).into_bytes()).snapshot();
    let mut h = Highlighter::new(detect(Some(Path::new("a.less")), ""));
    let (calls, worst) = until_done(&mut h, &s, 0, Duration::from_millis(4));
    println!("zor uzun satır: {calls} çağrı, en uzun {worst:.1?}");
}
