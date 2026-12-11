//! Şeffaf, sürüklenebilir native Win32 HUD Widget'ları:
//! 1. Campaign HUD: Speedrun-optimize görevler (sadece şart + pasif/kalıcı stat verenler),
//!    rota zinciri ve sağdaki görev kutusuyla (OCR) eşleşen aktif adım vurgusu.
//! 2. Mini-Map / Layout HUD: Poligon harita silüeti, iç engeller, yeşil speedrun rotası,
//!    kapılar, `< 1 / N >` varyant seçici, `↻` döndürme ve `⇄` ayna butonları.
//! 3. Price Check HUD (`Ctrl+D`): Sadece eşya üzerindeyken imlecin yanında açılır;
//!    `Esc` ile veya fare uzaklaşınca otomatik gizlenir.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::campaign::{self, NodeKind};
use crate::price_check::{self, ModFilterOption, ParsedGameItem, PriceCheckResult};

#[derive(Debug, Clone)]
pub struct HudState {
    pub campaign_visible: bool,
    pub minimap_visible: bool,
    pub price_visible: bool,
    pub current_zone: String,
    pub layout_index: usize,
    pub active_layout_file: Option<String>,
    pub layout_confident: bool,
    pub layout_score: f32,
    pub manual_layout_locked: bool,
    pub scored_layouts: Vec<(usize, String, f32)>,
    pub layout_rotation: u8, // 0, 1, 2, 3 (90° adımlar)
    pub layout_flip_x: bool,
    pub user_overrode_orientation: bool,
    pub minimap_scale: u8, // 0=Küçük (290), 1=Orta (370), 2=Büyük (450)
    pub minimap_zoom: u8,  // 0=0.75x, 1=1.0x, 2=1.5x, 3=2.2x
    pub minimap_pan: (f32, f32),
    pub minimap_capture_mode: u8, // 0=Dar, 1=Normal, 2=Geniş (zoom-out)
    pub edit_mode: bool,
    pub campaign_pos: Option<(i32, i32)>,
    pub minimap_pos: Option<(i32, i32)>,
    pub pob_pos: Option<(i32, i32)>,
    pub logs: Vec<String>,
    pub active_quest_text: String,
    pub manual_obj_offset: usize,
    pub selected_obj_override: Option<usize>,
    pub est_player_pos: Option<(f32, f32)>,
    pub active_league: String,
    // --- F10 Yüzen PoB & Trade Penceresi ---
    pub pob_visible: bool,
    pub pob_loading: bool,
    pub pob_error: Option<String>,
    pub pob_summary: String,
    pub pob_variant_idx: usize,
    pub pob_min_80: bool,
    pub pob_scroll: usize,
    pub pob_variants: Vec<(String, Vec<(String, String, String, String)>)>,
    pub price_loading: bool,
    pub price_error: Option<String>,
    pub price_item: Option<ParsedGameItem>,
    pub price_filters: Vec<ModFilterOption>,
    pub price_mods_collapsed: bool,
    pub price_result: Option<PriceCheckResult>,
    pub price_anchor: Option<(i32, i32)>,
    pub price_opened_at: Option<Instant>,
    pub client_log_path: Option<std::path::PathBuf>,
    pub guide_arrows_enabled: bool,
    pub lang_en: bool,
}

impl Default for HudState {
    fn default() -> Self {
        Self {
            campaign_visible: false,
            minimap_visible: false,
            price_visible: false,
            current_zone: "Clearfell".to_string(),
            layout_index: 0,
            active_layout_file: None,
            layout_confident: false,
            layout_score: 0.0,
            manual_layout_locked: false,
            scored_layouts: Vec::new(),
            layout_rotation: 0,
            layout_flip_x: false,
            user_overrode_orientation: false,
            minimap_scale: 1,
            minimap_zoom: 1,
            minimap_pan: (0.5, 0.5),
            minimap_capture_mode: 1,
            edit_mode: false,
            campaign_pos: None,
            minimap_pos: None,
            pob_pos: None,
            logs: Vec::new(),
            active_quest_text: String::new(),
            manual_obj_offset: 0,
            selected_obj_override: None,
            est_player_pos: None,
            active_league: "Standard".to_string(),
            pob_visible: false,
            pob_loading: false,
            pob_error: None,
            pob_summary: String::new(),
            pob_variant_idx: 0,
            pob_min_80: true,
            pob_scroll: 0,
            pob_variants: Vec::new(),
            price_loading: false,
            price_error: None,
            price_item: None,
            price_filters: Vec::new(),
            price_mods_collapsed: false,
            price_result: None,
            price_anchor: None,
            price_opened_at: None,
            client_log_path: None,
            guide_arrows_enabled: false,
            lang_en: false,
        }
    }
}

pub type SharedHud = Arc<Mutex<HudState>>;

pub fn new_shared_hud() -> SharedHud {
    Arc::new(Mutex::new(HudState::default()))
}

/// Önemli olayları `ÖNEMLİ LOGLAR` paneli için thread-safe şekilde ekler (en fazla 80 satır).
pub fn push_log(shared: &SharedHud, msg: &str) {
    if let Ok(mut s) = shared.lock() {
        let now = chrono_hhmmss();
        s.logs.push(format!("[{now}] {msg}"));
        if s.logs.len() > 80 {
            let excess = s.logs.len() - 80;
            s.logs.drain(0..excess);
        }
    }
}

fn chrono_hhmmss() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let h = (secs / 3600) % 24;
    let m = (secs / 60) % 60;
    let s = secs % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

#[cfg(windows)]
pub fn cursor_pos() -> (i32, i32) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut pt = POINT { x: 0, y: 0 };
    unsafe {
        GetCursorPos(&mut pt);
    }
    (pt.x, pt.y)
}

#[cfg(not(windows))]
pub fn cursor_pos() -> (i32, i32) {
    (400, 300)
}

#[cfg(windows)]
pub struct HudWidgetsHandle {
    stop_hwnds: Arc<Mutex<Vec<isize>>>,
    stop_flag: Arc<std::sync::atomic::AtomicBool>,
    joins: Vec<std::thread::JoinHandle<()>>,
}

#[cfg(not(windows))]
pub struct HudWidgetsHandle;

impl HudWidgetsHandle {
    pub fn start(shared: SharedHud, overlay_shared: crate::overlay::Shared) -> Self {
        #[cfg(windows)]
        {
            let hwnds = Arc::new(Mutex::new(Vec::new()));
            let stop_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let mut joins = Vec::new();
            for kind in [
            WidgetKind::Campaign,
            WidgetKind::Minimap,
            WidgetKind::PriceCheck,
            WidgetKind::PobTrade,
        ] {
                let s = shared.clone();
                let h = hwnds.clone();
                joins.push(std::thread::spawn(move || {
                    imp::widget_thread(kind, s, h);
                }));
            }
            // Arka plan Client.txt + otomatik layout + yön oku izleyicisi
            let s_bg = shared.clone();
            let o_bg = overlay_shared.clone();
            let f_bg = stop_flag.clone();
            joins.push(std::thread::spawn(move || {
                imp::campaign_watcher_loop(s_bg, o_bg, f_bg);
            }));
            Self {
                stop_hwnds: hwnds,
                stop_flag,
                joins,
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (shared, overlay_shared);
            Self
        }
    }

    pub fn stop(&mut self) {
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
            self.stop_flag.store(true, std::sync::atomic::Ordering::Relaxed);
            if let Ok(list) = self.stop_hwnds.lock() {
                for &hwnd in list.iter() {
                    if hwnd != 0 {
                        unsafe {
                            PostMessageW(hwnd as *mut std::ffi::c_void, WM_CLOSE, 0, 0);
                        }
                    }
                }
            }
            for j in self.joins.drain(..) {
                let _ = j.join();
            }
        }
    }
}

#[cfg(windows)]
impl Drop for HudWidgetsHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WidgetKind {
    Campaign,
    Minimap,
    PriceCheck,
    PobTrade,
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::sync::{Arc, Mutex};

    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, ReleaseCapture};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    use super::{campaign, cursor_pos, price_check, NodeKind, SharedHud, WidgetKind};
    use crate::{layout_assets, trade};

    const WM_TIMER_HUD: u32 = 0x0113;
    const VK_ESCAPE: i32 = 0x1B;
    const VK_TAB: i32 = 0x09;

    #[derive(Clone)]
    struct ClickRect {
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        action: ClickAction,
    }

    #[derive(Clone, Copy)]
    enum ClickAction {
        PrevZone,
        NextZone,
        AdvanceObjective,
        SelectObjective(usize),
        RotateLayout,
        FlipLayout,
        ZoomOutMinimap,
        ZoomInMinimap,
        CycleHudZoom,
        CycleCaptureMode,
        LearnMinimapLayout,
        ClosePrice,
        OpenTradeUrl,
        ToggleCollapseMods,
        SelectAllMods,
        ClearAllMods,
        ToggleMod(usize),
        DecModMin(usize),
        IncModMin(usize),
        ClosePob,
        PasteAndAnalyzePob,
        PrevPobVariant,
        NextPobVariant,
        TogglePobMin80,
        ScrollPobUp,
        ScrollPobDown,
        OpenPobItemTrade(usize),
    }

    struct WinState {
        kind: WidgetKind,
        shared: SharedHud,
        visible_now: bool,
        last_sig: String,
        last_anchor: Option<(i32, i32)>,
        hover_pos: Option<(i32, i32)>,
        click_rects: Vec<ClickRect>,
        w: i32,
        h: i32,
        tab_was_down: bool,
        last_auto_learn_zone: String,
        last_auto_learn_at: Option<std::time::Instant>,
        auto_learn_count: u8,
    }

    fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
        (r as COLORREF) | ((g as COLORREF) << 8) | ((b as COLORREF) << 16)
    }

    fn transform_pt(nx: f32, ny: f32, rot: u8, flip_x: bool) -> (f32, f32) {
        let mut x = if flip_x { 1.0 - nx } else { nx };
        let mut y = ny;
        for _ in 0..(rot % 4) {
            let ox = x;
            x = 1.0 - y;
            y = ox;
        }
        (x, y)
    }

    pub(super) fn campaign_watcher_loop(
        shared: SharedHud,
        overlay_shared: crate::overlay::Shared,
        stop: Arc<std::sync::atomic::AtomicBool>,
    ) {
        let initial_path = shared
            .lock()
            .ok()
            .and_then(|s| s.client_log_path.clone())
            .or_else(|| layout_assets::scan_poe2_installation().and_then(|i| i.client_txt));
        let mut tailer = campaign::ClientLogTailer::new(initial_path);
        let mut last_log_path = shared.lock().ok().and_then(|s| s.client_log_path.clone());
        let mut ticks: u32 = 0;
        let mut zone_ticks: u32 = 0;
        let mut layout_locked = false;
        let mut cand_ema: Vec<f32> = Vec::new();
        let mut cand_orient: Vec<(u8, bool, f32)> = Vec::new();
        let mut cand_samples: u32 = 0;
        let mut cached_zone_name = String::new();
        let mut cached_templates: Vec<(String, image::RgbImage)> = Vec::new();

        // İlk açılışta son bölgeyi yakala
        if let Some(z) = tailer.poll_latest_zone() {
            if let Ok(mut s) = shared.lock() {
                s.current_zone = z;
                s.layout_index = 0;
                s.layout_confident = false;
            }
        }

        while !stop.load(std::sync::atomic::Ordering::Relaxed) {
            ticks = ticks.wrapping_add(1);

            let want_path = shared.lock().ok().and_then(|s| s.client_log_path.clone());
            if want_path != last_log_path {
                last_log_path = want_path.clone();
                tailer.set_path(want_path);
            }

            let new_zone = tailer.poll_latest_zone();

            // Sağdaki görev listesini oku (Campaign HUD veya Yön Okları açıksa bağımsız çalışır)
            let (want_quest_ocr, _cur_zone, arrows_on) = {
                let Ok(s) = shared.lock() else {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    continue;
                };
                (
                    s.campaign_visible || s.guide_arrows_enabled,
                    s.current_zone.clone(),
                    s.guide_arrows_enabled,
                )
            };

            if want_quest_ocr && ticks % 6 == 0 {
                if let Some(exe) = crate::overlay::find_tesseract() {
                    if let Ok(qimg) = crate::capture::capture_quest_region() {
                        if let Ok(qpng) = crate::overlay::encode_png_gray(&crate::ocr::preprocess_quest_for_ocr(&qimg)) {
                            if let Ok(qtxt) = crate::overlay::run_tesseract_with_whitelist(&exe, &qpng, None) {
                                let trimmed = qtxt.trim().to_string();
                                if !trimmed.is_empty() {
                                    if let Ok(mut o) = overlay_shared.lock() {
                                        o.active_quest_text = trimmed;
                                    }
                                }
                            }
                        }
                    }
                }
            }

            let quest_txt = overlay_shared
                .lock()
                .map(|o| o.active_quest_text.clone())
                .unwrap_or_default();

            let mut zone_changed_log: Option<String> = None;
            let cur_zone = {
                let Ok(mut s) = shared.lock() else {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    continue;
                };
                if !quest_txt.is_empty() && s.active_quest_text != quest_txt {
                    s.active_quest_text = quest_txt.clone();
                }
                if let Some(z) = new_zone {
                    if s.current_zone != z {
                        zone_changed_log = Some(z.clone());
                        s.current_zone = z;
                        s.layout_index = 0;
                        s.active_layout_file = None;
                        s.layout_confident = false;
                        s.layout_score = 0.0;
                        s.manual_layout_locked = false;
                        s.scored_layouts.clear();
                        s.layout_rotation = 0;
                        s.layout_flip_x = false;
                        s.user_overrode_orientation = false;
                        s.minimap_pan = (0.5, 0.5);
                        s.manual_obj_offset = 0;
                        s.selected_obj_override = None;
                        s.est_player_pos = None;
                        layout_locked = false;
                        zone_ticks = 0;
                        cand_ema.clear();
                        cand_orient.clear();
                        cand_samples = 0;
                        cached_zone_name.clear();
                        cached_templates.clear();
                    }
                }
                s.current_zone.clone()
            };
            if let Some(log_z) = zone_changed_log {
                super::push_log(&shared, &format!("Bölge geçişi: {log_z}"));
            }

            zone_ticks = zone_ticks.wrapping_add(1);

            // Bölge şablonlarını bir kez yükle (her karede disk/önbellek taramasını önle)
            if !campaign::is_town_zone(&cur_zone) && cached_zone_name != cur_zone {
                cached_zone_name = cur_zone.clone();
                let area_id = layout_assets::zone_to_area_id(&cur_zone);
                let files = area_id
                    .map(layout_assets::get_area_layout_files)
                    .unwrap_or_default();
                cached_templates = files
                    .iter()
                    .filter_map(|f| {
                        let img = layout_assets::load_layout_image(f)?;
                        if f.starts_with("custom/") || layout_assets::is_template_detailed_map(&img) {
                            Some((f.clone(), img))
                        } else {
                            None
                        }
                    })
                    .collect();
                cand_ema = vec![0.0; cached_templates.len()];
                cand_orient = vec![(0, false, 0.0); cached_templates.len()];
                cand_samples = 0;
                if let Ok(mut s) = shared.lock() {
                    s.scored_layouts = cached_templates
                        .iter()
                        .enumerate()
                        .map(|(i, (f, _))| (i, f.clone(), 0.0))
                        .collect();
                }
            }

            // Sürekli gerçek minimap'ten veri çekip tüm olası layout'ları puanla:
            // - İlk 12-15 sn (zone_ticks <= 52): her 0.5 sn'de bir (ticks % 2 == 0)
            // - Belirlendikten sonra: her 1.5 sn'de bir (ticks % 6 == 0)
            // - Başka bir layout benzerlik puanıyla öne geçmedikçe aktif şablonu DEĞİŞTİRME!
            let should_sample = !campaign::is_town_zone(&cur_zone)
                && zone_ticks >= 4
                && ((!layout_locked && ticks % 2 == 0) || (layout_locked && ticks % 6 == 0));

            if should_sample {
                let cap_mode = shared.lock().map(|s| s.minimap_capture_mode).unwrap_or(1);
                if cached_templates.len() == 1 {
                    if !layout_locked && zone_ticks >= 8 {
                        if let Ok(mut s) = shared.lock() {
                            s.active_layout_file = Some(cached_templates[0].0.clone());
                            s.layout_index = 0;
                            s.layout_score = 1.0;
                            s.layout_confident = true;
                        }
                        layout_locked = true;
                    } else if layout_locked && ticks % 12 == 0 {
                        let imgs = [cached_templates[0].1.clone()];
                        if let Ok(mm) = crate::capture::capture_corner_minimap_mode(cap_mode) {
                            if let Some(scores) = layout_assets::score_all_templates(&mm, &imgs) {
                                let (rot, flip, sim) = scores[0];
                                if let Ok(mut s) = shared.lock() {
                                    let is_custom = s.active_layout_file.as_deref().map(|f| f.starts_with("custom/")).unwrap_or(false);
                                    if !is_custom && !s.user_overrode_orientation && sim >= 0.68 {
                                        s.layout_rotation = rot;
                                        s.layout_flip_x = flip;
                                        s.layout_score = sim;
                                    }
                                }
                            }
                        }
                    }
                } else if cached_templates.len() > 1 {
                    let imgs: Vec<image::RgbImage> = cached_templates.iter().map(|(_, i)| i.clone()).collect();
                    if let Ok(mm) = crate::capture::capture_corner_minimap_mode(cap_mode) {
                        if let Some(scores) = layout_assets::score_all_templates(&mm, &imgs) {
                            let pref_boost = layout_assets::zone_to_area_id(&cur_zone)
                                .and_then(|aid| layout_assets::learned_preference_boost(aid, &mm));
                            for (i, &(rot, flip, sc)) in scores.iter().enumerate() {
                                let mut adj_sc = sc;
                                let mut adj_rot = rot;
                                let mut adj_flip = flip;
                                if let Some((ref pf, p_rot, p_flip, _)) = pref_boost {
                                    if cached_templates[i].0 == *pf {
                                        adj_sc = (sc + 0.12).min(1.0);
                                        adj_rot = p_rot;
                                        adj_flip = p_flip;
                                    }
                                }
                                cand_ema[i] = if cand_samples == 0 {
                                    adj_sc
                                } else {
                                    cand_ema[i] * 0.75 + adj_sc * 0.25
                                };
                                cand_orient[i] = (adj_rot, adj_flip, adj_sc);
                            }
                            cand_samples += 1;
                            let mut ranked: Vec<(usize, String, f32)> = cached_templates
                                .iter()
                                .enumerate()
                                .map(|(i, (f, _))| (i, f.clone(), cand_ema[i]))
                                .collect();
                            ranked.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
                            if let Ok(mut s) = shared.lock() {
                                s.scored_layouts = ranked;
                            }
                        }
                    }

                    // En yüksek ve ikinci en yüksek puanlı layout'u bul
                    let mut best_idx = 0usize;
                    let mut best_score = -1.0f32;
                    for (i, &sc) in cand_ema.iter().enumerate() {
                        if sc > best_score {
                            best_score = sc;
                            best_idx = i;
                        }
                    }
                    let second_score = cand_ema
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| *i != best_idx)
                        .map(|(_, &sc)| sc)
                        .fold(-1.0f32, f32::max);
                    let margin = best_score - second_score;

                    if !layout_locked {
                        // En geç ~12-13 sn (48 tick) içinde veya net fark oluştuğunda şablonu belirle
                        let clear_early = cand_samples >= 4 && best_score >= 0.54 && margin >= 0.045;
                        let deadline_reached = zone_ticks >= 48;
                        if clear_early || deadline_reached {
                            let chosen = if cand_samples > 0 { best_idx } else { 0 };
                            let (rot, flip, orient_sc) = cand_orient[chosen];
                            if let Ok(mut s) = shared.lock() {
                                if !s.manual_layout_locked {
                                    s.active_layout_file = Some(cached_templates[chosen].0.clone());
                                    s.layout_index = chosen;
                                    s.layout_score = best_score.max(0.0);
                                    s.layout_confident = true;
                                    if !s.user_overrode_orientation && orient_sc >= 0.62 {
                                        s.layout_rotation = rot;
                                        s.layout_flip_x = flip;
                                    }
                                }
                            }
                            layout_locked = true;
                            super::push_log(
                                &shared,
                                &format!(
                                    "Layout belirlendi: {} (%{})",
                                    cached_templates[chosen].0,
                                    (best_score.max(0.0) * 100.0).round() as i32
                                ),
                            );
                        }
                    } else if cand_samples > 0 {
                        // Kilitlendikten sonra: manuel seçim aktifse veya başka layout öne geçmediyse GÜNCELLEME!
                        if let Ok(mut s) = shared.lock() {
                            let is_custom = s.active_layout_file.as_deref().map(|f| f.starts_with("custom/")).unwrap_or(false);
                            if !is_custom && !s.manual_layout_locked {
                                let cur_idx = s.layout_index.min(cand_ema.len().saturating_sub(1));
                                let cur_score = cand_ema[cur_idx];
                                if best_idx != cur_idx && best_score > cur_score + 0.035 {
                                    s.active_layout_file = Some(cached_templates[best_idx].0.clone());
                                    s.layout_index = best_idx;
                                    s.layout_score = best_score;
                                    let (rot, flip, orient_sc) = cand_orient[best_idx];
                                    if !s.user_overrode_orientation && orient_sc >= 0.65 {
                                        s.layout_rotation = rot;
                                        s.layout_flip_x = flip;
                                    }
                                } else {
                                    s.layout_score = cur_score;
                                }
                            }
                        }
                    }
                } else if !layout_locked {
                    if let Some(zinfo) = campaign::find_zone(&cur_zone) {
                        if zinfo.layouts.len() <= 1 || zone_ticks >= 48 {
                            if let Ok(mut s) = shared.lock() {
                                s.layout_confident = true;
                                s.layout_index = 0.min(zinfo.layouts.len().saturating_sub(1));
                            }
                            layout_locked = true;
                            super::push_log(&shared, &format!("Poligon layout belirlendi: {cur_zone}"));
                        } else if let Ok(mm) = crate::capture::capture_corner_minimap_mode(cap_mode) {
                            if let Some((best, score)) = campaign::detect_best_layout_scored(zinfo, &mm) {
                                if score >= 0.04 {
                                    if let Ok(mut s) = shared.lock() {
                                        s.layout_index = best;
                                        s.layout_confident = true;
                                    }
                                    layout_locked = true;
                                }
                            }
                        }
                    }
                }
            }

            // Sağ üst köşe minimap kullanıcıları için de otomatik öğrenme (her ~10 sn, şablon <= 1 veya seyrekse)
            if ticks % 40 == 0 && zone_ticks >= 24 && !campaign::is_town_zone(&cur_zone) && cached_templates.len() <= 1 {
                let (mm_on, cap_m, is_custom) = shared
                    .lock()
                    .ok()
                    .map(|s| {
                        (
                            s.minimap_visible,
                            s.minimap_capture_mode,
                            s.active_layout_file.as_deref().map(|f| f.starts_with("custom/")).unwrap_or(false),
                        )
                    })
                    .unwrap_or((false, 1, false));
                if mm_on && !is_custom {
                    if let Some(area_id) = layout_assets::zone_to_area_id(&cur_zone) {
                        if let Ok(mm) = crate::capture::capture_corner_minimap_mode(cap_m) {
                            if let Some(saved_name) = layout_assets::learn_layout_from_capture(area_id, &cur_zone, &mm) {
                                if let Ok(mut s) = shared.lock() {
                                    s.active_layout_file = Some(saved_name.clone());
                                    s.layout_confident = true;
                                    s.layout_rotation = 0;
                                    s.layout_flip_x = false;
                                    s.user_overrode_orientation = true;
                                }
                                super::push_log(&shared, &format!("Köşe minimap oto-öğrenme: {saved_name}"));
                            }
                        }
                    }
                }
            }

            // Yön oku için en yüksek tahmin puanlı şablon konumunu hesapla (her ~1 sn)
            if arrows_on && layout_locked && ticks % 4 == 0 && !campaign::is_town_zone(&cur_zone) {
                let track = shared.lock().ok().and_then(|s| {
                    if s.layout_confident {
                        s.active_layout_file.clone().map(|f| {
                            (
                                f,
                                s.layout_rotation,
                                s.layout_flip_x,
                                s.minimap_capture_mode,
                                s.est_player_pos,
                            )
                        })
                    } else {
                        None
                    }
                });
                if let Some((fname, rot, flip_x, cap_mode, prev_pos)) = track {
                    if let Some(trans_tmpl) = layout_assets::load_transformed_layout_image(&fname, rot, flip_x) {
                        if let Ok(mm) = crate::capture::capture_corner_minimap_mode(cap_mode) {
                            if let Some((nx, ny, _sim)) = layout_assets::estimate_best_position_on_template(&mm, &trans_tmpl) {
                                let smoothed = if let Some((ox, oy)) = prev_pos {
                                    let dist = ((nx - ox).powi(2) + (ny - oy).powi(2)).sqrt();
                                    if dist < 0.35 {
                                        (ox * 0.65 + nx * 0.35, oy * 0.65 + ny * 0.35)
                                    } else {
                                        (nx, ny)
                                    }
                                } else {
                                    (nx, ny)
                                };
                                if let Ok(mut s) = shared.lock() {
                                    s.est_player_pos = Some(smoothed);
                                }
                            }
                        }
                    }
                }
            }

            // Yalnızca layout'tan emin olunduğunda ve kasaba dışında ekran üstü yön oklarını göster
            let arrow = if arrows_on {
                let (idx, m_off, ov_obj, est_pos, confident, rot, flip_x, active_file) = shared
                    .lock()
                    .map(|s| {
                        (
                            s.layout_index,
                            s.manual_obj_offset,
                            s.selected_obj_override,
                            s.est_player_pos,
                            s.layout_confident,
                            s.layout_rotation,
                            s.layout_flip_x,
                            s.active_layout_file.clone(),
                        )
                    })
                    .unwrap_or((0, 0, None, None, false, 0, false, None));
                if confident && !campaign::is_town_zone(&cur_zone) {
                    let node_dir = campaign::find_zone(&cur_zone).and_then(|z| {
                        campaign::compute_guide_direction_from_pos(
                            z,
                            idx,
                            &quest_txt,
                            m_off,
                            ov_obj,
                            rot,
                            flip_x,
                            est_pos,
                        )
                    });
                    if node_dir.is_some() {
                        node_dir
                    } else {
                        let tmpl_dir = active_file
                            .as_deref()
                            .and_then(layout_assets::load_layout_image)
                            .and_then(|img| layout_assets::compute_template_compass_dir(&img, rot, flip_x));
                        if let Some((dx, dy)) = tmpl_dir {
                            let lbl = campaign::find_zone(&cur_zone)
                                .and_then(|z| {
                                    let ai = ov_obj.unwrap_or_else(|| campaign::active_objective_index(z, &quest_txt).max(m_off));
                                    z.objectives.get(ai).or_else(|| z.objectives.last()).map(|o| o.text)
                                })
                                .unwrap_or(&cur_zone)
                                .to_string();
                            Some((dx, dy, lbl))
                        } else {
                            None
                        }
                    }
                } else {
                    None
                }
            } else {
                None
            };
            if let Ok(mut o) = overlay_shared.lock() {
                o.guide_arrow = arrow;
            }

            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    }

    pub(super) fn widget_thread(
        kind: WidgetKind,
        shared: SharedHud,
        hwnds: Arc<Mutex<Vec<isize>>>,
    ) {
        unsafe {
            let class_str = match kind {
                WidgetKind::Campaign => "PoE2HudCampaign",
                WidgetKind::Minimap => "PoE2HudMinimap",
                WidgetKind::PriceCheck => "PoE2HudPrice",
                WidgetKind::PobTrade => "PoE2HudPobTrade",
            };
            let class_name: Vec<u16> = class_str.encode_utf16().chain(std::iter::once(0)).collect();
            let hinstance = GetModuleHandleW(std::ptr::null());
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: std::ptr::null_mut(),
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
            };
            RegisterClassW(&wc);

            let (sx, sy, sw, sh) = crate::capture::screen_rect();
            let saved_pos = shared.lock().ok().and_then(|s| match kind {
                WidgetKind::Campaign => s.campaign_pos,
                WidgetKind::Minimap => s.minimap_pos,
                WidgetKind::PobTrade => s.pob_pos,
                WidgetKind::PriceCheck => None,
            });
            let (w, h, def_x, def_y) = match kind {
                WidgetKind::Campaign => (480, 210, sx + 22, sy + (sh / 4).max(120)),
                // Oyunun sağ üst minimap'i ve görev listesiyle çakışmaması için soluna yerleştir
                WidgetKind::Minimap => (370, 432, sx + (sw - 800).max(20), sy + 20),
                WidgetKind::PriceCheck => (410, 540, sx + (sw / 2 - 205).max(20), sy + (sh / 5).max(40)),
                WidgetKind::PobTrade => (440, 560, sx + (sw - 460).max(20), sy + (sh / 6).max(30)),
            };
            let (px, py) = if let Some((cx, cy)) = saved_pos {
                (
                    cx.clamp(sx, (sx + sw - 80).max(sx)),
                    cy.clamp(sy, (sy + sh - 60).max(sy)),
                )
            } else {
                (def_x, def_y)
            };

            let title: Vec<u16> = class_str.encode_utf16().chain(std::iter::once(0)).collect();
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                px,
                py,
                w,
                h,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return;
            }

            let state = Box::new(WinState {
                kind,
                shared,
                visible_now: false,
                last_sig: String::new(),
                last_anchor: None,
                hover_pos: None,
                click_rects: Vec::new(),
                w,
                h,
                tab_was_down: false,
                last_auto_learn_zone: String::new(),
                last_auto_learn_at: None,
                auto_learn_count: 0,
            });
            let state_ptr = Box::into_raw(state);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
            if let Ok(mut list) = hwnds.lock() {
                list.push(hwnd as isize);
            }

            SetTimer(hwnd, 1, 60, None);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = Box::from_raw(state_ptr);
        }
    }

    unsafe extern "system" fn wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WinState;
        match msg {
            WM_TIMER_HUD => {
                if !ptr.is_null() {
                    on_timer(hwnd, &mut *ptr);
                }
                0
            }
            WM_LBUTTONDOWN => {
                if !ptr.is_null() {
                    let x = (lparam & 0xFFFF) as i16 as i32;
                    let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                    let state = &mut *ptr;
                    if let Some(act) = hit_test(&state.click_rects, x, y) {
                        handle_click(hwnd, state, act);
                        state.last_sig.clear();
                        on_timer(hwnd, state);
                        return 0;
                    }
                    ReleaseCapture();
                    SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as WPARAM, 0);
                }
                0
            }
            WM_RBUTTONDOWN => {
                if !ptr.is_null() {
                    let x = (lparam & 0xFFFF) as i16 as i32;
                    let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                    let state = &mut *ptr;
                    if state.kind == WidgetKind::Minimap {
                        let map_x = 12;
                        let map_y = 52;
                        let map_w = (state.w - 24).max(1);
                        let map_h = (state.h - 84).max(1);
                        if x >= map_x && x <= map_x + map_w && y >= map_y && y <= map_y + map_h {
                            let nx = ((x - map_x) as f32 / map_w as f32).clamp(0.1, 0.9);
                            let ny = ((y - map_y) as f32 / map_h as f32).clamp(0.1, 0.9);
                            if let Ok(mut s) = state.shared.lock() {
                                if s.minimap_zoom <= 1 {
                                    s.minimap_zoom = 2;
                                    s.minimap_pan = (nx, ny);
                                } else {
                                    // Mevcut zoom penceresi içindeki tıklamayı tam harita koordinatına çevir
                                    let z = if s.minimap_zoom == 2 { 1.5f32 } else { 2.2f32 };
                                    let half = 0.5 / z;
                                    let cx = s.minimap_pan.0.clamp(half, 1.0 - half);
                                    let cy = s.minimap_pan.1.clamp(half, 1.0 - half);
                                    let world_x = (cx - half + nx / z).clamp(0.1, 0.9);
                                    let world_y = (cy - half + ny / z).clamp(0.1, 0.9);
                                    s.minimap_pan = (world_x, world_y);
                                }
                            }
                            state.last_sig.clear();
                            on_timer(hwnd, state);
                            return 0;
                        }
                    }
                }
                0
            }
            WM_MOUSEWHEEL => {
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    if state.kind == WidgetKind::Minimap {
                        let delta = ((wparam >> 16) as u16) as i16;
                        if let Ok(mut s) = state.shared.lock() {
                            if delta > 0 {
                                s.minimap_zoom = (s.minimap_zoom + 1).min(3);
                            } else if delta < 0 {
                                s.minimap_zoom = s.minimap_zoom.saturating_sub(1);
                            }
                            if s.minimap_zoom <= 1 {
                                s.minimap_pan = (0.5, 0.5);
                            }
                        }
                        state.last_sig.clear();
                        on_timer(hwnd, state);
                        return 0;
                    }
                }
                0
            }
            WM_EXITSIZEMOVE => {
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                    if GetWindowRect(hwnd, &mut rc) != 0 {
                        if let Ok(mut s) = state.shared.lock() {
                            match state.kind {
                                WidgetKind::Campaign => s.campaign_pos = Some((rc.left, rc.top)),
                                WidgetKind::Minimap => s.minimap_pos = Some((rc.left, rc.top)),
                                WidgetKind::PobTrade => s.pob_pos = Some((rc.left, rc.top)),
                                WidgetKind::PriceCheck => {}
                            }
                        }
                    }
                }
                0
            }
            WM_ERASEBKGND => 1,
            WM_PAINT => 0,
            WM_CLOSE => {
                DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    fn hit_test(rects: &[ClickRect], x: i32, y: i32) -> Option<ClickAction> {
        rects
            .iter()
            .find(|r| x >= r.x1 && x <= r.x2 && y >= r.y1 && y <= r.y2)
            .map(|r| r.action)
    }

    unsafe fn handle_click(hwnd: HWND, state: &WinState, act: ClickAction) {
        let Ok(mut s) = state.shared.lock() else { return };
        let zones = campaign::CAMPAIGN_ZONES;
        let cur_idx = zones
            .iter()
            .position(|z| z.name.eq_ignore_ascii_case(&s.current_zone))
            .unwrap_or(0);
        match act {
            ClickAction::PrevZone => {
                let prev = if cur_idx == 0 { zones.len() - 1 } else { cur_idx - 1 };
                s.current_zone = zones[prev].name.to_string();
                s.layout_index = 0;
                s.manual_obj_offset = 0;
                s.selected_obj_override = None;
                s.est_player_pos = None;
            }
            ClickAction::NextZone => {
                let next = (cur_idx + 1) % zones.len();
                s.current_zone = zones[next].name.to_string();
                s.layout_index = 0;
                s.manual_obj_offset = 0;
                s.selected_obj_override = None;
                s.est_player_pos = None;
            }
            ClickAction::AdvanceObjective => {
                let len = campaign::find_zone(&s.current_zone)
                    .map(|z| z.objectives.len())
                    .unwrap_or(1);
                let cur = s.selected_obj_override.unwrap_or(s.manual_obj_offset);
                if cur + 1 < len {
                    s.manual_obj_offset = cur + 1;
                    s.selected_obj_override = Some(cur + 1);
                }
            }
            ClickAction::SelectObjective(idx) => {
                s.selected_obj_override = Some(idx);
                s.manual_obj_offset = idx;
            }
            ClickAction::RotateLayout => {
                s.layout_rotation = (s.layout_rotation + 1) % 4;
                s.user_overrode_orientation = true;
            }
            ClickAction::FlipLayout => {
                s.layout_flip_x = !s.layout_flip_x;
                s.user_overrode_orientation = true;
            }
            ClickAction::ZoomOutMinimap => {
                s.minimap_scale = s.minimap_scale.saturating_sub(1);
            }
            ClickAction::ZoomInMinimap => {
                s.minimap_scale = (s.minimap_scale + 1).min(2);
            }
            ClickAction::CycleHudZoom => {
                s.minimap_zoom = (s.minimap_zoom + 1) % 4;
                if s.minimap_zoom <= 1 {
                    s.minimap_pan = (0.5, 0.5);
                }
            }
            ClickAction::CycleCaptureMode => {
                s.minimap_capture_mode = (s.minimap_capture_mode + 1) % 3;
            }
            ClickAction::LearnMinimapLayout => {
                if let Some(area_id) = layout_assets::zone_to_area_id(&s.current_zone) {
                    let cap_mode = s.minimap_capture_mode;
                    ShowWindow(hwnd, SW_HIDE);
                    std::thread::sleep(std::time::Duration::from_millis(60));
                    let cap = crate::capture::capture_center_map_region();
                    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    let mut saved = cap
                        .ok()
                        .and_then(|img| layout_assets::learn_layout_from_capture(area_id, &s.current_zone, &img));
                    if saved.is_none() {
                        if let Ok(corner_img) = crate::capture::capture_corner_minimap_mode(cap_mode) {
                            saved = layout_assets::learn_layout_from_capture(area_id, &s.current_zone, &corner_img);
                        }
                    }
                    if let Some(saved_name) = saved {
                        s.active_layout_file = Some(saved_name.clone());
                        s.layout_confident = true;
                        s.layout_rotation = 0;
                        s.layout_flip_x = false;
                        s.user_overrode_orientation = true;
                        s.manual_layout_locked = true;
                        let msg = format!("Öğrenme tamamlandı: {saved_name}");
                        drop(s);
                        super::push_log(&state.shared, &msg);
                    } else {
                        drop(s);
                        super::push_log(&state.shared, "Öğrenme taslağa alındı (yeterli duvar çizgisi yok — haritayı biraz daha keşfedip tekrar dene)");
                    }
                }
            }
            ClickAction::ClosePrice => {
                s.price_visible = false;
            }
            ClickAction::OpenTradeUrl => {
                if let Some(res) = &s.price_result {
                    let _ = trade::open_url(&res.trade_url);
                }
            }
            ClickAction::ToggleCollapseMods => {
                s.price_mods_collapsed = !s.price_mods_collapsed;
            }
            ClickAction::SelectAllMods => {
                for f in &mut s.price_filters {
                    f.enabled = true;
                }
                spawn_requery(state.shared.clone(), &mut s);
            }
            ClickAction::ClearAllMods => {
                for f in &mut s.price_filters {
                    f.enabled = false;
                }
                spawn_requery(state.shared.clone(), &mut s);
            }
            ClickAction::ToggleMod(idx) => {
                if let Some(f) = s.price_filters.get_mut(idx) {
                    f.enabled = !f.enabled;
                    if f.stat_id.is_some() {
                        spawn_requery(state.shared.clone(), &mut s);
                    }
                }
            }
            ClickAction::DecModMin(idx) => {
                if let Some(f) = s.price_filters.get_mut(idx) {
                    if let Some(v) = f.min_val.as_mut() {
                        *v = (*v - f.step).max(0.0);
                        f.enabled = true;
                        spawn_requery(state.shared.clone(), &mut s);
                    }
                }
            }
            ClickAction::IncModMin(idx) => {
                if let Some(f) = s.price_filters.get_mut(idx) {
                    if let Some(v) = f.min_val.as_mut() {
                        *v += f.step;
                        f.enabled = true;
                        spawn_requery(state.shared.clone(), &mut s);
                    }
                }
            }
            ClickAction::ClosePob => {
                s.pob_visible = false;
            }
            ClickAction::PrevPobVariant => {
                if !s.pob_variants.is_empty() {
                    s.pob_variant_idx = if s.pob_variant_idx == 0 {
                        s.pob_variants.len() - 1
                    } else {
                        s.pob_variant_idx - 1
                    };
                    s.pob_scroll = 0;
                }
            }
            ClickAction::NextPobVariant => {
                if !s.pob_variants.is_empty() {
                    s.pob_variant_idx = (s.pob_variant_idx + 1) % s.pob_variants.len();
                    s.pob_scroll = 0;
                }
            }
            ClickAction::TogglePobMin80 => {
                s.pob_min_80 = !s.pob_min_80;
            }
            ClickAction::ScrollPobUp => {
                s.pob_scroll = s.pob_scroll.saturating_sub(2);
            }
            ClickAction::ScrollPobDown => {
                s.pob_scroll = s.pob_scroll.saturating_add(2);
            }
            ClickAction::OpenPobItemTrade(item_idx) => {
                if let Some((_, items)) = s.pob_variants.get(s.pob_variant_idx) {
                    if let Some((_, _, url, url80)) = items.get(item_idx) {
                        let target = if s.pob_min_80 { url80 } else { url };
                        let _ = trade::open_url(target);
                    }
                }
            }
            ClickAction::PasteAndAnalyzePob => {
                let league = if s.active_league.trim().is_empty() {
                    "Standard".to_string()
                } else {
                    s.active_league.clone()
                };
                s.pob_loading = true;
                s.pob_error = None;
                let shared_c = state.shared.clone();
                std::thread::spawn(move || {
                    let clip = price_check::read_clipboard_text().unwrap_or_default();
                    let trimmed = clip.trim().to_string();
                    if trimmed.is_empty() {
                        if let Ok(mut hs) = shared_c.lock() {
                            hs.pob_loading = false;
                            hs.pob_error = Some("Pano boş — önce pobb.in linki veya PoB kodu kopyala.".to_string());
                        }
                        return;
                    }
                    let res = crate::pob::analyze_pob(&trimmed, &league);
                    if let Ok(mut hs) = shared_c.lock() {
                        hs.pob_loading = false;
                        match res {
                            Ok(data) => {
                                hs.pob_summary = data.summary();
                                hs.pob_variants = data
                                    .variants
                                    .into_iter()
                                    .map(|v| {
                                        let items = v
                                            .items
                                            .into_iter()
                                            .map(|it| (it.slot, it.name, it.trade_url, it.trade_url_min80))
                                            .collect();
                                        (v.name, items)
                                    })
                                    .collect();
                                hs.pob_variant_idx = 0;
                                hs.pob_scroll = 0;
                                hs.pob_error = None;
                                let sum = hs.pob_summary.clone();
                                drop(hs);
                                super::push_log(&shared_c, &format!("F10 PoB analiz edildi: {sum}"));
                            }
                            Err(e) => {
                                hs.pob_error = Some(format!("{e:#}"));
                            }
                        }
                    }
                });
            }
        }
    }

    fn spawn_requery(shared: SharedHud, s: &mut super::HudState) {
        let Some(item) = s.price_item.clone() else { return };
        let filters = s.price_filters.clone();
        let league = s.active_league.clone();
        s.price_loading = true;
        s.price_error = None;
        s.price_opened_at = Some(std::time::Instant::now());
        std::thread::spawn(move || {
            let res = price_check::query_with_filters(&item, &filters, &league)
                .map_err(|e| format!("{e:#}"));
            if let Ok(mut st) = shared.lock() {
                st.price_loading = false;
                match res {
                    Ok(r) => {
                        st.price_result = Some(r);
                        st.price_error = None;
                    }
                    Err(e) => {
                        st.price_error = Some(e);
                    }
                }
            }
        });
    }

    unsafe fn on_timer(hwnd: HWND, state: &mut WinState) {
        // PriceCheck widget'ı açıkken Esc veya fare uzaklaşmasıyla otomatik gizle
        if state.kind == WidgetKind::PriceCheck && state.visible_now {
            let esc = (GetAsyncKeyState(VK_ESCAPE) & (0x8000u16 as i16)) != 0;
            let mut should_hide = esc;
            if !should_hide {
                if let Ok(s) = state.shared.lock() {
                    if let Some(opened) = s.price_opened_at {
                        if opened.elapsed().as_millis() > 600 {
                            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                            GetWindowRect(hwnd, &mut rc);
                            let (cx, cy) = cursor_pos();
                            let pad = 160;
                            if cx < rc.left - pad
                                || cx > rc.right + pad
                                || cy < rc.top - pad
                                || cy > rc.bottom + pad
                            {
                                should_hide = true;
                            }
                        }
                    }
                }
            }
            if should_hide {
                if let Ok(mut s) = state.shared.lock() {
                    s.price_visible = false;
                }
            }
        }

        // Tek veya hiç şablonu olmayan haritalarda PoE 2 içinde Tab haritası açıldığında (arka planda, bloklamadan) oto-öğren
        if state.kind == WidgetKind::Minimap {
            let tab_down = (GetAsyncKeyState(VK_TAB) & (0x8000u16 as i16)) != 0;
            let tab_edge = tab_down && !state.tab_was_down;
            state.tab_was_down = tab_down;

            if tab_edge {
                let fg = GetForegroundWindow();
                let mut title_buf = [0u16; 128];
                let len = GetWindowTextW(fg, title_buf.as_mut_ptr(), title_buf.len() as i32);
                let title = String::from_utf16_lossy(&title_buf[..len.max(0) as usize]).to_lowercase();
                if title.contains("path of exile") {
                    let (mm_vis, cur_z) = state
                        .shared
                        .lock()
                        .ok()
                        .map(|s| (s.minimap_visible, s.current_zone.clone()))
                        .unwrap_or((false, String::new()));
                    if state.last_auto_learn_zone != cur_z {
                        state.last_auto_learn_zone = cur_z.clone();
                        state.auto_learn_count = 0;
                        state.last_auto_learn_at = None;
                    }
                    let ready_cd = state
                        .last_auto_learn_at
                        .map(|t| t.elapsed().as_secs() >= 15)
                        .unwrap_or(true);
                    static LEARN_BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                    if mm_vis
                        && ready_cd
                        && state.auto_learn_count < 5
                        && !campaign::is_town_zone(&cur_z)
                        && !LEARN_BUSY.swap(true, std::sync::atomic::Ordering::AcqRel)
                    {
                        let fallback_area;
                        let area_id_opt = layout_assets::zone_to_area_id(&cur_z);
                        let (area_s, needs_learn) = if let Some(area_id) = area_id_opt {
                            let nl = layout_assets::exile_ui_template_count(area_id) <= 1
                                || layout_assets::get_area_layout_files(area_id)
                                    .iter()
                                    .filter(|f| !f.starts_with("custom/"))
                                    .filter_map(|f| layout_assets::load_layout_image(f))
                                    .all(|img| !layout_assets::is_template_detailed_map(&img));
                            (area_id.to_string(), nl)
                        } else {
                            fallback_area = cur_z
                                .chars()
                                .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
                                .collect::<String>();
                            (fallback_area, !cur_z.trim().is_empty())
                        };
                        if needs_learn {
                            if state.auto_learn_count == 0 {
                                let en = state.shared.lock().map(|s| s.lang_en).unwrap_or(false);
                                super::push_log(
                                    &state.shared,
                                    if en {
                                        "No suitable minimap for this map — learning mode active"
                                    } else {
                                        "Bu map için uygun minimap hazırlanamıyor — öğrenme modu aktif"
                                    },
                                );
                            }
                            state.auto_learn_count += 1;
                            state.last_auto_learn_at = Some(std::time::Instant::now());
                            let shared_c = state.shared.clone();
                            let hwnd_val = hwnd as isize;
                            std::thread::spawn(move || {
                                std::thread::sleep(std::time::Duration::from_millis(180));
                                unsafe { ShowWindow(hwnd_val as HWND, SW_HIDE) };
                                std::thread::sleep(std::time::Duration::from_millis(50));
                                let cap = crate::capture::capture_center_map_region();
                                unsafe { ShowWindow(hwnd_val as HWND, SW_SHOWNOACTIVATE) };
                                if let Ok(center_img) = cap {
                                    if let Some(saved_name) = layout_assets::learn_layout_from_capture(&area_s, &cur_z, &center_img) {
                                        if let Ok(mut s) = shared_c.lock() {
                                            s.active_layout_file = Some(saved_name.clone());
                                            s.layout_confident = true;
                                            s.layout_rotation = 0;
                                            s.layout_flip_x = false;
                                            s.user_overrode_orientation = true;
                                        }
                                        super::push_log(&shared_c, &format!("Oto-öğrenme kaydedildi: {saved_name}"));
                                    }
                                }
                                LEARN_BUSY.store(false, std::sync::atomic::Ordering::Release);
                            });
                        } else {
                            LEARN_BUSY.store(false, std::sync::atomic::Ordering::Release);
                        }
                    }
                }
            }
        }

        // Minimap üzerinde fare gezinmesini izle (kapı/ikon etiketleri ve ipucu için)
        if state.kind == WidgetKind::Minimap && state.visible_now {
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            GetWindowRect(hwnd, &mut rc);
            let (cx, cy) = cursor_pos();
            if cx >= rc.left && cx <= rc.right && cy >= rc.top && cy <= rc.bottom {
                state.hover_pos = Some((cx - rc.left, cy - rc.top));
            } else {
                state.hover_pos = None;
            }
        } else {
            state.hover_pos = None;
        }

        let snap = {
            let Ok(s) = state.shared.lock() else { return };
            s.clone()
        };

        // Minimap dinamik boyutlandırma (- / +)
        if state.kind == WidgetKind::Minimap {
            let (want_w, want_h) = match snap.minimap_scale {
                0 => (290, 352),
                2 => (450, 512),
                _ => (370, 432),
            };
            if (want_w, want_h) != (state.w, state.h) {
                state.w = want_w;
                state.h = want_h;
                state.last_sig.clear();
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    want_w,
                    want_h,
                    SWP_NOMOVE | SWP_NOACTIVATE,
                );
            }
        }

        // PriceCheck imleç yanına konumlandırma
        if state.kind == WidgetKind::PriceCheck && snap.price_visible {
            if snap.price_anchor != state.last_anchor {
                state.last_anchor = snap.price_anchor;
                if let Some((ax, ay)) = snap.price_anchor {
                    let (sx, sy, sw, sh) = crate::capture::screen_rect();
                    let nx = (ax + 24).clamp(sx + 8, (sx + sw - state.w - 8).max(sx + 8));
                    let ny = (ay - 20).clamp(sy + 8, (sy + sh - state.h - 8).max(sy + 8));
                    SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        nx,
                        ny,
                        state.w,
                        state.h,
                        SWP_NOACTIVATE,
                    );
                }
            }
        }

        let want_vis = match state.kind {
            WidgetKind::Campaign => snap.campaign_visible || snap.edit_mode,
            WidgetKind::Minimap => {
                snap.edit_mode
                    || (snap.minimap_visible
                        && !campaign::is_town_zone(&snap.current_zone)
                        && (snap.layout_confident
                            || (snap.active_layout_file.is_none()
                                && campaign::find_zone(&snap.current_zone).is_none())))
            }
            WidgetKind::PriceCheck => snap.price_visible,
            WidgetKind::PobTrade => snap.pob_visible,
        };
        if want_vis != state.visible_now {
            state.visible_now = want_vis;
            ShowWindow(hwnd, if want_vis { SW_SHOWNOACTIVATE } else { SW_HIDE });
            if want_vis {
                state.last_sig.clear();
            }
        }
        if !want_vis {
            return;
        }

        let sig = match state.kind {
            WidgetKind::Campaign => format!(
                "C|{}|{}|{}|{:?}|{}",
                snap.current_zone,
                snap.active_quest_text,
                snap.manual_obj_offset,
                snap.selected_obj_override,
                snap.edit_mode
            ),
            WidgetKind::Minimap => {
                let hover_bucket = state.hover_pos.map(|(x, y)| (x / 10, y / 10));
                let score_bucket = (snap.layout_score * 20.0).round() as i32;
                let pan_bucket = ((snap.minimap_pan.0 * 50.0) as i32, (snap.minimap_pan.1 * 50.0) as i32);
                format!(
                    "M|{}|{}|{:?}|{}|{}|{}|{}|{}|{}|{}|{:?}|{}|{}|{:?}",
                    snap.current_zone,
                    snap.layout_index,
                    snap.active_layout_file,
                    snap.layout_confident,
                    snap.manual_layout_locked,
                    score_bucket,
                    snap.layout_rotation,
                    snap.layout_flip_x,
                    snap.minimap_scale,
                    snap.minimap_zoom,
                    pan_bucket,
                    snap.minimap_capture_mode,
                    snap.edit_mode,
                    hover_bucket
                )
            }
            WidgetKind::PriceCheck => format!(
                "P|{}|{}|{:?}|{}|{}|{}",
                snap.price_loading,
                snap.price_error.as_deref().unwrap_or(""),
                snap.price_result
                    .as_ref()
                    .map(|r| (&r.item_name, r.total, r.listings.len())),
                snap.active_league,
                snap.price_mods_collapsed,
                snap.price_filters
                    .iter()
                    .map(|f| format!("{}:{:?}", f.enabled, f.min_val))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            WidgetKind::PobTrade => format!(
                "B|{}|{:?}|{}|{}|{}|{}|{}",
                snap.pob_loading,
                snap.pob_error,
                snap.pob_summary,
                snap.pob_variant_idx,
                snap.pob_min_80,
                snap.pob_scroll,
                snap.pob_variants.len()
            ),
        };
        if sig == state.last_sig {
            return;
        }
        state.last_sig = sig;
        render_widget(hwnd, state, &snap);
    }

    unsafe fn render_widget(hwnd: HWND, state: &mut WinState, snap: &super::HudState) {
        let (w, h) = (state.w, state.h);
        let screen_dc = GetDC(std::ptr::null_mut());
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_null() {
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            return;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbReserved: 0,
            }; 1],
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if bmp.is_null() || bits.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            return;
        }
        let old_bmp = SelectObject(mem_dc, bmp as HGDIOBJ);
        let buf = std::slice::from_raw_parts_mut(bits as *mut u8, (w as usize) * (h as usize) * 4);
        buf.fill(0);

        state.click_rects.clear();
        let mut has_dark_card = false;

        match state.kind {
            WidgetKind::Campaign => draw_campaign(mem_dc, w, h, snap, &mut state.click_rects),
            WidgetKind::Minimap => draw_minimap(mem_dc, w, h, snap, state.hover_pos, &mut state.click_rects),
            WidgetKind::PriceCheck => {
                has_dark_card = true;
                draw_price_check(mem_dc, w, h, snap, &mut state.click_rects);
            }
            WidgetKind::PobTrade => {
                has_dark_card = true;
                draw_pob_trade(mem_dc, w, h, snap, &mut state.click_rects);
            }
        }

        for px in buf.chunks_exact_mut(4) {
            let (b, g, r) = (px[0], px[1], px[2]);
            if r == 0 && g == 0 && b == 0 {
                px[3] = 0;
            } else if r == 26 && g == 26 && b == 32 {
                // Harita poligon zemini (yarı şeffaf koyu gri)
                let af = 175.0 / 255.0;
                px[0] = (b as f32 * af) as u8;
                px[1] = (g as f32 * af) as u8;
                px[2] = (r as f32 * af) as u8;
                px[3] = 175;
            } else if has_dark_card && r == 24 && g == 30 && b == 42 {
                let af = 238.0 / 255.0;
                px[0] = (b as f32 * af) as u8;
                px[1] = (g as f32 * af) as u8;
                px[2] = (r as f32 * af) as u8;
                px[3] = 238;
            } else if r <= 12 && g <= 12 && b <= 16 {
                let af = 220.0 / 255.0;
                px[0] = (b as f32 * af) as u8;
                px[1] = (g as f32 * af) as u8;
                px[2] = (r as f32 * af) as u8;
                px[3] = 220;
            } else {
                px[3] = 255;
            }
        }

        if state.kind == WidgetKind::Minimap && (snap.layout_confident || snap.edit_mode) {
            blit_real_layout_jpg(buf, w, h, snap);
        }

        if snap.edit_mode && matches!(state.kind, WidgetKind::Campaign | WidgetKind::Minimap) {
            let wu = w as usize;
            let hu = h as usize;
            for x in 0..wu {
                for y in [0usize, 1, hu.saturating_sub(2), hu.saturating_sub(1)] {
                    let i = (y * wu + x) * 4;
                    if i + 3 < buf.len() {
                        buf[i] = 110;
                        buf[i + 1] = 195;
                        buf[i + 2] = 245;
                        buf[i + 3] = 255;
                    }
                }
            }
            for y in 0..hu {
                for x in [0usize, 1, wu.saturating_sub(2), wu.saturating_sub(1)] {
                    let i = (y * wu + x) * 4;
                    if i + 3 < buf.len() {
                        buf[i] = 110;
                        buf[i + 1] = 195;
                        buf[i + 2] = 245;
                        buf[i + 3] = 255;
                    }
                }
            }
        }

        let mut win_rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        GetWindowRect(hwnd, &mut win_rc);
        let mut dst_pos = POINT {
            x: win_rc.left,
            y: win_rc.top,
        };
        let mut src_pos = POINT { x: 0, y: 0 };
        let size = SIZE { cx: w, cy: h };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(
            hwnd,
            std::ptr::null_mut(),
            &mut dst_pos,
            &size,
            mem_dc,
            &mut src_pos,
            0,
            &blend,
            ULW_ALPHA,
        );

        SelectObject(mem_dc, old_bmp);
        DeleteObject(bmp as HGDIOBJ);
        DeleteDC(mem_dc);
        ReleaseDC(std::ptr::null_mut(), screen_dc);
    }

    fn blit_real_layout_jpg(buf: &mut [u8], w: i32, h: i32, snap: &super::HudState) {
        let Some(ref fname) = snap.active_layout_file else {
            return;
        };
        let Some(img) = layout_assets::load_transformed_layout_image(
            fname,
            snap.layout_rotation,
            snap.layout_flip_x,
        ) else {
            return;
        };
        let map_x = 13usize;
        let map_y = 53usize;
        let dst_w = (w - 26).max(16) as u32;
        let dst_h = (h - 86).max(16) as u32;
        let zoom_f = match snap.minimap_zoom {
            0 => 0.75f32,
            2 => 1.5f32,
            3 => 2.2f32,
            _ => 1.0f32,
        };
        let (resized, off_x, off_y) = if zoom_f < 0.99 {
            // Uzaklaştırma (0.75x): şablonu küçültüp ortala, çevresini yarı saydam koyu zeminle doldur
            let sw = ((dst_w as f32 * zoom_f).round() as u32).max(16);
            let sh = ((dst_h as f32 * zoom_f).round() as u32).max(16);
            let ox = ((dst_w - sw) / 2) as usize;
            let oy = ((dst_h - sh) / 2) as usize;
            (
                image::imageops::resize(img.as_ref(), sw, sh, image::imageops::FilterType::CatmullRom),
                ox,
                oy,
            )
        } else if zoom_f > 1.01 {
            let (sw, sh) = (img.width().max(16), img.height().max(16));
            let cw = ((sw as f32 / zoom_f).round() as u32).clamp(16, sw);
            let ch = ((sh as f32 / zoom_f).round() as u32).clamp(16, sh);
            let half = 0.5 / zoom_f;
            let cx = snap.minimap_pan.0.clamp(half, 1.0 - half);
            let cy = snap.minimap_pan.1.clamp(half, 1.0 - half);
            let crop_x = ((cx * sw as f32) - cw as f32 * 0.5).round().clamp(0.0, (sw - cw) as f32) as u32;
            let crop_y = ((cy * sh as f32) - ch as f32 * 0.5).round().clamp(0.0, (sh - ch) as f32) as u32;
            let cropped = image::imageops::crop_imm(img.as_ref(), crop_x, crop_y, cw, ch).to_image();
            (
                image::imageops::resize(&cropped, dst_w, dst_h, image::imageops::FilterType::CatmullRom),
                0,
                0,
            )
        } else {
            (
                image::imageops::resize(img.as_ref(), dst_w, dst_h, image::imageops::FilterType::CatmullRom),
                0,
                0,
            )
        };
        let bg_alpha: u8 = 165;
        let bg_b = ((20u16 * bg_alpha as u16) / 255) as u8;
        let bg_g = ((14u16 * bg_alpha as u16) / 255) as u8;
        let bg_r = ((10u16 * bg_alpha as u16) / 255) as u8;
        let wu = w as usize;
        if off_x > 0 || off_y > 0 {
            for dy in map_y..(map_y + dst_h as usize).min(h as usize) {
                for dx in map_x..(map_x + dst_w as usize).min(wu) {
                    let i = (dy * wu + dx) * 4;
                    if buf[i + 3] == 0 {
                        buf[i] = bg_b;
                        buf[i + 1] = bg_g;
                        buf[i + 2] = bg_r;
                        buf[i + 3] = bg_alpha;
                    }
                }
            }
        }
        for (px_x, px_y, px) in resized.enumerate_pixels() {
            let dx = map_x + off_x + px_x as usize;
            let dy = map_y + off_y + px_y as usize;
            if dx >= wu || dy >= h as usize {
                continue;
            }
            let i = (dy * wu + dx) * 4;
            // Üstüne çizilmiş WP / ikon / pusula piksellerini ezme
            if off_x == 0 && off_y == 0 && buf[i + 3] != 0 {
                continue;
            }
            let [r, g, b] = px.0;
            if r < 24 && g < 24 && b < 24 {
                buf[i] = bg_b;
                buf[i + 1] = bg_g;
                buf[i + 2] = bg_r;
                buf[i + 3] = bg_alpha;
            } else {
                // Duvar çizgileri ve ikonlarda kontrast/parlaklık güçlendirme
                let boost = |c: u8| -> u8 { ((c as f32 * 1.35).min(255.0)) as u8 };
                buf[i] = boost(b);
                buf[i + 1] = boost(g);
                buf[i + 2] = boost(r);
                buf[i + 3] = 255;
            }
        }
    }

    unsafe fn make_font(height: i32, bold: bool) -> HFONT {
        CreateFontW(
            height,
            0,
            0,
            0,
            if bold { 700 } else { 400 },
            0,
            0,
            0,
            1,
            0,
            0,
            0,
            0,
            "Segoe UI"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect::<Vec<u16>>()
                .as_ptr(),
        )
    }

    unsafe fn draw_shadow_text(
        dc: HDC,
        text: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: COLORREF,
        flags: u32,
    ) {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        SetBkMode(dc, 1);
        SetTextColor(dc, rgb(10, 10, 14));
        let mut sr = RECT {
            left: x + 1,
            top: y + 1,
            right: x + w + 1,
            bottom: y + h + 1,
        };
        DrawTextW(dc, wide.as_ptr(), -1, &mut sr, flags);

        SetTextColor(dc, color);
        let mut mr = RECT {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        DrawTextW(dc, wide.as_ptr(), -1, &mut mr, flags);
    }

    unsafe fn draw_campaign(
        dc: HDC,
        w: i32,
        _h: i32,
        snap: &super::HudState,
        clicks: &mut Vec<ClickRect>,
    ) {
        let f_title = make_font(-17, true);
        let f_small = make_font(-13, false);
        let f_body = make_font(-14, false);
        let old_f = SelectObject(dc, f_title as HGDIOBJ);

        let en = snap.lang_en;
        let zone_opt = campaign::find_zone(&snap.current_zone);
        let header = match zone_opt {
            Some(z) => format!("ACT {} · {} (LV. {})", z.act, z.name, z.level),
            None => format!("{} ({})", snap.current_zone, if en { "Zone" } else { "Bölge" }),
        };
        draw_shadow_text(dc, &header, 8, 4, w - 70, 24, rgb(245, 232, 200), DT_LEFT | DT_SINGLELINE);

        draw_shadow_text(dc, "<", w - 54, 4, 22, 22, rgb(226, 192, 125), DT_CENTER | DT_SINGLELINE);
        clicks.push(ClickRect { x1: w - 54, y1: 2, x2: w - 32, y2: 26, action: ClickAction::PrevZone });
        draw_shadow_text(dc, ">", w - 28, 4, 22, 22, rgb(226, 192, 125), DT_CENTER | DT_SINGLELINE);
        clicks.push(ClickRect { x1: w - 28, y1: 2, x2: w - 6, y2: 26, action: ClickAction::NextZone });

        if let Some(z) = zone_opt {
            // Speedrun rota zinciri
            SelectObject(dc, f_small as HGDIOBJ);
            let route_str = z.speedrun_route.join("  ►  ");
            draw_shadow_text(
                dc,
                &route_str,
                8,
                28,
                w - 16,
                20,
                rgb(120, 225, 145),
                DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS,
            );

            // Bir görev bitmeden diğeri görünmez: sadece aktif sıradaki tek görevi göster
            let total_steps = z.objectives.len();
            if total_steps > 0 {
                let ocr_idx = campaign::active_objective_index(z, &snap.active_quest_text);
                let active_idx = snap
                    .selected_obj_override
                    .unwrap_or_else(|| ocr_idx.max(snap.manual_obj_offset))
                    .min(total_steps - 1);
                let obj = &z.objectives[active_idx];

                SelectObject(dc, f_body as HGDIOBJ);
                let y = 54;
                draw_shadow_text(
                    dc,
                    &format!("{} {}/{}:", if en { "Step" } else { "Adım" }, active_idx + 1, total_steps),
                    8,
                    y,
                    68,
                    22,
                    rgb(80, 235, 255),
                    DT_LEFT | DT_SINGLELINE,
                );
                draw_shadow_text(
                    dc,
                    obj.text,
                    78,
                    y,
                    245,
                    22,
                    rgb(245, 245, 245),
                    DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
                if let Some(rew) = obj.reward {
                    draw_shadow_text(
                        dc,
                        rew,
                        326,
                        y,
                        w - 368,
                        22,
                        rgb(125, 235, 145),
                        DT_RIGHT | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                }
                if active_idx + 1 < total_steps {
                    draw_shadow_text(
                        dc,
                        "✓",
                        w - 34,
                        y,
                        24,
                        22,
                        rgb(125, 235, 145),
                        DT_CENTER | DT_SINGLELINE,
                    );
                    clicks.push(ClickRect {
                        x1: w - 36,
                        y1: y - 2,
                        x2: w - 8,
                        y2: y + 24,
                        action: ClickAction::AdvanceObjective,
                    });
                }

                // Tıklanabilir görev takip butonları ([1: ...] [2: ...] [3: ...])
                SelectObject(dc, f_small as HGDIOBJ);
                let btn_y = 84;
                let max_btns = total_steps.min(4);
                let btn_w = ((w - 16) / max_btns as i32).max(80);
                for (bi, bobj) in z.objectives.iter().take(max_btns).enumerate() {
                    let bx = 8 + bi as i32 * btn_w;
                    let is_act = bi == active_idx;
                    let col = if is_act {
                        rgb(245, 210, 110)
                    } else {
                        rgb(165, 178, 198)
                    };
                    let short = bobj
                        .text
                        .split("->")
                        .last()
                        .unwrap_or(bobj.text)
                        .trim();
                    let label = if is_act {
                        format!("▶ {}: {}", bi + 1, short)
                    } else {
                        format!("[{}: {}]", bi + 1, short)
                    };
                    draw_shadow_text(
                        dc,
                        &label,
                        bx,
                        btn_y,
                        btn_w - 4,
                        20,
                        col,
                        DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                    clicks.push(ClickRect {
                        x1: bx,
                        y1: btn_y,
                        x2: bx + btn_w - 4,
                        y2: btn_y + 22,
                        action: ClickAction::SelectObjective(bi),
                    });
                }
            }
        } else {
            SelectObject(dc, f_body as HGDIOBJ);
            draw_shadow_text(
                dc,
                "Speedrun listesinde yok — < / > ile bölge seçebilirsin.",
                8,
                36,
                w - 16,
                22,
                rgb(190, 190, 190),
                DT_LEFT | DT_SINGLELINE,
            );
        }

        SelectObject(dc, old_f);
        DeleteObject(f_title as HGDIOBJ);
        DeleteObject(f_small as HGDIOBJ);
        DeleteObject(f_body as HGDIOBJ);
    }

    unsafe fn draw_minimap(
        dc: HDC,
        w: i32,
        h: i32,
        snap: &super::HudState,
        hover_pos: Option<(i32, i32)>,
        clicks: &mut Vec<ClickRect>,
    ) {
        let f_head = make_font(-15, true);
        let f_lbl = make_font(-12, false);
        let f_tiny = make_font(-11, true);
        let old_f = SelectObject(dc, f_head as HGDIOBJ);

        let zone_opt = campaign::find_zone(&snap.current_zone);
        let title = match zone_opt {
            Some(z) => format!("{}  (ACT {} · LV.{})", z.name, z.act, z.level),
            None => snap.current_zone.clone(),
        };
        draw_shadow_text(dc, &title, 8, 4, w - 16, 20, rgb(240, 225, 185), DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS);

        let count = zone_opt.map(|z| z.layouts.len().max(1)).unwrap_or(1);
        let idx = snap.layout_index % count;

        // Üst araç çubuğu: Oto ✓ + ↻ + ⇄ + Zoom + Yakalama + [Öğr] + - / +
        let en = snap.lang_en;
        let tb_y = 26;
        if snap.layout_confident {
            let ok_lbl = if snap.manual_layout_locked {
                if en { "Manual ✓".to_string() } else { "Manuel ✓".to_string() }
            } else if snap.layout_score > 0.01 {
                format!("{} ✓ (%{} )", if en { "Auto" } else { "Oto" }, (snap.layout_score * 100.0).round() as i32).replace(" )", ")")
            } else if en {
                "Auto ✓".to_string()
            } else {
                "Oto ✓".to_string()
            };
            let ok_col = if snap.manual_layout_locked {
                rgb(245, 210, 110)
            } else {
                rgb(120, 225, 145)
            };
            draw_shadow_text(dc, &ok_lbl, 8, tb_y, 84, 20, ok_col, DT_LEFT | DT_SINGLELINE);
        } else {
            draw_shadow_text(dc, if en { "Scan..." } else { "Analiz..." }, 8, tb_y, 84, 20, rgb(235, 200, 95), DT_LEFT | DT_SINGLELINE);
        }

        draw_shadow_text(dc, "↻", 94, tb_y, 18, 20, rgb(180, 210, 255), DT_CENTER | DT_SINGLELINE);
        clicks.push(ClickRect { x1: 94, y1: tb_y, x2: 112, y2: tb_y + 20, action: ClickAction::RotateLayout });

        draw_shadow_text(dc, "⇄", 114, tb_y, 18, 20, rgb(180, 210, 255), DT_CENTER | DT_SINGLELINE);
        clicks.push(ClickRect { x1: 114, y1: tb_y, x2: 132, y2: tb_y + 20, action: ClickAction::FlipLayout });

        let zoom_lbl = match snap.minimap_zoom {
            0 => "0.75x",
            2 => "1.5x",
            3 => "2.2x",
            _ => "1x",
        };
        draw_shadow_text(dc, zoom_lbl, 134, tb_y, 34, 20, rgb(255, 215, 130), DT_CENTER | DT_SINGLELINE);
        clicks.push(ClickRect { x1: 134, y1: tb_y, x2: 168, y2: tb_y + 20, action: ClickAction::CycleHudZoom });

        let cap_lbl = match snap.minimap_capture_mode {
            0 => if en { "C:T" } else { "Y:D" },
            2 => if en { "C:W" } else { "Y:G" },
            _ => if en { "C:N" } else { "Y:N" },
        };
        draw_shadow_text(dc, cap_lbl, 170, tb_y, 28, 20, rgb(155, 235, 195), DT_CENTER | DT_SINGLELINE);
        clicks.push(ClickRect { x1: 170, y1: tb_y, x2: 198, y2: tb_y + 20, action: ClickAction::CycleCaptureMode });

        draw_shadow_text(dc, if en { "[Lrn]" } else { "[Öğr]" }, w - 90, tb_y, 40, 20, rgb(135, 225, 245), DT_CENTER | DT_SINGLELINE);
        clicks.push(ClickRect { x1: w - 90, y1: tb_y, x2: w - 50, y2: tb_y + 20, action: ClickAction::LearnMinimapLayout });

        draw_shadow_text(dc, "-", w - 48, tb_y, 20, 20, rgb(226, 192, 125), DT_CENTER | DT_SINGLELINE);
        clicks.push(ClickRect { x1: w - 48, y1: tb_y, x2: w - 28, y2: tb_y + 20, action: ClickAction::ZoomOutMinimap });

        draw_shadow_text(dc, "+", w - 26, tb_y, 20, 20, rgb(226, 192, 125), DT_CENTER | DT_SINGLELINE);
        clicks.push(ClickRect { x1: w - 26, y1: tb_y, x2: w - 6, y2: tb_y + 20, action: ClickAction::ZoomInMinimap });

        let map_x = 12;
        let map_y = 52;
        let map_w = w - 24;
        let map_h = h - 84;

        // İnce turuncu çerçeve
        let frame_pen = CreatePen(0, 1, rgb(210, 115, 35));
        let op_f = SelectObject(dc, frame_pen as HGDIOBJ);
        MoveToEx(dc, map_x, map_y, std::ptr::null_mut());
        LineTo(dc, map_x + map_w, map_y);
        LineTo(dc, map_x + map_w, map_y + map_h);
        LineTo(dc, map_x, map_y + map_h);
        LineTo(dc, map_x, map_y);
        SelectObject(dc, op_f);
        DeleteObject(frame_pen as HGDIOBJ);

        let mut hovered_tooltip: Option<String> = None;
        let mut guide_dir: Option<(f32, f32, String)> = None;

        if !snap.layout_confident {
            SelectObject(dc, f_lbl as HGDIOBJ);
            draw_shadow_text(
                dc,
                "Doğru layout analiz ediliyor...\nEmin olunca harita ve yön oku açılacak.",
                map_x + 8,
                map_y + map_h / 2 - 18,
                map_w - 16,
                40,
                rgb(226, 192, 125),
                DT_CENTER | DT_WORDBREAK,
            );
        } else if let Some(z) = zone_opt {
            let layout = &z.layouts[idx];
            let zoom_f = match snap.minimap_zoom {
                0 => 0.75f32,
                2 => 1.5f32,
                3 => 2.2f32,
                _ => 1.0f32,
            };
            let to_px = |nx: f32, ny: f32| -> POINT {
                let (mut tx, mut ty) = transform_pt(nx, ny, snap.layout_rotation, snap.layout_flip_x);
                if zoom_f < 0.99 {
                    tx = 0.5 + (tx - 0.5) * zoom_f;
                    ty = 0.5 + (ty - 0.5) * zoom_f;
                } else if zoom_f > 1.01 {
                    let half = 0.5 / zoom_f;
                    let cx = snap.minimap_pan.0.clamp(half, 1.0 - half);
                    let cy = snap.minimap_pan.1.clamp(half, 1.0 - half);
                    tx = (tx - (cx - half)) * zoom_f;
                    ty = (ty - (cy - half)) * zoom_f;
                }
                POINT {
                    x: map_x + (tx.clamp(0.0, 1.0) * map_w as f32).round() as i32,
                    y: map_y + (ty.clamp(0.0, 1.0) * map_h as f32).round() as i32,
                }
            };

            let node_dir = campaign::compute_guide_direction_from_pos(
                z,
                idx,
                &snap.active_quest_text,
                snap.manual_obj_offset,
                snap.selected_obj_override,
                snap.layout_rotation,
                snap.layout_flip_x,
                snap.est_player_pos,
            );
            guide_dir = if node_dir.is_some() {
                node_dir
            } else {
                let tmpl_dir = snap
                    .active_layout_file
                    .as_deref()
                    .and_then(layout_assets::load_layout_image)
                    .and_then(|img| {
                        layout_assets::compute_template_compass_dir(
                            &img,
                            snap.layout_rotation,
                            snap.layout_flip_x,
                        )
                    });
                tmpl_dir.map(|(dx, dy)| {
                    let ai = snap
                        .selected_obj_override
                        .unwrap_or_else(|| {
                            campaign::active_objective_index(z, &snap.active_quest_text)
                                .max(snap.manual_obj_offset)
                        });
                    let lbl = z
                        .objectives
                        .get(ai)
                        .or_else(|| z.objectives.last())
                        .map(|o| o.text)
                        .unwrap_or(z.name);
                    (dx, dy, lbl.to_string())
                })
            };

            // Gerçek .jpg şablonu yoksa yerleşik poligon haritasını çiz
            if snap.active_layout_file.is_none() {
                if layout.outline.len() >= 3 {
                    let pts: Vec<POINT> = layout.outline.iter().map(|&(x, y)| to_px(x, y)).collect();
                    let br = CreateSolidBrush(rgb(26, 26, 32));
                    let pn = CreatePen(0, 2, rgb(135, 165, 200));
                    let ob = SelectObject(dc, br as HGDIOBJ);
                    let op = SelectObject(dc, pn as HGDIOBJ);
                    Polygon(dc, pts.as_ptr(), pts.len() as i32);
                    SelectObject(dc, ob);
                    SelectObject(dc, op);
                    DeleteObject(br as HGDIOBJ);
                    DeleteObject(pn as HGDIOBJ);
                }
                for obs in layout.obstacles {
                    if obs.len() >= 3 {
                        let pts: Vec<POINT> = obs.iter().map(|&(x, y)| to_px(x, y)).collect();
                        let br = CreateSolidBrush(rgb(8, 8, 12));
                        let pn = CreatePen(0, 1, rgb(110, 135, 165));
                        let ob = SelectObject(dc, br as HGDIOBJ);
                        let op = SelectObject(dc, pn as HGDIOBJ);
                        Polygon(dc, pts.as_ptr(), pts.len() as i32);
                        SelectObject(dc, ob);
                        SelectObject(dc, op);
                        DeleteObject(br as HGDIOBJ);
                        DeleteObject(pn as HGDIOBJ);
                    }
                }
                if layout.speedrun_path.len() >= 2 {
                    let path_pen = CreatePen(0, 2, rgb(70, 225, 105));
                    let op = SelectObject(dc, path_pen as HGDIOBJ);
                    let p0 = to_px(layout.speedrun_path[0].0, layout.speedrun_path[0].1);
                    MoveToEx(dc, p0.x, p0.y, std::ptr::null_mut());
                    for &(px, py) in &layout.speedrun_path[1..] {
                        let pt = to_px(px, py);
                        LineTo(dc, pt.x, pt.y);
                    }
                    SelectObject(dc, op);
                    DeleteObject(path_pen as HGDIOBJ);
                }
            }

            let is_hovering_map = hover_pos
                .map(|(hx, hy)| hx >= map_x && hx <= map_x + map_w && hy >= map_y && hy <= map_y + map_h)
                .unwrap_or(false);

            if is_hovering_map && snap.active_layout_file.is_some() {
                hovered_tooltip = Some(format!("{} · {}", z.name, z.speedrun_route.join(" ► ")));
            }

            // Gerçek .jpg şablonunda kendi ikonları zaten doğru yerdedir; üstüne tahmini
            // düğüm çizerek karmaşa yaratma. Yalnızca poligon modunda düğümleri çiz.
            if snap.active_layout_file.is_none() {
                SelectObject(dc, f_lbl as HGDIOBJ);
                for n in layout.nodes {
                    let pt = to_px(n.x, n.y);
                    let dist_sq = hover_pos
                        .map(|(hx, hy)| (hx - pt.x).pow(2) + (hy - pt.y).pow(2))
                        .unwrap_or(i32::MAX);
                    let node_hovered = dist_sq <= 24 * 24;
                    if node_hovered {
                        let kind_txt = match n.kind {
                            NodeKind::Door => format!("Kapı → {}", n.label),
                            NodeKind::Waypoint => format!("Olası Waypoint: {}", n.label),
                            NodeKind::Boss => format!("{}: {}", if en { "Quest Boss" } else { "Görev Boss" }, n.label),
                            NodeKind::PassivePoi => format!("{}: {}", if en { "Passive/Quest" } else { "Pasif/Görev" }, n.label),
                        };
                        hovered_tooltip = Some(kind_txt);
                    }
                    let col = match n.kind {
                        NodeKind::Door => rgb(245, 130, 50),
                        NodeKind::Boss => rgb(240, 65, 65),
                        NodeKind::Waypoint => rgb(75, 210, 255),
                        NodeKind::PassivePoi => rgb(245, 205, 70),
                    };
                    let br = CreateSolidBrush(col);
                    let pn = CreatePen(
                        0,
                        if node_hovered { 2 } else { 1 },
                        if node_hovered { rgb(255, 255, 140) } else { rgb(255, 255, 255) },
                    );
                    let ob = SelectObject(dc, br as HGDIOBJ);
                    let op = SelectObject(dc, pn as HGDIOBJ);
                    match n.kind {
                        NodeKind::Door => {
                            Rectangle(dc, pt.x - 5, pt.y - 6, pt.x + 5, pt.y + 6);
                        }
                        _ => {
                            Ellipse(dc, pt.x - 6, pt.y - 6, pt.x + 6, pt.y + 6);
                        }
                    }
                    SelectObject(dc, ob);
                    SelectObject(dc, op);
                    DeleteObject(br as HGDIOBJ);
                    DeleteObject(pn as HGDIOBJ);

                    let lbl = match n.kind {
                        NodeKind::Door => format!("→ {}", n.label),
                        NodeKind::Waypoint => "WP".to_string(),
                        _ => format!("[{}] {}", n.marker, n.label),
                    };
                    draw_shadow_text(
                        dc,
                        &lbl,
                        (pt.x - 56).max(map_x + 2),
                        (pt.y + 7).min(map_y + map_h - 16),
                        112,
                        16,
                        if node_hovered { rgb(255, 240, 140) } else { rgb(245, 245, 245) },
                        DT_CENTER | DT_SINGLELINE,
                    );
                }
            }

            // Sağ üst köşede Pusula Gülü (K / D / G / B + canlı hedef ibresi)
            let ccx = map_x + map_w - 28;
            let ccy = map_y + 28;
            let cr = 18;
            let c_br = CreateSolidBrush(rgb(18, 22, 30));
            let c_pn = CreatePen(0, 1, rgb(135, 165, 200));
            let ob = SelectObject(dc, c_br as HGDIOBJ);
            let op = SelectObject(dc, c_pn as HGDIOBJ);
            Ellipse(dc, ccx - cr, ccy - cr, ccx + cr, ccy + cr);
            SelectObject(dc, ob);
            SelectObject(dc, op);
            DeleteObject(c_br as HGDIOBJ);
            DeleteObject(c_pn as HGDIOBJ);

            SelectObject(dc, f_tiny as HGDIOBJ);
            draw_shadow_text(dc, "K", ccx - 6, ccy - cr - 1, 12, 12, rgb(235, 120, 100), DT_CENTER | DT_SINGLELINE);
            draw_shadow_text(dc, "G", ccx - 6, ccy + cr - 11, 12, 12, rgb(175, 185, 200), DT_CENTER | DT_SINGLELINE);
            draw_shadow_text(dc, "B", ccx - cr + 1, ccy - 6, 12, 12, rgb(175, 185, 200), DT_LEFT | DT_SINGLELINE);
            draw_shadow_text(dc, "D", ccx + cr - 12, ccy - 6, 12, 12, rgb(175, 185, 200), DT_RIGHT | DT_SINGLELINE);

            if let Some((dx, dy, _)) = &guide_dir {
                let n_pen = CreatePen(0, 2, rgb(85, 245, 130));
                let onp = SelectObject(dc, n_pen as HGDIOBJ);
                MoveToEx(dc, ccx, ccy, std::ptr::null_mut());
                LineTo(
                    dc,
                    ccx + (dx * 13.0).round() as i32,
                    ccy + (dy * 13.0).round() as i32,
                );
                SelectObject(dc, onp);
                DeleteObject(n_pen as HGDIOBJ);
            }

            // Şematik bölgeler için harita altı 1 satırlık okuma ipucu
            if let Some(area_id) = layout_assets::zone_to_area_id(&snap.current_zone) {
                if let Some(hint) = layout_assets::zone_schematic_hint(area_id) {
                    SelectObject(dc, f_tiny as HGDIOBJ);
                    draw_shadow_text(
                        dc,
                        hint,
                        map_x + 6,
                        map_y + map_h - 16,
                        map_w - 12,
                        14,
                        rgb(245, 210, 120),
                        DT_CENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                }
            }
        } else if snap.active_layout_file.is_none() {
            SelectObject(dc, f_lbl as HGDIOBJ);
            let msg = if en {
                "No suitable minimap for this map.\nLearning mode is active."
            } else {
                "Bu map için uygun minimap hazırlanamıyor.\nÖğrenme modu aktif."
            };
            draw_shadow_text(
                dc,
                msg,
                map_x + 8,
                map_y + map_h / 2 - 20,
                map_w - 16,
                44,
                rgb(245, 200, 100),
                DT_CENTER | DT_WORDBREAK,
            );
        }

        // Alt bar: Hover detayı varsa onu, yoksa Pusula yönünü göster
        SelectObject(dc, f_lbl as HGDIOBJ);
        let footer_y = h - 24;
        if let Some(tip) = hovered_tooltip {
            draw_shadow_text(dc, &tip, 10, footer_y, w - 20, 18, rgb(255, 235, 130), DT_CENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        } else if let Some((dx, dy, label)) = guide_dir {
            let (dir_name, arrow_ch, _) = campaign::compass_bearing(dx, dy);
            draw_shadow_text(
                dc,
                &format!("{}: {arrow_ch} {dir_name} → {label}", if en { "Compass" } else { "Pusula" }),
                10,
                footer_y,
                w - 20,
                18,
                rgb(120, 235, 155),
                DT_CENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        } else {
            draw_shadow_text(
                dc,
                "İkonlar için fareyi harita üstüne getir",
                10,
                footer_y,
                w - 20,
                18,
                rgb(165, 175, 190),
                DT_CENTER | DT_SINGLELINE,
            );
        }

        SelectObject(dc, old_f);
        DeleteObject(f_head as HGDIOBJ);
        DeleteObject(f_lbl as HGDIOBJ);
        DeleteObject(f_tiny as HGDIOBJ);
    }

    unsafe fn draw_price_check(
        dc: HDC,
        w: i32,
        h: i32,
        snap: &super::HudState,
        clicks: &mut Vec<ClickRect>,
    ) {
        // Awakened PoE Trade koyu arduvaz-mavi kart
        let br = CreateSolidBrush(rgb(24, 30, 42));
        let pn = CreatePen(0, 1, rgb(70, 90, 120));
        let ob = SelectObject(dc, br as HGDIOBJ);
        let op = SelectObject(dc, pn as HGDIOBJ);
        Rectangle(dc, 0, 0, w, h);
        SelectObject(dc, ob);
        SelectObject(dc, op);
        DeleteObject(br as HGDIOBJ);
        DeleteObject(pn as HGDIOBJ);

        let f_title = make_font(-16, true);
        let f_body = make_font(-13, false);
        let f_small = make_font(-11, true);
        let old_f = SelectObject(dc, f_title as HGDIOBJ);

        // Üst başlık çubuğu
        draw_shadow_text(
            dc,
            &format!("PoE 2 Trade · {}", snap.active_league),
            12,
            6,
            w - 48,
            18,
            rgb(145, 165, 195),
            DT_LEFT | DT_SINGLELINE,
        );
        draw_shadow_text(dc, "×", w - 28, 4, 22, 22, rgb(255, 130, 130), DT_CENTER | DT_SINGLELINE);
        clicks.push(ClickRect { x1: w - 30, y1: 2, x2: w - 4, y2: 26, action: ClickAction::ClosePrice });

        let Some(item) = &snap.price_item else {
            SelectObject(dc, old_f);
            DeleteObject(f_title as HGDIOBJ);
            DeleteObject(f_body as HGDIOBJ);
            DeleteObject(f_small as HGDIOBJ);
            return;
        };

        let name_col = match item.rarity.to_lowercase().as_str() {
            "unique" => rgb(195, 110, 50),
            "rare" => rgb(255, 255, 119),
            "magic" => rgb(136, 136, 255),
            _ => rgb(226, 192, 125),
        };
        draw_shadow_text(dc, &item.name, 12, 28, w - 110, 22, name_col, DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS);
        if item.corrupted {
            SelectObject(dc, f_small as HGDIOBJ);
            draw_shadow_text(dc, "CORRUPTED", w - 98, 31, 86, 18, rgb(235, 85, 85), DT_RIGHT | DT_SINGLELINE);
        }

        SelectObject(dc, f_body as HGDIOBJ);
        let base_str = if item.base_type.is_empty() {
            item.rarity.clone()
        } else {
            format!("{} (iLvl {})", item.base_type, item.item_level.unwrap_or(0))
        };
        draw_shadow_text(dc, &base_str, 12, 50, w - 150, 18, rgb(165, 178, 198), DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS);

        if let Some(res) = &snap.price_result {
            if let Some((med, cur)) = &res.median_price {
                SelectObject(dc, f_title as HGDIOBJ);
                draw_shadow_text(
                    dc,
                    &format!("→ {:.1} × {}", med, cur.to_uppercase()),
                    w - 145,
                    48,
                    133,
                    22,
                    rgb(235, 200, 95),
                    DT_RIGHT | DT_SINGLELINE,
                );
            }
        }

        let mut y = 76;

        // Etkileşimli Mod Filtreleri
        if !snap.price_mods_collapsed && !snap.price_filters.is_empty() {
            let row_br = CreateSolidBrush(rgb(36, 45, 62));
            let row_pn = CreatePen(0, 1, rgb(55, 68, 92));
            for (idx, f) in snap.price_filters.iter().take(7).enumerate() {
                let ob_r = SelectObject(dc, row_br as HGDIOBJ);
                let op_r = SelectObject(dc, row_pn as HGDIOBJ);
                Rectangle(dc, 10, y, w - 10, y + 32);
                SelectObject(dc, ob_r);
                SelectObject(dc, op_r);

                // Checkbox [☑] / [☐] — her modda tıklanabilir kutucuk
                let chk_txt = if f.enabled { "☑" } else { "☐" };
                let chk_col = if f.enabled {
                    rgb(110, 225, 145)
                } else if f.stat_id.is_some() {
                    rgb(160, 175, 195)
                } else {
                    rgb(120, 125, 138)
                };
                SelectObject(dc, f_body as HGDIOBJ);
                draw_shadow_text(dc, chk_txt, 14, y + 6, 20, 20, chk_col, DT_CENTER | DT_SINGLELINE);
                clicks.push(ClickRect {
                    x1: 10,
                    y1: y,
                    x2: w - 105,
                    y2: y + 32,
                    action: ClickAction::ToggleMod(idx),
                });

                // Mod metni + grup etiketi
                let txt_col = if f.enabled { rgb(235, 240, 248) } else { rgb(135, 145, 160) };
                draw_shadow_text(dc, &f.text, 36, y + 2, w - 142, 16, txt_col, DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS);
                SelectObject(dc, f_small as HGDIOBJ);
                draw_shadow_text(dc, &f.group.to_uppercase(), 36, y + 18, 90, 13, rgb(125, 145, 175), DT_LEFT | DT_SINGLELINE);

                // Sağda [-] [min] [+]
                if let Some(mv) = f.min_val {
                    SelectObject(dc, f_body as HGDIOBJ);
                    draw_shadow_text(dc, "-", w - 98, y + 6, 18, 20, rgb(220, 190, 120), DT_CENTER | DT_SINGLELINE);
                    clicks.push(ClickRect { x1: w - 100, y1: y + 2, x2: w - 80, y2: y + 30, action: ClickAction::DecModMin(idx) });

                    draw_shadow_text(dc, &format!("{:.0}", mv), w - 78, y + 6, 40, 20, rgb(245, 245, 245), DT_CENTER | DT_SINGLELINE);

                    draw_shadow_text(dc, "+", w - 36, y + 6, 18, 20, rgb(220, 190, 120), DT_CENTER | DT_SINGLELINE);
                    clicks.push(ClickRect { x1: w - 38, y1: y + 2, x2: w - 16, y2: y + 30, action: ClickAction::IncModMin(idx) });
                }
                y += 34;
            }
            DeleteObject(row_br as HGDIOBJ);
            DeleteObject(row_pn as HGDIOBJ);
        }

        // Collapse / Expand + Tümünü Seç / Temizle butonları
        SelectObject(dc, f_small as HGDIOBJ);
        let en = snap.lang_en;
        let col_lbl = if snap.price_mods_collapsed { "EXPAND MODS ⌄" } else { "COLLAPSE ⌃" };
        draw_shadow_text(dc, col_lbl, 12, y + 2, 120, 18, rgb(160, 185, 220), DT_LEFT | DT_SINGLELINE);
        clicks.push(ClickRect { x1: 10, y1: y, x2: 130, y2: y + 20, action: ClickAction::ToggleCollapseMods });

        draw_shadow_text(dc, if en { "[ All ]" } else { "[ Tümü ]" }, w - 160, y + 2, 70, 18, rgb(125, 225, 155), DT_RIGHT | DT_SINGLELINE);
        clicks.push(ClickRect { x1: w - 160, y1: y, x2: w - 90, y2: y + 20, action: ClickAction::SelectAllMods });

        draw_shadow_text(dc, if en { "[ Clear ]" } else { "[ Temizle ]" }, w - 85, y + 2, 75, 18, rgb(225, 165, 130), DT_RIGHT | DT_SINGLELINE);
        clicks.push(ClickRect { x1: w - 85, y1: y, x2: w - 10, y2: y + 20, action: ClickAction::ClearAllMods });
        y += 24;

        // MATCHED + TRADE ↗ satırı
        if snap.price_loading {
            SelectObject(dc, f_body as HGDIOBJ);
            draw_shadow_text(dc, if en { "Querying Trade API..." } else { "Trade API sorgulanıyor..." }, 12, y, w - 24, 20, rgb(226, 192, 125), DT_LEFT | DT_SINGLELINE);
        } else if let Some(err) = &snap.price_error {
            SelectObject(dc, f_body as HGDIOBJ);
            draw_shadow_text(dc, err, 12, y, w - 24, 42, rgb(255, 115, 115), DT_LEFT | DT_WORDBREAK);
        } else if let Some(res) = &snap.price_result {
            SelectObject(dc, f_small as HGDIOBJ);
            draw_shadow_text(
                dc,
                &format!("MATCHED: {}  ·  AVAILABLE", res.total),
                12,
                y + 2,
                w - 110,
                18,
                rgb(165, 185, 210),
                DT_LEFT | DT_SINGLELINE,
            );
            draw_shadow_text(dc, "[ TRADE ↗ ]", w - 98, y + 2, 86, 18, rgb(226, 192, 125), DT_RIGHT | DT_SINGLELINE);
            clicks.push(ClickRect { x1: w - 102, y1: y, x2: w - 10, y2: y + 22, action: ClickAction::OpenTradeUrl });
            y += 24;

            // Tablo başlıkları: PRICE | LISTED | SELLER
            draw_shadow_text(dc, "PRICE", 12, y, 120, 16, rgb(130, 145, 170), DT_LEFT | DT_SINGLELINE);
            draw_shadow_text(dc, "LISTED", 140, y, 110, 16, rgb(130, 145, 170), DT_LEFT | DT_SINGLELINE);
            draw_shadow_text(dc, "SELLER", 255, y, w - 267, 16, rgb(130, 145, 170), DT_RIGHT | DT_SINGLELINE);
            y += 18;

            SelectObject(dc, f_body as HGDIOBJ);
            if res.listings.is_empty() {
                draw_shadow_text(dc, if en { "No active listings found." } else { "Aktif satış ilanı bulunamadı." }, 12, y + 4, w - 24, 20, rgb(195, 195, 205), DT_LEFT | DT_SINGLELINE);
            } else {
                let max_rows = ((h - y - 10) / 20).max(1) as usize;
                for l in res.listings.iter().take(max_rows) {
                    let pcol = if l.currency.eq_ignore_ascii_case("divine") {
                        rgb(245, 195, 80)
                    } else if l.currency.eq_ignore_ascii_case("exalted") {
                        rgb(130, 225, 250)
                    } else {
                        rgb(210, 195, 235)
                    };
                    let ptxt = format!("{:.0} {}", l.amount, l.currency.to_uppercase());
                    draw_shadow_text(dc, &ptxt, 12, y, 124, 18, pcol, DT_LEFT | DT_SINGLELINE);
                    draw_shadow_text(dc, &l.listed_ago, 140, y, 110, 18, rgb(190, 200, 215), DT_LEFT | DT_SINGLELINE);
                    draw_shadow_text(dc, &l.account, 255, y, w - 267, 18, rgb(145, 155, 175), DT_RIGHT | DT_SINGLELINE | DT_END_ELLIPSIS);
                    y += 20;
                }
            }
        }

        SelectObject(dc, old_f);
        DeleteObject(f_title as HGDIOBJ);
        DeleteObject(f_body as HGDIOBJ);
        DeleteObject(f_small as HGDIOBJ);
    }

    unsafe fn draw_pob_trade(
        dc: HDC,
        w: i32,
        h: i32,
        snap: &super::HudState,
        clicks: &mut Vec<ClickRect>,
    ) {
        let f_title = make_font(-16, true);
        let f_body = make_font(-13, false);
        let f_small = make_font(-12, false);
        let old_f = SelectObject(dc, f_title as HGDIOBJ);

        let bg_br = CreateSolidBrush(rgb(24, 30, 42));
        let bg_pn = CreatePen(0, 1, rgb(95, 115, 145));
        let ob = SelectObject(dc, bg_br as HGDIOBJ);
        let op = SelectObject(dc, bg_pn as HGDIOBJ);
        Rectangle(dc, 0, 0, w, h);
        SelectObject(dc, ob);
        SelectObject(dc, op);
        DeleteObject(bg_br as HGDIOBJ);
        DeleteObject(bg_pn as HGDIOBJ);

        draw_shadow_text(
            dc,
            &format!("PoB & Trade (F10) · {}", snap.active_league),
            12,
            8,
            w - 50,
            22,
            rgb(226, 192, 125),
            DT_LEFT | DT_SINGLELINE,
        );
        draw_shadow_text(dc, "✕", w - 30, 6, 22, 22, rgb(225, 110, 110), DT_CENTER | DT_SINGLELINE);
        clicks.push(ClickRect { x1: w - 34, y1: 4, x2: w - 6, y2: 28, action: ClickAction::ClosePob });

        let en = snap.lang_en;
        let mut y = 36;
        SelectObject(dc, f_body as HGDIOBJ);
        let paste_lbl = if snap.pob_loading {
            if en { "Analyzing..." } else { "Analiz ediliyor..." }
        } else if en {
            "[ 📋 Paste PoB from Clipboard & Analyze ]"
        } else {
            "[ 📋 Panodan PoB Yapıştır & Analiz Et ]"
        };
        draw_shadow_text(dc, paste_lbl, 12, y, 270, 22, rgb(135, 225, 250), DT_LEFT | DT_SINGLELINE);
        clicks.push(ClickRect { x1: 12, y1: y, x2: 282, y2: y + 22, action: ClickAction::PasteAndAnalyzePob });

        let min_lbl = if snap.pob_min_80 {
            if en { "[Min 80%: ON]" } else { "[Min %80: AÇIK]" }
        } else if en {
            "[Min 80%: OFF]"
        } else {
            "[Min %80: KAPALI]"
        };
        draw_shadow_text(
            dc,
            min_lbl,
            290,
            y,
            w - 302,
            22,
            if snap.pob_min_80 { rgb(120, 225, 145) } else { rgb(195, 195, 205) },
            DT_RIGHT | DT_SINGLELINE,
        );
        clicks.push(ClickRect { x1: 290, y1: y, x2: w - 12, y2: y + 22, action: ClickAction::TogglePobMin80 });
        y += 28;

        if let Some(err) = &snap.pob_error {
            SelectObject(dc, f_small as HGDIOBJ);
            draw_shadow_text(dc, err, 12, y, w - 24, 34, rgb(245, 120, 115), DT_LEFT | DT_WORDBREAK);
            y += 38;
        } else if !snap.pob_summary.is_empty() {
            SelectObject(dc, f_small as HGDIOBJ);
            draw_shadow_text(dc, &snap.pob_summary, 12, y, w - 24, 18, rgb(185, 205, 225), DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS);
            y += 22;
        }

        if let Some((vname, items)) = snap.pob_variants.get(snap.pob_variant_idx) {
            SelectObject(dc, f_body as HGDIOBJ);
            draw_shadow_text(dc, "<", 12, y, 24, 20, rgb(226, 192, 125), DT_CENTER | DT_SINGLELINE);
            clicks.push(ClickRect { x1: 12, y1: y, x2: 36, y2: y + 20, action: ClickAction::PrevPobVariant });

            draw_shadow_text(
                dc,
                &format!("{} ({}/{})", vname, snap.pob_variant_idx + 1, snap.pob_variants.len()),
                40,
                y,
                w - 140,
                20,
                rgb(245, 225, 165),
                DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS,
            );

            draw_shadow_text(dc, ">", w - 96, y, 24, 20, rgb(226, 192, 125), DT_CENTER | DT_SINGLELINE);
            clicks.push(ClickRect { x1: w - 96, y1: y, x2: w - 72, y2: y + 20, action: ClickAction::NextPobVariant });

            draw_shadow_text(dc, "▲", w - 64, y, 24, 20, rgb(175, 205, 245), DT_CENTER | DT_SINGLELINE);
            clicks.push(ClickRect { x1: w - 64, y1: y, x2: w - 40, y2: y + 20, action: ClickAction::ScrollPobUp });

            draw_shadow_text(dc, "▼", w - 36, y, 24, 20, rgb(175, 205, 245), DT_CENTER | DT_SINGLELINE);
            clicks.push(ClickRect { x1: w - 36, y1: y, x2: w - 12, y2: y + 20, action: ClickAction::ScrollPobDown });
            y += 26;

            let max_rows = ((h - y - 12) / 36).max(1) as usize;
            let start = snap.pob_scroll.min(items.len().saturating_sub(1));
            for (rel_i, (slot, name, _, _)) in items.iter().skip(start).take(max_rows).enumerate() {
                let abs_i = start + rel_i;
                let row_pn = CreatePen(0, 1, rgb(55, 68, 92));
                let orp = SelectObject(dc, row_pn as HGDIOBJ);
                MoveToEx(dc, 12, y, std::ptr::null_mut());
                LineTo(dc, w - 12, y);
                SelectObject(dc, orp);
                DeleteObject(row_pn as HGDIOBJ);

                SelectObject(dc, f_small as HGDIOBJ);
                draw_shadow_text(
                    dc,
                    &format!("[{slot}] {name}"),
                    14,
                    y + 4,
                    w - 126,
                    24,
                    rgb(235, 235, 242),
                    DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
                draw_shadow_text(
                    dc,
                    if en { "[Search Trade]" } else { "[Trade'de Ara]" },
                    w - 108,
                    y + 4,
                    96,
                    24,
                    rgb(120, 230, 150),
                    DT_RIGHT | DT_SINGLELINE,
                );
                clicks.push(ClickRect {
                    x1: w - 108,
                    y1: y + 2,
                    x2: w - 12,
                    y2: y + 28,
                    action: ClickAction::OpenPobItemTrade(abs_i),
                });
                y += 36;
            }
        } else {
            SelectObject(dc, f_body as HGDIOBJ);
            draw_shadow_text(
                dc,
                if en {
                    "No PoB loaded yet.\n\n1. Copy a pobb.in link or PoB code\n2. Click 'Paste PoB from Clipboard & Analyze' above\n3. Click [Search Trade] next to any item!"
                } else {
                    "Henüz PoB yüklenmedi.\n\n1. pobb.in linkini veya PoB kodunu kopyala\n2. Yukarıdaki 'Panodan PoB Yapıştır & Analiz Et' butonuna tıkla\n3. Eşyaların yanından tek tıkla Trade'de Ara!"
                },
                16,
                y + 16,
                w - 32,
                140,
                rgb(195, 202, 215),
                DT_LEFT | DT_WORDBREAK,
            );
        }

        SelectObject(dc, old_f);
        DeleteObject(f_title as HGDIOBJ);
        DeleteObject(f_body as HGDIOBJ);
        DeleteObject(f_small as HGDIOBJ);
    }
}
