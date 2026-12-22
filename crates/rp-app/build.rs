//! Windows'ta exe dosyasına simge ve sürüm bilgisi ekler.
use std::path::{Path, PathBuf};

include!("src/icon_art.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon_art.rs");
    if std::env::var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let ico = out.join("rustpad.ico");
    write_ico(&ico, &[16, 20, 24, 32, 40, 48, 64, 128, 256]).expect("simge yazılamadı");
    // Sürüm, paketinkinden alınır.
    winresource::WindowsResource::new()
        .set_icon(&ico.to_string_lossy())
        .set("ProductName", "Rustpad++")
        .set("FileDescription", "Rustpad++")
        .set("OriginalFilename", "rustpad.exe")
        .set("InternalName", "rustpad")
        .compile()
        .expect("kaynaklar derlenemedi; Windows SDK (rc.exe) kurulu olmalı");
}

/// 32 bit BMP görüntülerden oluşan simge dosyası.
fn write_ico(path: &Path, sizes: &[usize]) -> std::io::Result<()> {
    let mut head = vec![0, 0, 1, 0];
    head.extend((sizes.len() as u16).to_le_bytes());
    let mut body: Vec<u8> = vec![];
    let start = 6 + 16 * sizes.len();
    for &n in sizes {
        let offset = start + body.len();
        // BITMAPINFOHEADER; yükseklik maskeyle birlikte iki katıdır.
        body.extend(40u32.to_le_bytes());
        body.extend((n as u32).to_le_bytes());
        body.extend((2 * n as u32).to_le_bytes());
        body.extend(1u16.to_le_bytes());
        body.extend(32u16.to_le_bytes());
        body.extend([0; 24]);
        // Satırlar alttan üste, BGRA.
        for row in draw(n).chunks(n * 4).rev() {
            for p in row.chunks(4) {
                body.extend([p[2], p[1], p[0], p[3]]);
            }
        }
        // Saydamlık alfa kanalında; maske boş, satırları 4 bayta hizalı.
        body.resize(body.len() + n.div_ceil(32) * 4 * n, 0);
        // 256, tek bayta sığmadığı için 0 yazılır.
        head.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        head.extend(((start + body.len() - offset) as u32).to_le_bytes());
        head.extend((offset as u32).to_le_bytes());
    }
    head.extend(body);
    std::fs::write(path, head)
}
