# PoE 2 Build & Trade Asistanı — Rust

Python projesi `C:\Users\ogus\Desktop\poe2_asistan` (`pot.py` + `pob_analyzer.py`)
baz alınarak Rust'a taşınmıştır. Her iki aşama da tamamdır:
**PoB analizi + Trade paneli** ve **OCR uyarı overlay'i**.

## Özellikler

### PoB / Trade paneli
- **PoB kodu / pobb.in linki** yapıştır → base64 + zlib çözme → XML parse
- **Mobalytics** linki veya kaydedilmiş HTML dosyası desteği
  (`window.__PRELOADED_STATE__` içinden build varyantları; 403 durumunda
  tarayıcıdan "Farklı Kaydet" önerisi — Python davranışıyla aynı)
- Her eşya için modların **gruplu gösterimi** (`[Enchant]`, `[Implicit]`,
  `[Rune]`, explicitler etiketsiz) ve eşya öncelik sıralaması
  (Unique → Weapon → Boots → Body → Helmet → Gloves → Belt → Amulet → Ring)
- `stats.json` ile **%100 kesin eşleşen** modlardan PoE 2 Trade URL'i
  (JSON → gzip → base64url, `pathofexile.com/trade2/search/poe2/<lig>/<kod>`)
- Varyant sekmeleri + **"+ Varyant Ekle"** ile ek analizleri sekme olarak ekleme
- Jewel / Flask / Charm listeleri seçili varyantın altında ayrı sekmelerde
- Pasif ağaç aşamaları (Spec başlığı + node sayısı) ve ağaçtaki jewel'lar
- Lig listesi `leagues.json`'dan okunur; lig alanına serbest metin de yazılabilir

### OCR uyarı overlay'i (2. aşama)
Paneldeki **"Ekran Uyarı Overlay'i (OCR)"** kutusu işaretlenince açılır:

- Win32 GDI ile sol-alt (Life/ES) ve sağ-alt (Mana) bölgelerinden ekran yakalama
  (Life `%2/%72.5/%13/%9`, Mana `%87/%74.5/%12.5/%5.5` — ana ekran üzerinden)
- Beyaz metni izole eden ön işleme (3x büyütme + parlak/nötr maske + ters çevirme)
  sonrası **Tesseract** OCR (aynı `--psm 6` + whitelist yapılandırması);
  sayı çifti çıkarma ve Life/Shield/Mana sınıflandırması Python ile birebir
- Max değer sıçramasını reddeden ve son geçerli okumayı 0.9 sn tutan takipçi
- Değer **%50 altında**: ekran kenarına nabız atan **kırmızı** (can/ES) veya
  **mavi** (mana) çerçeve + kısa bip sesi (tekrarlar 2.5 sn'de bir)
- Global tuşlar (ayrı thread'de 5 ms yoklama):
  - **F9**: manuel test — kırmızı → mavi → kapalı döngüsü (overlay kapalıysa açar)
  - **F10**: paneli ana pencere yerine şeffaf overlay üzerinde **yüzen widget** olarak aç/kapat (ayrı uygulama penceresi açılmaz; `☰` tutamacından sürüklenir, `Gizle (F10)` butonu da vardır)
  - **F12**: uygulamayı tamamen kapat (overlay kapalıyken de çalışır — hotkey thread'i uygulama boyunca aktiftir)
- Overlay penceresi: tıklama-geçiren, şeffaf, her zaman üstte, sol üstte
  bilgi etiketi (`Can/ES/Mana` anlık değerleri)
- Ön koşul: Tesseract —
  `winget install UB-Mannheim.TesseractOCR`
  (arama sırası: `POE2_TESSERACT_EXE` ortam değişkeni →
  `C:\Program Files\Tesseract-OCR\tesseract.exe` → PATH)

## Python'dan farklar / düzeltilenler

| Konu | Python | Rust |
|---|---|---|
| Veri modeli | `pot.py` `summary/specs/item_sets/mods_grouped` beklerken `pob_analyzer.py` `level/tree_phases/variants` döndürüyordu (panelde `KeyError`) | Tek `AnalysisResult` tipi; `summary()` ve `display_mods()` yardımcıları da dahil |
| GUI | PyQt6, frameless sürüklenebilir panel | egui/eframe, tek cargo binary (sürüklenebilirlik yok) |
| Ekstralar (Jewel/Flask/Charm) | Her analizde yeniden eklenip tekrarlıyordu | Seçili varyanttan türetiliyor, tekrar yok |
| OCR overlay | Qt `grabWindow` + pytesseract, kenar gradyanı, winsound | GDI yakalama + aynı Tesseract, **native Win32 layered pencere** (egui şeffaf viewport bu kurulumda opak basıyordu), WinMM bellek-ses |
| F12 | Uygulamayı kapatır | Uygulamayı kapatır (ana panel üzerinden, overlay kapalıyken de) |

## Çalıştırma

Ön koşul: Rust toolchain (`rust-toolchain.toml` GNU zincirini sabitler) ve
PATH'te gerçek bir MinGW gcc/dlltool (WinLibs vb.). Rust'un self-contained
dlltool'u `windows-sys` import lib'lerini **üretmiyor**, o yüzden MSVC
linker yoksa WinLibs önerilir:

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnu
winget install -e --id BrechtSanders.WinLibs.POSIX.UCRT
winget install -e --id UB-Mannheim.TesseractOCR   # OCR overlay için
cargo run --release
```

Derleme/test:

```powershell
cargo test
```

## Dosyalar

- `src/main.rs` — egui paneli (girdi, lig seçimi, varyant sekmeleri, item kartları, overlay açma kapama, F10 yüzen widget)
- `src/pob.rs` — PoB/pobb.in/Mobalytics çözme, item parse, XML analizi
- `src/trade.rs` — `stats.json` indeksi, stat eşleştirme, Trade URL üretimi, `leagues.json` okuma
- `src/ocr.rs` — sayı parse, Life/ES/Mana sınıflandırma, kaynak takipçisi, uyarı kararı, görüntü ön işleme
- `src/capture.rs` — Win32 GDI ekran bölgesi yakalama
- `src/overlay.rs` — OCR işçi + hotkey thread'leri, Tesseract çalıştırma, bip sesleri (WinMM)
- `src/native_overlay.rs` — şeffaf layered overlay penceresi (kenar ışıması + bilgi etiketi, GDI)
- `stats.json`, `leagues.json` — Python klasöründen kopyalandı (ayrıca
  `..\poe2_asistan\` ve eski Python klasörü de arama yolları arasında).
  `target\release\poe2_asistan.exe`'yi dağıtırken bu iki JSON'u exe'nin
  yanına koyman yeterli.

## Bilinen kısıtlar

- Oyun **pencereli / kenarlıksız tam ekran** olmalı; exclusive fullscreen'de
  overlay görünmeyebilir (Python sürümünde de aynı kısıt vardı).
- Yakalama bölgeleri ve overlay penceresi **birincil (ana) ekran** dikdörtgeniyle
  sınırlıdır (Python `primaryScreen` ile aynı); oyun başka monitördeyse HUD
  bölgeleri yanlış yere denk gelir.
- Süreç DPI-farkında yapılır; %100–200 arası ölçeklerde bölge oranları
  oyunun kendi HUD ölçeğine bağlıdır (Python ile aynı varsayım).
- Hata ayıklama: `POE2_AUTOSTART_OVERLAY=1` ile uygulama overlay açık başlar.
