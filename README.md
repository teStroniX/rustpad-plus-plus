# Rustpad++

Windows için hafif bir metin editörü. Notepad++ alışkanlıklarını korur, çok büyük dosyaları bekletmeden açar. Rust ve egui ile yazılmıştır.

## Özellikler

- Sekmeler, bölünmüş görünüm, klasör ağacı, komut paleti, koyu/açık tema, Türkçe/İngilizce arayüz
- Çoklu imleç, sütun seçimi, yer imleri, satır işlemleri, JSON biçimlendirme
- Regex destekli bul/değiştir ve klasörde arama
- İki dosyayı yan yana, hizalı ve düzenlenebilir biçimde karşılaştırma (satır numarasının yanında `+` eklenen, `−` silinen, `●` değişen); farkları bir taraftan diğerine aktarma
- 191 dil seçeneği, minimap, sözcük kaydırma
- Kodlama algılama ve dönüştürme (UTF-8, UTF-16, Windows-1254 ve diğerleri)
- Oturum geri yükleme ve kaydedilmemiş metnin yedeklenmesi

## Derleme

Rust (sürüm `rust-toolchain.toml` içinde), Visual Studio C++ derleme araçları ve Windows SDK gerekir.

```powershell
cargo build --release -p rp-app
```

Çıktı: `target\release\rustpad.exe`. Tek dosyadır, kurulum gerektirmez.

```powershell
cargo test --workspace
```

## Kurulum

Uygulamayı `%USERPROFILE%\Apps\Rustpad++` altına kopyalar ve dosyaların sağ tık menüsüne "Rustpad++ ile aç" ekler. Yönetici izni gerekmez. Güncellemek için Rustpad++'ı kapatıp yeniden çalıştırın.

```powershell
powershell -ExecutionPolicy Bypass -File scripts\install.ps1
```

Kaldırmak için sonuna `-Uninstall` ekleyin; ayarlar ve yedekler kalır.

## Kullanım

`rustpad.exe [dosya[:satır[:sütun]]] [-n<satır>] [-multiInst]`

Uygulama açıksa dosya mevcut pencerede sekme olarak açılır. `-multiInst` yeni pencere açar.

| Kısayol | İşlem |
|---|---|
| Ctrl+Shift+P | Komut paleti (bütün komutlar) |
| Ctrl+F / Ctrl+H / Ctrl+Shift+F | Bul / değiştir / klasörde ara |
| F3 / Shift+F3 | Sonraki / önceki eşleşme |
| Ctrl+G | Satıra git |
| Ctrl+D / Ctrl+L | Satırı çoğalt / sil |
| Ctrl+Shift+↑ / ↓ | Satırı taşı |
| Ctrl+Q | Yorum aç/kapat |
| Ctrl+Shift+D | Sonraki eşi de seç |
| Ctrl+Alt+↑ / ↓ | Üste / alta imleç ekle |
| Alt+sürükle | Sütun seçimi |
| Ctrl+F7 | Karşılaştırmayı başlat / bitir |
| F7 / Shift+F7 | Sonraki / önceki fark |
| F9 / Shift+F9 | Farkı sağa / sola aktar (seçim varsa seçimdeki farkları) |
| Ctrl+F2 / F2 | Yer imi koy / sonrakine git |

Ayarlar ve yedekler `%APPDATA%\Rustpad++` altındadır. Başka bir konum için `RUSTPAD_DATA_DIR` ortam değişkenini kullanın.

## Bilinen sınırlar

- Kaydedilmemiş değişiklikler 64 MB'tan büyük belgelerde yedeklenmez; çökmede kaybolur. Normal kapatmada kaydetmek isteyip istemediğiniz sorulur.
- UTF-8 olmayan 64 MB üstü dosyalar açılırken önce dönüştürülür; bu adım iptal edilemez.
- 16 KB'tan uzun satırlar renklendirilmez. 64 MB üstü dosyalarda uzun blok yorumların rengi hatalı olabilir.
- Açık bir büyük dosyanın diski veya ağ paylaşımı koparsa uygulama çökebilir.
- Çok büyük bir belge sıralandıktan sonra yer imleri yerlerine kısa bir gecikmeyle (100 MB için yaklaşık 1 sn) gelir.
- Karşılaştırmada satır sonu türü (CRLF/LF) fark sayılmaz, sözcük kaydırma kapanır. 4 KB'tan uzun satırların içindeki fark işaretlenmez. Yaklaşık 4000 satırdan uzun değişen bloklarda satırlar benzerliğe göre değil sırayla eşleşir.
- Eklenti, makro, yazdırma ve sağdan sola yazım yoktur.

## Yapı

| Crate | Görev |
|---|---|
| `rp-text` | Piece tree, satır indeksi, geri alma, kodlama, güvenli kaydetme |
| `rp-search` | Belge ve klasör araması |
| `rp-ops` | Satır ve seçim işlemleri |
| `rp-diff` | İki belgenin satır ve satır içi farkı |
| `rp-syntax` | Dil algılama, renklendirme |
| `rp-editor` | egui editör bileşeni |
| `rp-app` | Uygulama |

Tasarım kararları: [docs/PROJE_PLANI.md](docs/PROJE_PLANI.md)

## Lisans

[MIT](LICENSE). Kullanılan kütüphaneler kendi lisanslarına tabidir.
