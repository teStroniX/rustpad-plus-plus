//! Uygulama simgesini verilen klasöre `<boyut>.png` dosyaları olarak yazar.
include!("../src/icon_art.rs");

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let dir = std::path::PathBuf::from(args.next().ok_or("klasör gerekli")?);
    for size in [16u32, 32, 64, 128, 256, 512, 1024] {
        let file = std::fs::File::create(dir.join(format!("{size}.png")))?;
        let mut e = png::Encoder::new(file, size, size);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header()?.write_image_data(&draw(size as usize))?;
    }
    Ok(())
}
