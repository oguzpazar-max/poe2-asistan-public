//! Overlay arka plan işçisi: ekran yakalama -> ön işleme -> Tesseract OCR ->
//! kaynak takibi -> uyarı sesi. Python `pot.py` içindeki `trigger_ocr`,
//! `play_alert_sound` ve `make_tone_wav` portudur.

use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, Result};
use image::ImageEncoder;

use crate::capture;
use crate::ocr::{self, AlertMode, Resource, ResourceTracker};

/// egui overlay penceresi ve işçi thread'i arasında paylaşılan durum.
#[derive(Debug)]
pub struct OverlayShared {
    pub status_text: String,
    pub alert_mode: Option<AlertMode>,
    pub manual_test_mode: Option<AlertMode>,
    pub pulse_step: u32,
    /// F10 basılma sayacı — ana panel değişikliği görmek için okur.
    pub panel_toggle_count: u32,
    /// F9 basılma sayacı — ana panel manuel testi uygular.
    pub f9_toggle_count: u32,
    /// Ctrl+D basılma sayacı — eşya fiyat kontrolü tetikler.
    pub price_check_count: u32,
    /// Sağ taraftaki oyun görev kutusundan OCR ile okunan son metin.
    pub active_quest_text: String,
    /// Ekran ortasından hedefe doğru sürekli animasyonlu yön oku (dx, dy, etiket).
    pub guide_arrow: Option<(f32, f32, String)>,
    /// Can / ES / Mana uyarı eşiği (%10 - %90, varsayılan 50).
    pub alert_threshold_pct: u32,
    /// Uyarı bip sesi açık mı?
    pub sound_enabled: bool,
    /// F12 basıldı: ana taraf uygulamayı kapatmalı.
    pub quit_requested: bool,
    /// Edit Modu açıkken OCR okuma kutuları ekranda çerçeve olarak gösterilir.
    pub edit_mode: bool,
    /// Özelleştirilebilir kısayol tuşları.
    pub hotkeys: crate::config::HotkeyConfig,
    /// Overlay aç/kapat kısayolu sayacı.
    pub overlay_toggle_count: u32,
    /// Makro kısayol sayaçları (/hideout, /remaining, /oos).
    pub macro_hideout_count: u32,
    pub macro_remaining_count: u32,
    pub macro_oos_count: u32,
}

impl Default for OverlayShared {
    fn default() -> Self {
        Self {
            status_text: "Okuma başlatılıyor...".to_string(),
            alert_mode: None,
            manual_test_mode: None,
            pulse_step: 0,
            panel_toggle_count: 0,
            f9_toggle_count: 0,
            price_check_count: 0,
            active_quest_text: String::new(),
            guide_arrow: None,
            alert_threshold_pct: 40,
            sound_enabled: true,
            quit_requested: false,
            edit_mode: false,
            hotkeys: crate::config::HotkeyConfig::default(),
            overlay_toggle_count: 0,
            macro_hideout_count: 0,
            macro_remaining_count: 0,
            macro_oos_count: 0,
        }
    }
}

impl OverlayShared {
    /// Manuel test (F9) varsa o, yoksa OCR uyarısı geçerli.
    pub fn effective_mode(&self) -> Option<AlertMode> {
        self.manual_test_mode.or(self.alert_mode)
    }
}

pub type Shared = Arc<Mutex<OverlayShared>>;

pub fn new_shared() -> Shared {
    Arc::new(Mutex::new(OverlayShared::default()))
}

/// Tesseract exe yolunu çözer: POE2_TESSERACT_EXE -> Program Files -> PATH.
pub fn find_tesseract() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("POE2_TESSERACT_EXE") {
        if Path::new(&p).is_file() {
            return Some(PathBuf::from(p));
        }
    }
    for cand in [
        r"C:\Program Files\Tesseract-OCR\tesseract.exe",
        r"C:\Program Files (x86)\Tesseract-OCR\tesseract.exe",
    ] {
        if Path::new(cand).is_file() {
            return Some(PathBuf::from(cand));
        }
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in path_var.split(';') {
            let cand = Path::new(dir).join("tesseract.exe");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

pub(crate) fn encode_png_gray(img: &image::GrayImage) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(Cursor::new(&mut buf));
    encoder.write_image(
        img.as_raw(),
        img.width(),
        img.height(),
        image::ColorType::L8.into(),
    )?;
    Ok(buf)
}

/// Tesseract'i stdin/stdout üzerinden çalıştırır (isteğe bağlı whitelist ile).
pub fn run_tesseract_with_whitelist(
    exe: &Path,
    png_bytes: &[u8],
    whitelist: Option<&str>,
) -> Result<String> {
    let mut cmd = Command::new(exe);
    cmd.args(["stdin", "stdout", "--psm", "6"]);
    if let Some(wl) = whitelist {
        cmd.args(["-c", &format!("tessedit_char_whitelist={wl}")]);
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| anyhow!("Tesseract başlatılamadı: {e}"))?;
    {
        let mut stdin = child.stdin.take().unwrap();
        let data = png_bytes.to_vec();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                let _ = stdin.write_all(&data);
            });
        });
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Err(anyhow!("Tesseract hata kodu ile çıktı: {}", out.status));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// Tesseract'i stdin/stdout üzerinden çalıştırır (Python pytesseract yapılandırmasıyla aynı).
pub fn run_tesseract(exe: &Path, png_bytes: &[u8]) -> Result<String> {
    run_tesseract_with_whitelist(
        exe,
        png_bytes,
        Some("0123456789/.,LMSWadefhilnprt"),
    )
}

/// Python `make_tone_wav` portu: 16-bit mono WAV, fade-in/out zarflı sinüs.
pub fn make_tone_wav(freq: f64, duration_ms: u32, volume: f64, sample_rate: u32) -> Vec<u8> {
    let n_samples = (sample_rate * duration_ms / 1000) as usize;
    let fade = (sample_rate as usize) / 100;
    let data_len = (n_samples * 2) as u32;
    let mut buf: Vec<u8> = Vec::with_capacity(44 + data_len as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36 + data_len).to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk boyutu
    buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
    buf.extend_from_slice(&1u16.to_le_bytes()); // mono
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byte rate
    buf.extend_from_slice(&2u16.to_le_bytes()); // block align
    buf.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..n_samples {
        let env = if i < fade {
            i as f64 / fade as f64
        } else if i > n_samples - fade {
            (n_samples - i) as f64 / fade as f64
        } else {
            1.0
        };
        let s = (32767.0 * volume * env
            * (2.0 * std::f64::consts::PI * freq * i as f64 / sample_rate as f64).sin())
            .round() as i16;
        buf.extend_from_slice(&s.to_le_bytes());
    }
    buf
}

fn red_sound() -> &'static [u8] {
    static S: OnceLock<Vec<u8>> = OnceLock::new();
    S.get_or_init(|| make_tone_wav(520.0, 180, 0.30, 44100))
}
fn blue_sound() -> &'static [u8] {
    static S: OnceLock<Vec<u8>> = OnceLock::new();
    S.get_or_init(|| make_tone_wav(880.0, 150, 0.25, 44100))
}

/// winsound.PlaySound karşılığı (WinMM, bellekten asenkron çalma).
pub fn play_alert_sound(mode: AlertMode) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Media::Audio::*;
        let bytes: &'static [u8] = match mode {
            AlertMode::Red | AlertMode::Both => red_sound(),
            AlertMode::Blue => blue_sound(),
        };
        // SND_MEMORY | SND_ASYNC; statik tampon oynatma boyunca yaşar.
        unsafe {
            PlaySoundW(
                bytes.as_ptr() as *const u16,
                std::ptr::null_mut(),
                SND_MEMORY | SND_ASYNC,
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = mode;
    }
}

fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub struct OverlayHandle {
    stop: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
    native: Option<crate::native_overlay::NativeOverlay>,
}

impl OverlayHandle {
    pub fn start(shared: Shared) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = stop.clone();
        let shared_clone = shared.clone();
        // Önce native layered pencere, sonra OCR işçisi
        let native = crate::native_overlay::NativeOverlay::start(shared.clone());
        let join = std::thread::spawn(move || {
            worker_loop(shared_clone, stop_clone);
        });
        Self {
            stop,
            join: Some(join),
            native: Some(native),
        }
    }

    pub fn stop(&mut self) {
        if let Some(mut n) = self.native.take() {
            n.stop();
        }
        self.stop.store(true, Ordering::Relaxed);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

impl Drop for OverlayHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

const VK_SHIFT: i32 = 0x10;
const VK_CONTROL: i32 = 0x11;
const VK_MENU: i32 = 0x12; // Alt

fn parse_key_vk(tok: &str) -> Option<i32> {
    let u = tok.trim().to_ascii_uppercase();
    if u.is_empty() || u == "YOK" || u == "NONE" {
        return None;
    }
    if let Some(num_s) = u.strip_prefix('F') {
        if let Ok(n) = num_s.parse::<i32>() {
            if (1..=12).contains(&n) {
                return Some(0x70 + (n - 1));
            }
        }
    }
    if u.len() == 1 {
        let b = u.as_bytes()[0];
        if b.is_ascii_uppercase() || b.is_ascii_digit() {
            return Some(b as i32);
        }
    }
    match u.as_str() {
        "SPACE" => Some(0x20),
        "TAB" => Some(0x09),
        "INSERT" => Some(0x2D),
        "HOME" => Some(0x24),
        "END" => Some(0x23),
        _ => None,
    }
}

pub fn is_hotkey_pressed(spec: &str) -> bool {
    let spec = spec.trim();
    if spec.is_empty() || spec.eq_ignore_ascii_case("yok") {
        return false;
    }
    let mut need_ctrl = false;
    let mut need_alt = false;
    let mut need_shift = false;
    let mut main_vk: Option<i32> = None;
    for part in spec.split('+') {
        let p = part.trim();
        if p.eq_ignore_ascii_case("ctrl") || p.eq_ignore_ascii_case("control") {
            need_ctrl = true;
        } else if p.eq_ignore_ascii_case("alt") {
            need_alt = true;
        } else if p.eq_ignore_ascii_case("shift") {
            need_shift = true;
        } else {
            main_vk = parse_key_vk(p);
        }
    }
    let Some(vk) = main_vk else {
        return false;
    };
    if need_ctrl && !key_down(VK_CONTROL) {
        return false;
    }
    if need_alt && !key_down(VK_MENU) {
        return false;
    }
    if need_shift && !key_down(VK_SHIFT) {
        return false;
    }
    key_down(vk)
}

#[cfg(windows)]
pub(crate) fn key_down(vk: i32) -> bool {
    unsafe {
        windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(vk) & 0x8000u16 as i16
            != 0
    }
}

#[cfg(not(windows))]
pub(crate) fn key_down(_vk: i32) -> bool {
    false
}

/// Kısayol tuşları kenar algılama — uygulama yaşamı boyunca çalışan ayrı thread'den
/// ~5 ms aralıkla yoklanır.
fn poll_global_hotkeys(shared: &Shared, was: &mut [bool; 8]) {
    let hk = shared
        .lock()
        .map(|s| s.hotkeys.clone())
        .unwrap_or_default();

    let specs = [
        hk.quit_app.as_str(),
        hk.ocr_test.as_str(),
        hk.pob_trade.as_str(),
        hk.price_check.as_str(),
        hk.overlay_toggle.as_str(),
        hk.macro_hideout.as_str(),
        hk.macro_remaining.as_str(),
        hk.macro_oos.as_str(),
    ];

    let mut edges = [false; 8];
    for (i, sp) in specs.iter().enumerate() {
        let down = is_hotkey_pressed(sp);
        edges[i] = down && !was[i];
        was[i] = down;
    }

    if edges.iter().any(|&e| e) {
        if let Ok(mut s) = shared.lock() {
            if edges[0] {
                s.quit_requested = true;
            }
            if edges[1] {
                s.f9_toggle_count = s.f9_toggle_count.wrapping_add(1);
            }
            if edges[2] {
                s.panel_toggle_count = s.panel_toggle_count.wrapping_add(1);
            }
            if edges[3] {
                s.price_check_count = s.price_check_count.wrapping_add(1);
            }
            if edges[4] {
                s.overlay_toggle_count = s.overlay_toggle_count.wrapping_add(1);
            }
            if edges[5] {
                s.macro_hideout_count = s.macro_hideout_count.wrapping_add(1);
            }
            if edges[6] {
                s.macro_remaining_count = s.macro_remaining_count.wrapping_add(1);
            }
            if edges[7] {
                s.macro_oos_count = s.macro_oos_count.wrapping_add(1);
            }
        }
    }
}

/// Uygulama geneli hotkey thread'ini başlatır (overlay kapalıyken bile çalışır).
pub fn spawn_hotkey_thread(
    shared: Shared,
    stop: Arc<AtomicBool>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut was = [false; 8];
        while !stop.load(Ordering::Relaxed) {
            poll_global_hotkeys(&shared, &mut was);
            std::thread::sleep(Duration::from_millis(5));
        }
    })
}

fn worker_loop(shared: Shared, stop: Arc<AtomicBool>) {
    capture::ensure_dpi_awareness();
    let mut tracker = ResourceTracker::new();
    let mut last_sound_mode: Option<AlertMode> = None;
    let mut last_sound_time = 0.0f64;
    let mut tick_count: u32 = 0;

    while !stop.load(Ordering::Relaxed) {
        tick_count = tick_count.wrapping_add(1);
        // Manuel test modunda OCR atlanır (Python trigger_ocr ile aynı)
        let manual = shared.lock().map(|s| s.manual_test_mode).unwrap_or(None);
        if manual.is_none() {
            match ocr_cycle(&mut tracker) {
                Ok((life, shield, mana)) => {
                    let now = now_secs();
                    let (thresh_pct, sound_on) = shared
                        .lock()
                        .map(|s| (s.alert_threshold_pct, s.sound_enabled))
                        .unwrap_or((40, true));
                    let new_mode = ocr::decide_alert_with_threshold(
                        life,
                        shield,
                        mana,
                        (thresh_pct.clamp(10, 90) as f64) / 100.0,
                    );
                    if let Some(m) = new_mode {
                        if sound_on && (last_sound_mode != Some(m) || now - last_sound_time > 2.5) {
                            play_alert_sound(m);
                            last_sound_time = now;
                        }
                    }
                    last_sound_mode = new_mode;
                    if let Ok(mut s) = shared.lock() {
                        s.alert_mode = new_mode;
                        let text = ocr::format_status_text(life, shield, mana);
                        if !text.is_empty() {
                            s.status_text = text;
                        }
                    }
                }
                Err(e) => {
                    if let Ok(mut s) = shared.lock() {
                        s.status_text = format!("OCR Hatası: {e}");
                    }
                }
            }
            // Her ~1.6 saniyede bir sağ taraftaki görev metnini oku
            if tick_count % 10 == 0 {
                if let Some(exe) = find_tesseract() {
                    if let Ok(qimg) = capture::capture_quest_region() {
                        if let Ok(qpng) = encode_png_gray(&ocr::preprocess_for_ocr(&qimg)) {
                            if let Ok(qtxt) = run_tesseract_with_whitelist(&exe, &qpng, None) {
                                if let Ok(mut s) = shared.lock() {
                                    s.active_quest_text = qtxt.trim().to_string();
                                }
                            }
                        }
                    }
                }
            }
        }
        // ~160 ms bekle (Python ocr_timer), stop bayrağına duyarlı.
        // (Hotkey'ler ayrı thread'de yoklanır.)
        for _ in 0..16 {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn ocr_cycle(
    tracker: &mut ResourceTracker,
) -> Result<(Option<ocr::NumPair>, Option<ocr::NumPair>, Option<ocr::NumPair>)> {
    let exe = find_tesseract().ok_or_else(|| {
        anyhow!(
            "Tesseract bulunamadı. Kurulum: winget install UB-Mannheim.TesseractOCR \
             (varsayılan yol: C:\\Program Files\\Tesseract-OCR\\tesseract.exe)"
        )
    })?;
    let (life_img, mana_img) = capture::capture_life_and_mana()?;

    let life_png = encode_png_gray(&ocr::preprocess_for_ocr(&life_img))?;
    let life_txt = run_tesseract(&exe, &life_png)?;
    let (raw_life, raw_shield) = ocr::parse_left_box(&life_txt);

    let mana_png = encode_png_gray(&ocr::preprocess_for_ocr(&mana_img))?;
    let mana_txt = run_tesseract(&exe, &mana_png)?;
    let raw_mana = ocr::parse_right_box(&mana_txt);

    let now = now_secs();
    let life = tracker.update(Resource::Life, raw_life, now);
    let shield = tracker.update(Resource::Shield, raw_shield, now);
    let mana = tracker.update(Resource::Mana, raw_mana, now);
    Ok((life, shield, mana))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tone_wav_header_and_length() {
        let wav = make_tone_wav(520.0, 180, 0.30, 44100);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        // 44 bayt başlık + 44100*0.180*2 bayt veri
        assert_eq!(wav.len(), 44 + 7938 * 2);
        // zarf ortasında sıfırdan farklı örnekler var
        let mid = 44 + 4000 * 2;
        let sample = i16::from_le_bytes([wav[mid], wav[mid + 1]]);
        assert_ne!(sample, 0);
        // ilk örnek fade-in nedeniyle 0
        assert_eq!(i16::from_le_bytes([wav[44], wav[45]]), 0);
    }

    #[test]
    fn png_encode_roundtrip() {
        let img = image::GrayImage::from_pixel(8, 4, image::Luma([200u8]));
        let bytes = encode_png_gray(&img).unwrap();
        assert_eq!(&bytes[0..4], b"\x89PNG");
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (8, 4));
    }

    #[test]
    fn find_tesseract_on_this_machine() {
        let default = Path::new(r"C:\Program Files\Tesseract-OCR\tesseract.exe");
        if default.is_file() {
            assert!(find_tesseract().is_some());
        }
    }
}
