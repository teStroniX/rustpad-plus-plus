//! Gömülü söz dizimi tanımlarının lisanslarını yazar; `scripts/licenses.py` kullanır.
use std::io::Write;

fn main() -> std::io::Result<()> {
    std::io::stdout().write_all(two_face::acknowledgement::listing().to_md().as_bytes())
}
