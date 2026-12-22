//! 1 GB dosyada açma, indeksleme, bellek, düzenleme ve kaydetme ölçümü.
//! Çalıştırma: `cargo run --release -p rp-text --example text_bench`

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    bench::run()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("bu ölçüm yalnızca Windows'ta çalışır");
}

#[cfg(windows)]
mod bench {
    use rp_text::{Buffer, Edit, Selection, open, save};
    use std::io::{BufWriter, Write};
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    const GB: usize = 1 << 30;

    fn free_space(dir: &Path) -> u64 {
        let w: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
        let mut free = 0;
        // GÜVENLİK: yol NUL ile biter, çıkış işaretçisi geçerlidir.
        unsafe {
            GetDiskFreeSpaceExW(w.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut());
        }
        free
    }

    fn private_mb() -> f64 {
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let mut c = PROCESS_MEMORY_COUNTERS_EX {
            cb: size,
            ..Default::default()
        };
        // GÜVENLİK: yapı boyutu doğru verilir.
        unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast(), size) };
        c.PrivateUsage as f64 / 1048576.0
    }

    fn ms(d: Duration) -> f64 {
        d.as_secs_f64() * 1000.0
    }

    fn generate(path: &Path, block: &[u8]) -> std::io::Result<()> {
        let mut w = BufWriter::with_capacity(8 << 20, std::fs::File::create(path)?);
        let mut left = GB;
        while left > 0 {
            let n = left.min(block.len());
            w.write_all(&block[..n])?;
            left -= n;
        }
        w.into_inner()?.sync_all()
    }

    fn wait_index(b: &Buffer) {
        while !b.snapshot().index_ready() {
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    /// Rastgele konumlara tek bayt ekler; (medyan, %99, en yüksek) mikrosaniye.
    fn edit_latency(b: &mut Buffer) -> (f64, f64, f64) {
        let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
        let mut times: Vec<f64> = (0..20_000)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                let p = (seed % b.snapshot().len() as u64) as usize;
                let edit = [Edit {
                    range: p..p,
                    insert: b"x".to_vec(),
                }];
                let (before, after) = ([Selection::caret(p)], [Selection::caret(p + 1)]);
                let t = Instant::now();
                b.edit(&edit, &before, &after, true).unwrap();
                t.elapsed().as_secs_f64() * 1e6
            })
            .collect();
        times.sort_by(f64::total_cmp);
        (
            times[times.len() / 2],
            times[times.len() * 99 / 100],
            times[times.len() - 1],
        )
    }

    fn measure(name: &str, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
        println!("== {name}");
        let base = private_mb();
        let t = Instant::now();
        let mut f = open(path, None)?;
        println!("  açma                    {:8.2} ms", ms(t.elapsed()));
        wait_index(&f.buffer);
        let s = f.buffer.snapshot();
        println!(
            "  indeks bitişi           {:8.1} ms  ({} satır)",
            ms(t.elapsed()),
            s.line_count()
        );
        println!("  özel bellek artışı      {:8.2} MB", private_mb() - base);

        let t = Instant::now();
        let step = (s.line_count() / 10_000).max(1);
        let mut n = 0;
        for l in (0..s.line_count()).step_by(step) {
            std::hint::black_box(s.line_range(l));
            n += 1;
        }
        println!(
            "  line_range              {:8.2} µs  (ortalama, {n} satır)",
            ms(t.elapsed()) * 1000.0 / f64::from(n)
        );

        let (mid, p99, max) = edit_latency(&mut f.buffer);
        println!("  tek düzenleme           {mid:8.2} µs  medyan, %99 {p99:.2}, en yüksek {max:.1}");
        println!(
            "  özel bellek artışı      {:8.2} MB  (20 bin düzenleme + geri alma sonrası)",
            private_mb() - base
        );

        let s = f.buffer.snapshot();
        let t = Instant::now();
        save(&s, path, &f.format)?;
        println!(
            "  kendi üstüne kaydetme   {:8.1} ms  (diske işleme dahil)",
            ms(t.elapsed())
        );
        assert_eq!(std::fs::metadata(path)?.len() as usize, s.len());
        while f.buffer.undo().is_some() {}
        assert_eq!(f.buffer.snapshot().len(), GB);
        Ok(())
    }

    fn replace_all() {
        const N: usize = 5_000_000;
        let line = b"foo,bar 0123456789 lorem ipsum dolor sit amet consectetur a\n";
        let data = line.repeat(N);
        let edits: Vec<_> = (0..N)
            .map(|i| Edit {
                range: i * line.len()..i * line.len() + 3,
                insert: b"quux".to_vec(),
            })
            .collect();
        let mut b = Buffer::from_bytes(data);
        let base = private_mb();
        let t = Instant::now();
        b.edit(&edits, &[], &[], false).unwrap();
        let edit = ms(t.elapsed());
        let mem = private_mb() - base;
        let t = Instant::now();
        let undone = b.undo().unwrap();
        let undo = ms(t.elapsed());
        drop(undone);
        let t = Instant::now();
        let redone = b.redo().unwrap();
        let redo = ms(t.elapsed());
        drop(redone);
        println!("== 5 milyon düzenleme (tümünü değiştir)");
        println!(
            "  uygulama {edit:.0} ms, geri alma {undo:.0} ms, yineleme {redo:.0} ms, özel bellek artışı {mem:.0} MB",
        );
    }

    /// 5 bin imleçte art arda 200 tuş.
    fn multi_caret() {
        const CARETS: usize = 5000;
        let mut b = Buffer::from_bytes(b"0123456789 satir\n".repeat(200_000));
        let gap = b.snapshot().len() / CARETS;
        let base = private_mb();
        let t = Instant::now();
        for n in 0..200 {
            let at = |typed: usize| -> Vec<_> { (0..CARETS).map(|i| i * gap + i * typed + typed).collect() };
            let sels = |v: &[usize]| -> Vec<_> { v.iter().map(|&p| Selection::caret(p)).collect() };
            let (before, after) = (at(n), at(n + 1));
            let edits: Vec<_> = before
                .iter()
                .map(|&p| Edit {
                    range: p..p,
                    insert: b"x".to_vec(),
                })
                .collect();
            b.edit(&edits, &sels(&before), &sels(&after), true).unwrap();
        }
        let each = ms(t.elapsed()) / 200.0;
        let mem = private_mb() - base;
        b.undo().unwrap();
        println!("== {CARETS} imleçle 200 tuş");
        println!(
            "  tuş başına {each:.2} ms, özel bellek artışı {mem:.0} MB, tek adım: {}",
            !b.can_undo()
        );
    }

    pub fn run() -> Result<(), Box<dyn std::error::Error>> {
        let total = Instant::now();
        let dir = std::env::temp_dir();
        // Kaynak dosya + kaydederken ikinci kopya.
        let need = 5 * GB as u64 / 2;
        let free = free_space(&dir);
        if free < need {
            return Err(format!("{} için {need} bayt gerekli, {free} var", dir.display()).into());
        }
        // Klasör düşerken içindekilerle silinir.
        let dir = tempfile::Builder::new().prefix("rp-bench-").tempdir()?;
        let path = dir.path().join("bench.txt");

        let mut lines = Vec::new();
        for i in 0.. {
            writeln!(lines, "{i:08} 2026-12-22 INFO istek işlendi, süre={} ms", i % 977)?;
            if lines.len() > 8 << 20 {
                break;
            }
        }
        generate(&path, &lines)?;
        measure("1 GB, kısa satırlar", &path)?;
        generate(&path, &vec![b'x'; 8 << 20])?;
        measure("1 GB, tek satır", &path)?;
        replace_all();
        multi_caret();
        println!("toplam {:.1} sn", total.elapsed().as_secs_f64());
        dir.close()?;
        Ok(())
    }
}
