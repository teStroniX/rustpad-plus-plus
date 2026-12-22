# Rustpad++ Proje Planı

Tarih: 2026-12-22

## 1. Amaç

Notepad++'ın günlük işlerde kullanılan özelliklerini sunan, çok büyük dosyalarda takılmayan, hafif ve modern görünümlü bir Windows metin editörü.

### Başarı ölçütleri

| Ölçüt | Hedef |
|---|---|
| 1 GB UTF-8 dosyada ilk ekranın görünmesi | < 500 ms |
| 1 GB dosyada satır indeksinin arka planda tamamlanması | < 3 sn |
| 1 GB dosya açıkken ek özel bellek (private bytes) | < 100 MB |
| Büyük dosyada tuşa basma ile buffer güncellemesi arası | < 1 ms |
| Kaydırma | 60 fps |
| Boş açılış | < 500 ms |
| Tek dosya .exe boyutu | < 20 MB |

Bunlar hedeftir; 4. aşamada ölçülüp gerçek değerlerle raporlanır.

### Kapsam dışı (v1)

Notepad++ eklenti (DLL) uyumluluğu, makro kaydı, LSP/otomatik tamamlama, yazdırma, FTP, macOS/Linux paketleri, sağdan sola yazım düzeni.

## 2. Teknik kararlar

| Konu | Karar | Neden | Elenenler |
|---|---|---|---|
| Arayüz | egui/eframe 0.38 | Saf Rust, tek exe, boşta CPU kullanmaz. Yalnızca görünen satırları çizen özel editör bileşeni yazmak kolay | **Tauri:** webview ağır, büyük metinde zayıf. **gpui:** hızlı ama API'si oturmamış, belgesi az. **Slint/Iced:** özel editör yüzeyi daha zahmetli |
| Çizim | glow (OpenGL) | wgpu'ya göre küçük ikili ve düşük bellek | wgpu; sürücü sorunu çıkarsa geçiş tek bir Cargo özelliği |
| Metin yapısı | Bayt tabanlı piece tree | Dosyayı kopyalamadan düzenler. Bozuk UTF-8 baytları da kaydederken aynen korunur | **Rope (ropey):** dosyanın tamamını belleğe alır, geçerli UTF-8 ister |
| Dosya okuma | 64 MB altı belleğe, üstü mmap | Büyük dosya anında açılır. Küçük dosyada başka programlar engellenmez | Her şeyi mmap |
| Satır indeksi | Seyrek denetim noktaları, arka planda çok çekirdekli tarama | 1 GB dosyada tam satır tablosu gereksiz bellek harcar | Her satırın konumunu saklamak |
| Kodlama | encoding_rs + chardetng | UTF-8, UTF-8 BOM, UTF-16 LE/BE, Windows-1254 ve diğerleri | |
| Arama | regex (bytes) | Doğrusal zaman garantisi, buffer üzerinde parça parça ve iptal edilebilir | PCRE: patolojik desende kilitlenir |
| Renklendirme | syntect + two-face | Çok sayıda hazır dil, saf Rust derleme | **tree-sitter:** dil başına C derlemesi, büyük ikili |

Çok büyük dosyada (64 MB üstü) renklendirme görünen satırlardan başlatılır. Baştan tarama yapılmaz, bu yüzden uzun blok yorumlarda renk hatalı olabilir. Hız için bilinçli bir ödündür.

### Güvenli kaydetme

Yazma aynı klasörde geçici dosyaya yapılır, diske işlenir, sonra asıl dosyanın yerine geçirilir. İşlem yarıda kalırsa asıl dosya bozulmaz. mmap ile açık dosyada eşleme, yer değiştirme anında bırakılıp yeni dosyayla yeniden kurulur.

## 3. Özellikler (v1)

- **Dosya:** sekmeler, sürükle-bırak, son dosyalar, oturum geri yükleme (kaydedilmemiş sekmeler dahil), dışarıda değişiklik uyarısı, komut satırından açma
- **Düzenleme:** geri al/yinele, çoklu imleç, sütun seçimi, satır çoğalt/taşı/sil, yorum aç/kapat, girinti, parantez eşleme, büyük/küçük harf
- **Satır işlemleri:** sıralama, yinelenenleri silme, sondaki boşlukları temizleme
- **Arama:** bul/değiştir, regex, tümünü işaretle, klasörde ara, satıra git
- **Görünüm:** koyu/açık tema, satır numarası, sözcük kaydırma, boşlukları göster, yakınlaştırma, minimap, bölünmüş görünüm
- **Biçim:** kodlama algılama/dönüştürme, CRLF/LF/CR
- **Ek:** komut paleti (Ctrl+Shift+P), yer imleri, klasör ağacı, JSON biçimlendirme

Kısayollar mümkün olduğunca Notepad++ ile aynıdır. Arayüz dili Türkçe ve İngilizcedir.

## 4. Mimari

```
Rustpad++/
  crates/
    rp-text/     piece tree, satır indeksi, geri alma, kodlama, dosya okuma/yazma
    rp-search/   buffer ve klasör araması, değiştirme
    rp-diff/     iki belgenin farkı (patience çapaları + Myers)
    rp-ops/      satır ve seçim işlemleri, JSON biçimlendirme
    rp-syntax/   dil algılama, artımlı renklendirme
    rp-editor/   egui editör bileşeni: çizim, imleç, seçim, klavye/fare
    rp-app/      pencere, sekmeler, paneller, ayarlar, oturum
```

Bağımlılık yönü: `rp-app` → `rp-editor`, `rp-search`, `rp-ops`, `rp-diff` → `rp-text`; `rp-editor` → `rp-syntax` → `rp-text`. `rp-text`, `rp-search`, `rp-ops`, `rp-diff` ve `rp-syntax` arayüzden habersizdir ve tek başına test edilir.

- Buffer anlık görüntüsü (`Snapshot`) ucuz kopyalanır. Arama, indeksleme ve kaydetme arka planda bunun üzerinde çalışır, arayüz kilitlenmez.
- Uzun işler iptal edilebilir ve ilerleme bildirir.
- Çok uzun satırlarda (ör. tek satırlık 100 MB JSON) yalnızca görünen sütun aralığı işlenir.

## 5. Aşamalar ve iş bölümü

| Aşama | İş | Kim | Bitti sayılma koşulu |
|---|---|---|---|
| 0 | Rust kurulumu, workspace, git, ortak arayüzler (`Buffer`, `Snapshot`, `Edit`) | Lider | Workspace derlenir |
| 1 | `rp-text` | Ajan A | Rastgele düzenlemeler basit bir modelle aynı sonucu verir (proptest); kaydet/aç bayt bayt aynıdır |
| 1 | `rp-search` ve `rp-ops` | Ajan B | Parça sınırına denk gelen eşleşmeler dahil testler geçer |
| 1 | `rp-syntax` | Ajan C | Artımlı sonuç, baştan renklendirmeyle aynıdır |
| 1 | `rp-app`: tema, sekmeler, menü, palet, paneller, ayarlar, oturum | Ajan D | Uygulama açılır, sekmeler çalışır |
| 1 | `rp-editor`: çizim, imleç, seçim, klavye/fare | Ajan E | Yalnızca görünen satırlar işlenir, komut testleri geçer |
| 2 | Dalların birleştirilmesi, uçtan uca bağlantı | Lider | Tüm testler ve clippy temiz |
| 3 | Bağımsız kod incelemesi ve düzeltmeler | İnceleyici ajan + Lider | Önemli bulgu kalmaz |
| 4 | Performans ölçümü, sürüm derlemesi | Lider | Ölçütler ölçülmüş ve raporlanmış |

Aşama 1'deki beş iş paralel yürür; her ajan yalnızca kendi crate'ine yazar. Ortak arayüzü yalnızca lider değiştirir.

## 6. Riskler

| Risk | Önlem |
|---|---|
| Veri kaybı | Geçici dosyayla kaydetme, bayt düzeyinde gidiş-dönüş testleri, kaydedilmemiş içeriğin yedeği |
| mmap'li dosyayı başka programın değiştirmesi | Boyut/zaman izleme ve uyarı. Açık olduğu sürece başka programlar bu dosyayı kısaltamayabilir |
| UTF-8 olmayan dev dosyalar | Arka planda geçici UTF-8 dosyaya çevrilir; diskte ek yer ister |
| Eski OpenGL sürücüsü veya uzak masaüstü | wgpu'ya geçiş seçeneği |
| "Rustpad++" adının Notepad++ markasını çağrıştırması | Herkese açık yayından önce değerlendirilmeli; kişisel kullanımı etkilemez |

## 7. Ölçüm sonuçları (2026-12-22)

Sürüm derlemesi, 1 GB UTF-8 dosya, dosya disk önbelleğinde, Windows 10, 16 iş parçacığı.

| Ölçüt | Hedef | Ölçülen |
|---|---|---|
| Metnin ekrana gelmesi | < 500 ms | 218–232 ms |
| Satır indeksi | < 3 sn | 113 ms |
| Uygulamanın toplam özel belleği | ek < 100 MB | 61 MB (boşken 48 MB) |
| Tek düzenleme | < 1 ms | ortanca 0,004 ms, en yüksek 0,97 ms |
| Kaydırma, en kötü kare (ekran kartı hariç) | < 16 ms | 8,3 ms |
| Boş açılış, pencere | < 500 ms | 35 ms; ilk çalıştırma 345 ms |
| .exe boyutu | < 20 MB | 15,2 MB |

Kendi üstüne kaydetme, diske işleme dahil, koşudan koşuya 0,9–5,9 sn arasında değişti.
