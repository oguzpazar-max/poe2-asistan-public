//! PoE 2 Build & Trade Asistanı — egui paneli + OCR uyarı overlay'i.
//!
//! Python `pot.py` portu: PoB kodu/pobb.in linki yapıştır, lig seç,
//! "Analiz Et"e bas; her eşya için modları ve Trade linkini gör.
//! İsteğe bağlı overlay: ekran görüntüsünden Life/ES/Mana okur (Tesseract),
//! %50 altında ekran kenarına kırmızı/mavi çerçeve + ses verir.
//! Tuşlar: F9 manuel test, F10 paneli göster/gizle, F12 overlay'i kapat.
//! NOT: Python tarafındaki uyumsuz veri modeli (summary/specs/item_sets ile
//! level/tree_phases/variants) burada tek `AnalysisResult` tipinde birleşti.

mod campaign;
mod capture;
mod config;
mod hud_widgets;
mod layout_assets;
mod native_overlay;
mod ocr;
mod overlay;
mod pob;
mod poe_tools;
mod price_check;
mod trade;

use std::sync::mpsc;
use std::time::Duration;

use eframe::egui;
use pob::{AnalysisResult, ItemEntry, ItemSetResult, SkillGroup};

struct VariantTab {
    title: String,
    items: Vec<ItemEntry>,
    jewels: Vec<ItemEntry>,
    flasks: Vec<ItemEntry>,
    charms: Vec<ItemEntry>,
    skills: Vec<SkillGroup>,
}

impl From<ItemSetResult> for VariantTab {
    fn from(v: ItemSetResult) -> Self {
        Self {
            title: v.name,
            items: v.items,
            jewels: v.jewels,
            flasks: v.flasks,
            charms: v.charms,
            skills: v.skills,
        }
    }
}

struct AnalysisOutcome {
    result: Result<AnalysisResult, String>,
    append_mode: bool,
    custom_title: String,
}

struct PoeApp {
    pob_input: String,
    league: String,
    leagues: Vec<String>,
    variant_name: String,
    status: String,
    summary: String,
    tree_phases: Vec<String>,
    tree_keystones: Vec<String>,
    tree_notables: Vec<String>,
    tabs: Vec<VariantTab>,
    // Varyantlardan bağımsız, tekilleştirilmiş ekstralar
    jewels: Vec<ItemEntry>,
    flasks: Vec<ItemEntry>,
    charms: Vec<ItemEntry>,
    skills: Vec<SkillGroup>,
    auto_min_80: bool,
    selected_tab: usize,
    selected_extra: usize, // 0=Jewel, 1=Flask, 2=Charm, 3=Gem
    selected_feature: usize, // OQUS 3.1 sol menü seçimi
    busy: bool,
    rx: Option<mpsc::Receiver<AnalysisOutcome>>,
    // --- OCR overlay durumu ---
    overlay_shared: overlay::Shared,
    overlay_handle: Option<overlay::OverlayHandle>,
    overlay_enabled: bool,
    floating_panel: bool,
    panel_toggle_seen: u32,
    f9_seen: u32,
    price_seen: u32,
    hotkey_stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    hotkey_join: Option<std::thread::JoinHandle<()>>,
    // --- HUD Widget'ları (Campaign, Mini-Map, Price Check) ---
    hud_shared: hud_widgets::SharedHud,
    hud_handle: Option<hud_widgets::HudWidgetsHandle>,
    log_tailer: campaign::ClientLogTailer,
    client_log_path: String,
    price_rx: Option<mpsc::Receiver<Result<price_check::PriceCheckResult, String>>>,
    // --- PoE 2 Yardımcı Araçlar (OQUS 3.1) ---
    tools_subtab: usize,
    waystone_input: String,
    waystone_report: Option<poe_tools::WaystoneReport>,
    regex_avoid: [bool; 6],
    regex_min_drop: u32,
    regex_output: String,
    compare_input: String,
    compare_slot_idx: usize,
    compare_result: Option<Result<poe_tools::ItemComparison, String>>,
    crafting_idx: usize,
    loot_filter_dir: String,
    loot_filters: Vec<poe_tools::LootFilterInfo>,
    macro_custom_cmd: String,
    macro_status: String,
    stash_input: String,
    stash_div_ratio: f32,
    stash_summary: Option<poe_tools::StashSummary>,
    run_timer: poe_tools::RunTimerState,
    drop_note_input: String,
    // --- Kısayol Yönetimi ---
    hotkeys: config::HotkeyConfig,
    overlay_toggle_seen: u32,
    macro_hideout_seen: u32,
    macro_remaining_seen: u32,
    macro_oos_seen: u32,
    hotkey_status: String,
    lang_en: bool,
}

impl PoeApp {
    fn new() -> Self {
        let cfg = config::load_config();
        let leagues = trade::get_active_leagues();
        let league = if !cfg.league.trim().is_empty() {
            cfg.league.clone()
        } else {
            leagues.first().cloned().unwrap_or_else(|| "Standard".to_string())
        };
        let detected_log = if !cfg.client_log_path.trim().is_empty()
            && std::path::Path::new(cfg.client_log_path.trim()).is_file()
        {
            Some(std::path::PathBuf::from(cfg.client_log_path.trim()))
        } else {
            campaign::find_client_txt()
        };
        let client_log_path = detected_log
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let log_tailer = campaign::ClientLogTailer::new(detected_log.clone());
        let overlay_shared = overlay::new_shared();
        if let Ok(mut os) = overlay_shared.lock() {
            os.alert_threshold_pct = cfg.alert_threshold_pct.clamp(10, 90) as u32;
            os.sound_enabled = cfg.sound_enabled;
            os.hotkeys = cfg.hotkeys.clone();
        }
        let hud_shared = hud_widgets::new_shared_hud();
        if let Ok(mut hs) = hud_shared.lock() {
            hs.lang_en = cfg.language.eq_ignore_ascii_case("en");
            hs.active_league = league.clone();
            hs.client_log_path = detected_log;
            hs.minimap_scale = cfg.minimap_scale.min(2);
            hs.minimap_zoom = cfg.minimap_zoom.min(3);
            hs.minimap_capture_mode = cfg.minimap_capture_mode.min(2);
            hs.campaign_pos = cfg.campaign_pos;
            hs.minimap_pos = cfg.minimap_pos;
            hs.pob_pos = cfg.pob_pos;
        }
        let hud_handle = Some(hud_widgets::HudWidgetsHandle::start(
            hud_shared.clone(),
            overlay_shared.clone(),
        ));

        let mut app = Self {
            pob_input: String::new(),
            league,
            leagues,
            variant_name: String::new(),
            status: "pobb.in linki veya PoB kodu girip 'Analiz Et'e tıkla.".to_string(),
            summary: String::new(),
            tree_phases: Vec::new(),
            tree_keystones: Vec::new(),
            tree_notables: Vec::new(),
            tabs: Vec::new(),
            jewels: Vec::new(),
            flasks: Vec::new(),
            charms: Vec::new(),
            skills: Vec::new(),
            auto_min_80: cfg.auto_min_80,
            selected_tab: 0,
            selected_extra: 0,
            selected_feature: 0,
            busy: false,
            rx: None,
            overlay_shared,
            overlay_handle: None,
            overlay_enabled: false,
            floating_panel: false,
            panel_toggle_seen: 0,
            f9_seen: 0,
            price_seen: 0,
            hotkey_stop: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            hotkey_join: None,
            hud_shared,
            hud_handle,
            log_tailer,
            client_log_path,
            price_rx: None,
            tools_subtab: 0,
            waystone_input: String::new(),
            waystone_report: None,
            regex_avoid: [true, true, true, false, false, false],
            regex_min_drop: 100,
            regex_output: poe_tools::build_waystone_regex(&["reflect", "no reg", "max.*res"], &[], Some(100)),
            compare_input: String::new(),
            compare_slot_idx: 0,
            compare_result: None,
            crafting_idx: 0,
            loot_filter_dir: poe_tools::poe2_filter_dir().display().to_string(),
            loot_filters: Vec::new(),
            macro_custom_cmd: "/remaining".to_string(),
            macro_status: String::new(),
            stash_input: String::new(),
            stash_div_ratio: 100.0,
            stash_summary: None,
            run_timer: poe_tools::RunTimerState::default(),
            drop_note_input: String::new(),
            hotkeys: cfg.hotkeys,
            overlay_toggle_seen: 0,
            macro_hideout_seen: 0,
            macro_remaining_seen: 0,
            macro_oos_seen: 0,
            hotkey_status: String::new(),
            lang_en: cfg.language.eq_ignore_ascii_case("en"),
        };
        // Global hotkey thread'i uygulama boyunca çalışır (F12 her zaman kapatır)
        let hk_join = overlay::spawn_hotkey_thread(
            app.overlay_shared.clone(),
            app.hotkey_stop.clone(),
        );
        app.hotkey_join = Some(hk_join);
        // Smoke test / hata ayıklama kolaylığı: POE2_AUTOSTART_OVERLAY=1
        if std::env::var("POE2_AUTOSTART_OVERLAY").is_ok_and(|v| v == "1") {
            app.start_overlay();
        }
        app
    }

    fn start_overlay(&mut self) {
        if self.overlay_handle.is_some() {
            return;
        }
        capture::ensure_dpi_awareness();
        // Bayat F9/F10/F12 isteklerini temizle (sayaçları senkronla)
        if let Ok(mut s) = self.overlay_shared.lock() {
            self.panel_toggle_seen = s.panel_toggle_count;
            self.f9_seen = s.f9_toggle_count;
            s.quit_requested = false;
        }
        self.overlay_handle = Some(overlay::OverlayHandle::start(self.overlay_shared.clone()));
        self.overlay_enabled = true;
    }

    /// Tek butonla ana ekranda beliren tüm şeffaf overlay katmanlarını açıp kapatır.
    fn toggle_transparent_overlay(&mut self) {
        let turn_on = !self.overlay_enabled;
        if turn_on {
            self.start_overlay();
            if let Ok(mut hs) = self.hud_shared.lock() {
                hs.campaign_visible = true;
                hs.minimap_visible = true;
                hs.guide_arrows_enabled = true;
            }
            hud_widgets::push_log(&self.hud_shared, "Şeffaf Overlay açıldı (OCR + Campaign + Mini-Map + Oklar)");
        } else {
            self.stop_overlay();
            if let Ok(mut hs) = self.hud_shared.lock() {
                hs.campaign_visible = false;
                hs.minimap_visible = false;
                hs.guide_arrows_enabled = false;
                hs.edit_mode = false;
            }
            hud_widgets::push_log(&self.hud_shared, "Şeffaf Overlay kapatıldı");
        }
    }

    fn stop_overlay(&mut self) {
        if let Some(mut h) = self.overlay_handle.take() {
            h.stop();
        }
        self.overlay_enabled = false;
        if let Ok(mut s) = self.overlay_shared.lock() {
            s.alert_mode = None;
            s.manual_test_mode = None;
            s.quit_requested = false;
            self.panel_toggle_seen = s.panel_toggle_count;
            self.f9_seen = s.f9_toggle_count;
            s.status_text = "Overlay durduruldu.".to_string();
        }
    }

    /// Hotkey thread'inin ürettiği F9/F10/F12 isteklerini uygula.
    /// F9: overlay kapalıysa aç + manuel test döngüsü; F10: paneli küçült/geri yükle;
    /// F12: uygulamayı tamamen kapat.
    fn consume_hotkey_requests(&mut self, ctx: &egui::Context) {
        let (quit, f10_count, f9_count, price_count, ov_count, mh_count, mr_count, mo_count) =
            match self.overlay_shared.lock() {
                Ok(mut s) => {
                    let q = s.quit_requested;
                    s.quit_requested = false;
                    (
                        q,
                        s.panel_toggle_count,
                        s.f9_toggle_count,
                        s.price_check_count,
                        s.overlay_toggle_count,
                        s.macro_hideout_count,
                        s.macro_remaining_count,
                        s.macro_oos_count,
                    )
                }
                Err(_) => (
                    false,
                    self.panel_toggle_seen,
                    self.f9_seen,
                    self.price_seen,
                    self.overlay_toggle_seen,
                    self.macro_hideout_seen,
                    self.macro_remaining_seen,
                    self.macro_oos_seen,
                ),
            };

        if ov_count != self.overlay_toggle_seen {
            self.overlay_toggle_seen = ov_count;
            self.toggle_transparent_overlay();
        }
        if mh_count != self.macro_hideout_seen {
            self.macro_hideout_seen = mh_count;
            if let Err(e) = poe_tools::send_poe_chat_command("/hideout") {
                self.macro_status = format!("Hata: {e}");
            }
        }
        if mr_count != self.macro_remaining_seen {
            self.macro_remaining_seen = mr_count;
            if let Err(e) = poe_tools::send_poe_chat_command("/remaining") {
                self.macro_status = format!("Hata: {e}");
            }
        }
        if mo_count != self.macro_oos_seen {
            self.macro_oos_seen = mo_count;
            if let Err(e) = poe_tools::send_poe_chat_command("/oos") {
                self.macro_status = format!("Hata: {e}");
            }
        }

        if price_count != self.price_seen {
            self.price_seen = price_count;
            self.trigger_price_check();
        }

        if f9_count != self.f9_seen {
            self.f9_seen = f9_count;
            if !self.overlay_enabled {
                self.start_overlay();
            }
            let next = {
                let mut s = self.overlay_shared.lock().unwrap();
                let next = match s.manual_test_mode {
                    None => Some(ocr::AlertMode::Red),
                    Some(ocr::AlertMode::Red) => Some(ocr::AlertMode::Blue),
                    _ => None,
                };
                s.manual_test_mode = next;
                next
            };
            if let Some(m) = next {
                overlay::play_alert_sound(m);
            }
        }

        if f10_count != self.panel_toggle_seen {
            self.panel_toggle_seen = f10_count;
            let _ = ctx;
            if let Ok(mut hs) = self.hud_shared.lock() {
                hs.pob_visible = !hs.pob_visible;
                hs.active_league = self.league.clone();
                let vis = hs.pob_visible;
                drop(hs);
                hud_widgets::push_log(
                    &self.hud_shared,
                    if vis {
                        "F10 PoB & Trade penceresi açıldı"
                    } else {
                        "F10 PoB & Trade penceresi kapatıldı"
                    },
                );
            }
        }

        if quit {
            self.stop_overlay();
            if let Some(mut hh) = self.hud_handle.take() {
                hh.stop();
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn trigger_price_check(&mut self) {
        let league = if self.league.trim().is_empty() {
            "Standard".to_string()
        } else {
            self.league.trim().to_string()
        };
        let anchor = hud_widgets::cursor_pos();
        let hud = self.hud_shared.clone();
        std::thread::spawn(move || {
            let Some(txt) = price_check::copy_hovered_item_text() else {
                return;
            };
            let Some(item) = price_check::parse_ingame_item(&txt) else {
                // İmleç altında geçerli PoE 2 eşyası yoksa widget pasif/gizli kalır
                return;
            };
            let filters = price_check::build_mod_filter_options(&item);
            if let Ok(mut hs) = hud.lock() {
                hs.active_league = league.clone();
                hs.price_anchor = Some(anchor);
                hs.price_opened_at = Some(std::time::Instant::now());
                hs.price_item = Some(item.clone());
                hs.price_filters = filters.clone();
                hs.price_mods_collapsed = false;
                hs.price_result = None;
                hs.price_visible = true;
                hs.price_loading = true;
                hs.price_error = None;
            }
            let res = price_check::query_with_filters(&item, &filters, &league)
                .map_err(|e| format!("{e:#}"));
            if let Ok(mut hs) = hud.lock() {
                hs.price_loading = false;
                match res {
                    Ok(r) => {
                        let msg = format!("Fiyat (Ctrl+D): {} -> {} ilan", r.item_name, r.total);
                        hs.price_result = Some(r);
                        hs.price_error = None;
                        drop(hs);
                        hud_widgets::push_log(&hud, &msg);
                    }
                    Err(e) => {
                        let msg = format!("Fiyat hatası: {e}");
                        hs.price_error = Some(e);
                        drop(hs);
                        hud_widgets::push_log(&hud, &msg);
                    }
                }
            }
        });
    }

    fn poll_price_outcome(&mut self) {
        // Artık trigger_price_check doğrudan hud_shared'ı güncelliyor
        let _ = &self.price_rx;
    }

    fn poll_campaign_log(&mut self) {
        let ev = self.log_tailer.poll_events();
        if let Some(zone) = ev.latest_zone {
            self.run_timer.on_zone_entered(&zone);
        }
        if let Some((char_name, lvl)) = ev.latest_level_up {
            let active_skills = self
                .tabs
                .get(self.selected_tab)
                .filter(|t| !t.skills.is_empty())
                .map(|t| t.skills.as_slice())
                .unwrap_or(&self.skills);
            let tip = poe_tools::build_level_up_tip(
                lvl,
                &self.tree_keystones,
                &self.tree_notables,
                active_skills,
            );
            self.run_timer.current_level = Some((char_name, lvl));
            self.run_timer.level_tip = Some(tip.clone());
            hud_widgets::push_log(&self.hud_shared, &tip);
        }
        let quest_txt = self
            .overlay_shared
            .lock()
            .map(|s| s.active_quest_text.clone())
            .unwrap_or_default();
        if let Ok(mut hs) = self.hud_shared.lock() {
            if !quest_txt.is_empty() && hs.active_quest_text != quest_txt {
                hs.active_quest_text = quest_txt;
            }
        }
    }

    fn start_analysis(&mut self, append_mode: bool) {
        let code = self.pob_input.trim().to_string();
        if code.is_empty() {
            self.status = if append_mode {
                "Yeni varyant eklemek için üst kutuya PoB kodunu/linkini yapıştır.".to_string()
            } else {
                "Lütfen önce bir pobb.in linki veya PoB kodu yapıştır.".to_string()
            };
            return;
        }
        let custom_title = if append_mode {
            let title = self.variant_name.trim().to_string();
            self.variant_name.clear();
            if title.is_empty() {
                format!("Varyant {}", self.tabs.len() + 1)
            } else {
                title
            }
        } else {
            String::new()
        };
        let league = if self.league.trim().is_empty() {
            "Standard".to_string()
        } else {
            self.league.trim().to_string()
        };

        self.busy = true;
        self.status = "PoB ve PoE 2 Trade statları analiz ediliyor...".to_string();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let result = pob::analyze_pob(&code, &league).map_err(|e| format!("{e:#}"));
            let _ = tx.send(AnalysisOutcome {
                result,
                append_mode,
                custom_title,
            });
        });
    }

    fn poll_outcome(&mut self) {
        let Some(rx) = &self.rx else { return };
        match rx.try_recv() {
            Ok(outcome) => {
                self.rx = None;
                self.busy = false;
                self.on_analysis_done(outcome);
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.rx = None;
                self.busy = false;
                self.status = "Analiz işçisi beklenmedik şekilde kapandı.".to_string();
            }
        }
    }

    fn on_analysis_done(&mut self, outcome: AnalysisOutcome) {
        let data = match outcome.result {
            Ok(d) => d,
            Err(e) => {
                self.status = format!("Hata: {e}");
                return;
            }
        };

        if !outcome.append_mode {
            self.tabs.clear();
            self.jewels.clear();
            self.flasks.clear();
            self.charms.clear();
            self.skills.clear();
            self.summary = data.summary();
            self.tree_phases = data.tree_phases.clone();
            self.tree_keystones = data.tree_keystones.clone();
            self.tree_notables = data.tree_notables.clone();
            self.status = format!("Karakter: {}", self.summary);
            self.jewels = data.jewels.clone();
            self.flasks = data.flasks.clone();
            self.charms = data.charms.clone();
            self.skills = data.skills.clone();
            for v in data.variants {
                self.tabs.push(VariantTab::from(v));
            }
        } else {
            self.status = format!("'{}' varyantı eklendi! ({})", outcome.custom_title, data.summary());
            self.jewels.extend(data.jewels.clone());
            self.flasks.extend(data.flasks.clone());
            self.charms.extend(data.charms.clone());
            let single = data.variants.len() == 1;
            for v in data.variants {
                let title = if single {
                    outcome.custom_title.clone()
                } else {
                    format!("{} - {}", outcome.custom_title, v.name)
                };
                let mut tab = VariantTab::from(v);
                tab.title = title;
                self.tabs.push(tab);
            }
        }
        if self.selected_tab >= self.tabs.len() {
            self.selected_tab = self.tabs.len().saturating_sub(1);
        }
        // F10 yüzen PoB & Trade penceresiyle senkronla
        if let Ok(mut hs) = self.hud_shared.lock() {
            hs.pob_summary = self.summary.clone();
            hs.pob_min_80 = self.auto_min_80;
            hs.pob_variants = self
                .tabs
                .iter()
                .map(|t| {
                    let items = t
                        .items
                        .iter()
                        .map(|it| {
                            (
                                it.slot.clone(),
                                it.name.clone(),
                                it.trade_url.clone(),
                                it.trade_url_min80.clone(),
                            )
                        })
                        .collect();
                    (t.title.clone(), items)
                })
                .collect();
            hs.pob_variant_idx = self.selected_tab.min(hs.pob_variants.len().saturating_sub(1));
            hs.pob_scroll = 0;
        }
        hud_widgets::push_log(&self.hud_shared, &format!("PoB analiz edildi: {}", self.summary));
    }

    fn render_items(&mut self, ui: &mut egui::Ui, items: &[ItemEntry]) {
        if items.is_empty() {
            ui.label(egui::RichText::new("Bu kategoride eşya yok.").color(egui::Color32::from_rgb(0x77, 0x77, 0x77)));
            return;
        }
        for (idx, it) in items.iter().enumerate() {
            let color = if it.rarity == "UNIQUE" {
                egui::Color32::from_rgb(0xAF, 0x60, 0x25)
            } else {
                egui::Color32::from_rgb(0xFF, 0xFF, 0x77)
            };
            egui::Frame::new()
                .fill(egui::Color32::from_rgb(0x1B, 0x1B, 0x22))
                .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(0x3A, 0x32, 0x24)))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let name = format!("#{} [{}] {}", idx + 1, it.slot, it.name);
                        ui.label(egui::RichText::new(name).color(color).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Trade'de Ara").clicked() {
                                let url = if self.auto_min_80 {
                                    &it.trade_url_min80
                                } else {
                                    &it.trade_url
                                };
                                if let Err(e) = trade::open_url(url) {
                                    self.status = format!("Tarayıcı açılamadı: {e:#}");
                                }
                            }
                        });
                    });
                    if !it.base.is_empty() && it.base != it.name {
                        ui.label(
                            egui::RichText::new(&it.base)
                                .color(egui::Color32::from_rgb(0x99, 0x99, 0x99))
                                .small(),
                        );
                    }
                    for m in &it.mods_grouped {
                        ui.label(
                            egui::RichText::new(format!(" • {}{}", m.group.tag(), m.text))
                                .color(egui::Color32::from_rgb(0xBB, 0xBB, 0xBB))
                                .small(),
                        );
                    }
                });
            ui.add_space(6.0);
        }
    }

    fn render_skills(&self, ui: &mut egui::Ui, skills: &[SkillGroup]) {
        if skills.is_empty() {
            ui.label(
                egui::RichText::new("Bu varyant/PoB içinde aktif skill/support gem grubu bulunamadı.")
                    .color(egui::Color32::from_rgb(0x77, 0x77, 0x77)),
            );
            return;
        }
        for grp in skills {
            egui::Frame::new()
                .fill(egui::Color32::from_rgb(0x1B, 0x1B, 0x22))
                .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(0x3A, 0x32, 0x24)))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let title = if grp.label.is_empty() {
                        format!("[{}]", grp.slot)
                    } else {
                        format!("[{}] {}", grp.slot, grp.label)
                    };
                    ui.label(
                        egui::RichText::new(title)
                            .color(egui::Color32::from_rgb(0xE2, 0xC0, 0x7D))
                            .strong(),
                    );
                    for g in &grp.gems {
                        let (prefix, col) = if g.is_support {
                            ("  ↳ [Support]", egui::Color32::from_rgb(0x9A, 0xC5, 0xE8))
                        } else {
                            ("• [Skill]", egui::Color32::from_rgb(0x88, 0xE2, 0xA0))
                        };
                        let q_str = if g.quality != "0" && !g.quality.is_empty() {
                            format!(" (+{}% Q)", g.quality)
                        } else {
                            String::new()
                        };
                        ui.label(
                            egui::RichText::new(format!("{prefix} {} (Lv.{}{})", g.name, g.level, q_str))
                                .color(col)
                                .small(),
                        );
                    }
                });
            ui.add_space(6.0);
        }
    }

    fn render_extras(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new("Jewel, Flask, Charm ve Gem'ler")
                .color(egui::Color32::from_rgb(0xE2, 0xC0, 0x7D))
                .strong(),
        );
        let tab = self.tabs.get(self.selected_tab);
        let jewels = tab.filter(|t| !t.jewels.is_empty()).map(|t| t.jewels.clone()).unwrap_or_else(|| self.jewels.clone());
        let flasks = tab.filter(|t| !t.flasks.is_empty()).map(|t| t.flasks.clone()).unwrap_or_else(|| self.flasks.clone());
        let charms = tab.filter(|t| !t.charms.is_empty()).map(|t| t.charms.clone()).unwrap_or_else(|| self.charms.clone());
        let skills = tab.filter(|t| !t.skills.is_empty()).map(|t| t.skills.clone()).unwrap_or_else(|| self.skills.clone());

        ui.horizontal(|ui| {
            let labels = [
                format!("Jewel'ler ({})", jewels.len()),
                format!("Flask'lar ({})", flasks.len()),
                format!("Charm'lar ({})", charms.len()),
                format!("Gem'ler ({})", skills.len()),
            ];
            for (i, lbl) in labels.iter().enumerate() {
                if ui.selectable_label(self.selected_extra == i, lbl).clicked() {
                    self.selected_extra = i;
                }
            }
        });
        if self.selected_extra == 3 {
            self.render_skills(ui, &skills);
        } else {
            let list: Vec<ItemEntry> = match self.selected_extra {
                1 => flasks,
                2 => charms,
                _ => jewels,
            };
            self.render_items(ui, &list);
        }
    }

    fn render_panel(&mut self, ui: &mut egui::Ui, floating: bool) {
        if floating {
            ui.horizontal(|ui| {
                let drag = ui.add(
                    egui::Label::new(
                        egui::RichText::new("☰  Tut & sürükle")
                            .color(egui::Color32::from_rgb(0xE2, 0xC0, 0x7D)),
                    )
                    .sense(egui::Sense::click_and_drag()),
                );
                if drag.dragged() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Gizle (F10)").clicked() {
                        let ctx = ui.ctx().clone();
                        self.exit_floating(&ctx);
                    }
                });
            });
            ui.add_space(4.0);
        }

        // Üst Başlık: OQUS 3.1 + Tek Butonla Şeffaf Overlay + Edit Modu
        ui.horizontal_wrapped(|ui| {
            ui.heading(
                egui::RichText::new("OQUS 3.1")
                    .color(egui::Color32::from_rgb(0xE2, 0xC0, 0x7D))
                    .strong(),
            );
            ui.add_space(8.0);
            let ov_btn_txt = if self.overlay_enabled {
                if self.lang_en { "● Transparent Overlay: ON" } else { "● Şeffaf Overlay: AÇIK" }
            } else if self.lang_en {
                "○ Open Transparent Overlay"
            } else {
                "○ Şeffaf Overlay'i Aç"
            };
            let ov_fill = if self.overlay_enabled {
                egui::Color32::from_rgb(0x1E, 0x4D, 0x2B)
            } else {
                egui::Color32::from_rgb(0x3A, 0x2D, 0x1A)
            };
            if ui
                .add(egui::Button::new(egui::RichText::new(ov_btn_txt).strong()).fill(ov_fill))
                .clicked()
            {
                self.toggle_transparent_overlay();
            }

            let mut edit_on = self.hud_shared.lock().map(|h| h.edit_mode).unwrap_or(false);
            let edit_lbl = if edit_on {
                if self.lang_en { "✎ Edit Mode: ON" } else { "✎ Edit Modu: AÇIK" }
            } else if self.lang_en {
                "✎ Overlay Edit"
            } else {
                "✎ Overlay Edit"
            };
            let edit_fill = if edit_on {
                egui::Color32::from_rgb(0x1E, 0x42, 0x5E)
            } else {
                egui::Color32::from_rgb(0x25, 0x27, 0x30)
            };
            if ui
                .add(egui::Button::new(edit_lbl).fill(edit_fill))
                .clicked()
            {
                edit_on = !edit_on;
                if let Ok(mut hs) = self.hud_shared.lock() {
                    hs.edit_mode = edit_on;
                }
                let log_msg = if edit_on {
                    if self.lang_en { "Overlay Edit Mode enabled" } else { "Overlay Edit Modu açıldı (widget'ları sürükleyip konumlandır)" }
                } else if self.lang_en {
                    "Overlay Edit Mode disabled"
                } else {
                    "Overlay Edit Modu kapatıldı"
                };
                hud_widgets::push_log(&self.hud_shared, log_msg);
            }

            let lang_lbl = if self.lang_en { "🌐 EN" } else { "🌐 TR" };
            if ui.button(lang_lbl).clicked() {
                self.lang_en = !self.lang_en;
                if let Ok(mut hs) = self.hud_shared.lock() {
                    hs.lang_en = self.lang_en;
                }
                self.save_current_config();
            }
        });
        ui.add_space(6.0);

        let avail_h = ui.available_height().max(400.0);
        let left_w = if floating { 180.0 } else { 215.0 };

        ui.horizontal_top(|ui| {
            // SOL PANEL: Özellik kutucukları (dikey sütun)
            ui.vertical(|ui| {
                ui.set_width(left_w);
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(0x16, 0x17, 0x1D))
                    .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(0x3E, 0x38, 0x2B)))
                    .corner_radius(egui::CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(left_w - 16.0);
                            ui.set_min_height((avail_h - 24.0).max(340.0));
                            let items = if self.lang_en {
                                [
                                    ("OVERVIEW", "Status & Quick Test"),
                                    ("OVERLAY", "Transparent HUD & Edit"),
                                    ("LIFE / MANA", "Life · Shield · Mana"),
                                    ("CAMPAIGN HUD", "Quests & Guide Arrows"),
                                    ("MINI-MAP", "Layouts · Zoom · Learn"),
                                    ("TRADE & PoB", "Ctrl+D · F10 Build"),
                                    ("POE TOOLS", "Waystone · Craft · Macro"),
                                    ("HOTKEYS", "Keybinds & User Guide"),
                                ]
                            } else {
                                [
                                    ("ÖZELLİKLER", "Genel Bakış & Test"),
                                    ("OVERLAY", "Şeffaf Ekran & Edit"),
                                    ("CAN / MANA", "Life · Shield · Mana"),
                                    ("CAMPAIGN HUD", "Görev & Yön Okları"),
                                    ("MINI-MAP", "Şablon · Zoom · Öğren"),
                                    ("TRADE & PoB", "Ctrl+D · F10 Build"),
                                    ("POE ARAÇLARI", "Waystone · Craft · Macro"),
                                    ("KISAYOLLAR", "Tuş Ayarı & Rehber"),
                                ]
                            };
                            for (idx, (title, sub)) in items.iter().enumerate() {
                                let selected = self.selected_feature == idx;
                                let fill = if selected {
                                    egui::Color32::from_rgb(0x2D, 0x26, 0x1B)
                                } else {
                                    egui::Color32::from_rgb(0x1E, 0x20, 0x28)
                                };
                                let stroke = if selected {
                                    egui::Color32::from_rgb(0xE2, 0xC0, 0x7D)
                                } else {
                                    egui::Color32::from_rgb(0x35, 0x38, 0x44)
                                };
                                let resp = egui::Frame::new()
                                    .fill(fill)
                                    .stroke(egui::Stroke::new(if selected { 1.5_f32 } else { 1.0_f32 }, stroke))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.vertical(|ui| {
                                            ui.set_width(ui.available_width());
                                            ui.label(
                                                egui::RichText::new(*title)
                                                    .color(if selected {
                                                        egui::Color32::from_rgb(0xE2, 0xC0, 0x7D)
                                                    } else {
                                                        egui::Color32::from_rgb(0xE0, 0xE2, 0xE8)
                                                    })
                                                    .strong(),
                                            );
                                            ui.label(
                                                egui::RichText::new(*sub)
                                                    .small()
                                                    .color(egui::Color32::from_rgb(0x95, 0x99, 0xA6)),
                                            );
                                        });
                                    })
                                    .response
                                    .interact(egui::Sense::click());
                                if resp.clicked() {
                                    self.selected_feature = idx;
                                }
                                ui.add_space(6.0);
                            }
                        });
                    });
            });

            ui.add_space(8.0);

            // SAĞ TARAF: Üstte seçili özellik detayı + altta ÖNEMLİ LOGLAR
            let right_w = ui.available_width().max(260.0);
            ui.vertical(|ui| {
                ui.set_width(right_w);
                let top_h = (avail_h * 0.68).max(230.0);
                let log_h = (avail_h - top_h - 22.0).max(110.0);

                // SAĞ ÜST: Tıklanılan özelliğe dair bilgiler ve kontroller
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(0x16, 0x17, 0x1D))
                    .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(0x3E, 0x38, 0x2B)))
                    .corner_radius(egui::CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(right_w - 22.0);
                            ui.set_min_height(top_h);
                            egui::ScrollArea::vertical()
                                .id_salt("feature_detail_scroll")
                                .max_height(top_h - 8.0)
                                .show(ui, |ui| {
                                    self.render_feature_detail(ui, floating);
                                });
                        });
                    });

                ui.add_space(8.0);

                // SAĞ ALT: ÖNEMLİ LOGLAR
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(0x13, 0x14, 0x19))
                    .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(0x35, 0x38, 0x44)))
                    .corner_radius(egui::CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(right_w - 18.0);
                            ui.set_min_height(log_h);
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(if self.lang_en { "IMPORTANT LOGS" } else { "ÖNEMLİ LOGLAR" })
                                        .color(egui::Color32::from_rgb(0xE2, 0xC0, 0x7D))
                                        .strong(),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button(if self.lang_en { "Clear" } else { "Temizle" }).clicked() {
                                        if let Ok(mut hs) = self.hud_shared.lock() {
                                            hs.logs.clear();
                                        }
                                    }
                                });
                            });
                            ui.separator();
                            let logs = self
                                .hud_shared
                                .lock()
                                .map(|hs| hs.logs.clone())
                                .unwrap_or_default();
                            egui::ScrollArea::vertical()
                                .id_salt("important_logs_scroll")
                                .max_height((log_h - 36.0).max(60.0))
                                .stick_to_bottom(true)
                                .show(ui, |ui| {
                                    if logs.is_empty() {
                                        ui.label(
                                            egui::RichText::new(if self.lang_en {
                                                "No logs yet. Zone changes, layout locks, price checks and alerts appear here."
                                            } else {
                                                "Henüz kayıt yok. Bölge değişimi, layout kilidi, fiyat sorgusu ve uyarılar burada görünür."
                                            })
                                            .small()
                                            .color(egui::Color32::from_rgb(0x78, 0x7C, 0x88)),
                                        );
                                    } else {
                                        for line in &logs {
                                            ui.label(
                                                egui::RichText::new(line)
                                                    .small()
                                                    .color(egui::Color32::from_rgb(0xC8, 0xCE, 0xDC)),
                                            );
                                        }
                                    }
                                });
                        });
                    });
            });
        });
    }

    fn render_feature_detail(&mut self, ui: &mut egui::Ui, floating: bool) {
        let en = self.lang_en;
        match self.selected_feature {
            0 => {
                ui.heading(egui::RichText::new(if en { "Overview & Quick Test" } else { "Genel Özellikler & Hızlı Test" }).color(egui::Color32::from_rgb(0xE2, 0xC0, 0x7D)));
                ui.label(if en {
                    "OQUS 3.1 provides transparent in-game alerts, auto mini-map layout matching, speedrun quest tracking, and instant price checking."
                } else {
                    "OQUS 3.1, PoE 2 oynarken ekran üzerinde şeffaf uyarılar, otomatik mini-map, speedrun görev takibi ve anlık fiyat kontrolü sunar."
                });
                ui.add_space(6.0);
                ui.label(if en {
                    "• Click 'Open Transparent Overlay' at the top to launch all HUD widgets."
                } else {
                    "• Üstteki 'Şeffaf Overlay'i Aç' butonuyla tüm şeffaf katmanları tek tıkla başlatabilirsin."
                });
                ui.label(if en {
                    "• Use 'Overlay Edit' to show and drag Campaign & Mini-Map boxes even while in town."
                } else {
                    "• 'Overlay Edit' ile kasabadayken bile Campaign & Mini-Map kutularını görünür yapıp sürükleyebilirsin."
                });
                ui.label(if en {
                    "• Hotkeys: F9 (Alert Test) · F10 (Build & Trade) · Ctrl+D (Price Check) · F12 (Quit)."
                } else {
                    "• Kısayollar: F9 (Uyarı Testi) · F10 (Yüzen Panel) · Ctrl+D (İtem Fiyat) · F12 (Kapat)."
                });
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button(if en { "F9 Alert Test" } else { "F9 Uyarı Testi" }).clicked() {
                        if let Ok(mut s) = self.overlay_shared.lock() {
                            s.f9_toggle_count = s.f9_toggle_count.wrapping_add(1);
                        }
                        hud_widgets::push_log(&self.hud_shared, if en { "Manual F9 alert test triggered" } else { "Manuel F9 uyarı testi tetiklendi" });
                    }
                    if ui.button(if en { "Toggle Transparent Overlay" } else { "Şeffaf Overlay Aç/Kapa" }).clicked() {
                        self.toggle_transparent_overlay();
                    }
                });
                ui.add_space(8.0);
                ui.separator();
                ui.label(
                    egui::RichText::new(if en {
                        "How to Use All Features"
                    } else {
                        "Tüm Özellikler Nasıl Kullanılır?"
                    })
                    .color(egui::Color32::from_rgb(0xE2, 0xC0, 0x7D))
                    .strong(),
                );
                let overview_guides = if en {
                    [
                        ("Transparent Overlay & Edit", "Click 'Open Transparent Overlay' (or Alt+O) to show the HUD over PoE 2. Enable 'Overlay Edit' to drag widgets anywhere."),
                        ("Life / Shield / Mana Alert", "Reads Life+ES and Mana via OCR; flashes screen border + plays sound if below your % threshold (test with F9)."),
                        ("Campaign HUD & Guide Arrows", "Watches Client.txt for zone changes, highlights speedrun/passive quests, and draws directional arrows toward objectives."),
                        ("Mini-Map & Zoom / Learn", "Matches corner minimap to full zone layouts within ~12s; supports manual layout lock, 0.75x–2.2x zoom, and Learn mode."),
                        ("Trade & PoB (F10 / Ctrl+D)", "Analyzes pobb.in, PoB codes, or saved build_html/ files per variant (incl. Jewels/Gems/Uniques). Hover an item in-game + Ctrl+D for live prices."),
                        ("Waystone & Regex", "Ctrl+C a Waystone in-game and click 'Analyze Waystone from Clipboard' to flag lethal mods; build & copy Stash/Vendor regex."),
                        ("Compare Item", "Select a slot from your loaded PoB build, Ctrl+C a candidate item in-game, and click 'Read Clipboard & Compare' for +/- stat deltas."),
                        ("Macro & Stash Value", "Send /hideout (F5), /remaining (F6), /oos (F7), or /exit in one click; paste currency text to calculate total Exalted/Divine value."),
                        ("Map Timer, Level-Up & Filter", "Auto-tracks map run times & level-ups from Client.txt, logs drops, and scans Documents\\My Games\\Path of Exile 2 for .filter files."),
                        ("Atlas & Craft Guide", "Quick cheat sheets for Sekhemas, Chaos, Breach, Ritual, Citadels + PoE 2 Essence/Omen crafting steps."),
                        ("Hotkeys & Language", "Customize all keybinds in the HOTKEYS tab and switch TR / EN anytime from the top bar."),
                    ]
                } else {
                    [
                        ("Şeffaf Overlay & Edit", "Üstteki 'Şeffaf Overlay'i Aç' (veya Alt+O) ile HUD'u oyun üstüne aç; 'Overlay Edit' ile kutuları istediğin yere sürükle."),
                        ("Can / Shield / Mana Uyarı", "Can+ES ve Mana değerlerini OCR ile okur; belirlediğin % eşiğinin altına düşünce kenar uyarısı + ses verir (F9 ile test et)."),
                        ("Campaign HUD & Yön Okları", "Client.txt üzerinden bölgeyi izler, sadece speedrun/pasif puan görevlerini ve hedefe yönlendiren okları gösterir."),
                        ("Mini-Map & Zoom / Öğren", "Köşe minimap'i ~12 sn içinde tam harita şablonuyla eşleştirir; manuel seçim, 0.75x–2.2x zoom ve Öğren modu sunar."),
                        ("Trade & PoB (F10 / Ctrl+D)", "pobb.in, PoB kodu veya build_html/ dosyalarını varyantlara göre çözer (Jewel/Gem/Unique dahil). Oyun içinde eşya üstünde Ctrl+D ile fiyat bakar."),
                        ("Waystone & Regex", "Oyunda Waystone'a Ctrl+C yapıp 'Panodan Waystone Analiz Et' ile tehlikeli modları gör; Stash/Vendor Regex üretip kopyala."),
                        ("Eşya Kıyasla", "Build'den bir slot seç, oyunda/Trade'de yeni eşyaya Ctrl+C yapıp 'Panodan Oku & Kıyasla' ile +/- stat farklarını gör."),
                        ("Makro & Stash Değeri", "Tek tık veya F5/F6/F7 ile /hideout, /remaining, /oos gönder; kopyalanan currency metninden Exalted/Divine toplamını hesapla."),
                        ("Zamanlayıcı, Seviye & Filter", "Client.txt ile harita süresini ve seviye atlamayı otomatik izler, drop notu tutar ve .filter dosyalarını tarar."),
                        ("Atlas & Craft Rehberi", "Sekhemas, Chaos, Breach, Ritual, Citadel ipuçları ile PoE 2 Essence/Omen crafting adımlarını gösterir."),
                        ("Kısayollar & Dil", "KISAYOLLAR sekmesinden tüm tuşları özelleştirebilir, üst çubuktan istediğin zaman TR / EN geçişi yapabilirsin."),
                    ]
                };
                for (title, desc) in overview_guides {
                    ui.label(
                        egui::RichText::new(format!("• {title}: {desc}"))
                            .small()
                            .color(egui::Color32::from_rgb(0xC8, 0xCC, 0xD8)),
                    );
                }
            }
            1 => {
                ui.heading(egui::RichText::new(if en { "Overlay & Edit Controls" } else { "Overlay & Edit Yönetimi" }).color(egui::Color32::from_rgb(0xE2, 0xC0, 0x7D)));
                ui.label(if en {
                    "Controls transparent click-through HUD layers over the game. Enable Edit Mode to reveal and drag widget frames."
                } else {
                    "Ne işe yarar: Oyun ekranı üzerinde şeffaf, tıklama geçiren katmanları tek merkezden yönetir. Edit Modu açıldığında kutular mavi çerçeveyle görünür olur ve sürüklenebilir."
                });
                ui.add_space(6.0);
                let mut start_ov_for_arrows = false;
                if let Ok(mut hs) = self.hud_shared.lock() {
                    ui.checkbox(&mut hs.edit_mode, if en { "Edit Mode (Force show & drag widgets)" } else { "Edit Modu (Widget'ları zorla göster ve sürükle)" });
                    ui.checkbox(&mut hs.campaign_visible, if en { "Campaign HUD (Quest Tracking)" } else { "Campaign HUD (Görev Takibi)" });
                    ui.checkbox(&mut hs.minimap_visible, if en { "Mini-Map (Auto Layout)" } else { "Mini-Map (Otomatik Şablon)" });
                    if ui.checkbox(&mut hs.guide_arrows_enabled, if en { "On-Screen Guide Arrows" } else { "Ekranda Yön Okları" }).changed() && hs.guide_arrows_enabled {
                        start_ov_for_arrows = true;
                    }
                }
                if start_ov_for_arrows && !self.overlay_enabled {
                    self.start_overlay();
                }
            }
            2 => {
                ui.heading(egui::RichText::new(if en { "Life / Shield / Mana OCR Alert" } else { "Can / Shield / Mana OCR Uyarı" }).color(egui::Color32::from_rgb(0xE2, 0xC0, 0x7D)));
                ui.label(if en {
                    "Reads bottom-left Life/Shield and bottom-right Mana. Ward/Rage/Spirit are ignored; triggers visual border + sound below your % threshold."
                } else {
                    "Ne işe yarar: Sol alttaki Life/Shield ve sağ alttaki Mana değerlerini okur. Ward, Rage, Spirit gibi ikincil değerler kesinlikle yoksayılır; Life+Shield toplamı veya Mana belirlenen % eşiğinin altına inerse sesli/görsel uyarı verir."
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if let Ok(mut s) = self.overlay_shared.lock() {
                        ui.label(if en { "Alert Threshold %:" } else { "Uyarı Eşiği %:" });
                        ui.add(egui::DragValue::new(&mut s.alert_threshold_pct).range(10..=90).suffix("%"));
                        let snd_lbl = if s.sound_enabled {
                            if en { "🔊 Sound ON" } else { "🔊 Ses Açık" }
                        } else if en {
                            "🔇 Sound OFF"
                        } else {
                            "🔇 Ses Kapalı"
                        };
                        if ui.button(snd_lbl).clicked() {
                            s.sound_enabled = !s.sound_enabled;
                        }
                    }
                });
                let status_txt = self.overlay_shared.lock().map(|s| s.status_text.clone()).unwrap_or_default();
                ui.label(egui::RichText::new(format!("{}: {status_txt}", if en { "Live Reading" } else { "Canlı Okuma" })).color(egui::Color32::from_rgb(0x9A, 0xE2, 0xA8)));
                match overlay::find_tesseract() {
                    Some(p) => ui.label(egui::RichText::new(format!("Tesseract: {}", p.display())).small().color(egui::Color32::from_rgb(0x88, 0x88, 0x88))),
                    None => ui.label(egui::RichText::new(if en { "Tesseract not found! winget install UB-Mannheim.TesseractOCR" } else { "Tesseract bulunamadı! winget install UB-Mannheim.TesseractOCR" }).small().color(egui::Color32::from_rgb(0xFF, 0x77, 0x77))),
                };
            }
            3 => {
                ui.heading(egui::RichText::new(if en { "Campaign HUD & Quest Tracking" } else { "Campaign HUD & Görev Takibi" }).color(egui::Color32::from_rgb(0xE2, 0xC0, 0x7D)));
                ui.label(if en {
                    "Watches Client.txt for zone changes and reads the right-side quest tracker to highlight speedrun & passive-skill quests."
                } else {
                    "Ne işe yarar: Client.txt üzerinden girdiğin bölgeyi izler, sağdaki oyun görev listesini OCR ile okuyup yalnızca speedrun ve pasif puan görevlerini öne çıkarır."
                });
                ui.add_space(6.0);
                if let Ok(mut hs) = self.hud_shared.lock() {
                    ui.checkbox(&mut hs.campaign_visible, if en { "Show Campaign HUD" } else { "Campaign HUD Göster" });
                    ui.checkbox(&mut hs.guide_arrows_enabled, if en { "Guide Arrows Enabled" } else { "Yön Okları Aktif" });
                    ui.label(egui::RichText::new(format!("{}: {}", if en { "Current Zone" } else { "Güncel Bölge" }, hs.current_zone)).color(egui::Color32::from_rgb(0xE2, 0xC0, 0x7D)));
                }
                ui.horizontal(|ui| {
                    ui.label("Client.txt:");
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.client_log_path)
                            .hint_text(if en { "Path to PoE2 logs\\Client.txt..." } else { "PoE2 logs\\Client.txt yolu..." })
                            .desired_width(if floating { 220.0 } else { 360.0 }),
                    );
                    if resp.changed() {
                        let p = self.client_log_path.trim();
                        let opt = if p.is_empty() { None } else { Some(std::path::PathBuf::from(p)) };
                        self.log_tailer.set_path(opt.clone());
                        if let Ok(mut hs) = self.hud_shared.lock() {
                            hs.client_log_path = opt;
                        }
                    }
                });
            }
            4 => {
                ui.heading(egui::RichText::new(if en { "Mini-Map, Zoom & Learning" } else { "Mini-Map & Zoom / Öğrenme" }).color(egui::Color32::from_rgb(0xE2, 0xC0, 0x7D)));
                ui.label(if en {
                    "Scores the corner minimap and locks onto the best-matching full layout within 12–15s. Scroll wheel zooms 0.75x–2.2x; right-click pans."
                } else {
                    "Ne işe yarar: Köşe minimap'ini sürekli puanlayarak en geç 12–15 sn içinde en yüksek puanlı şablonu seçer. Mouse Wheel Up/Down ile 0.75x (uzaklaştırma) – 2.2x arası zoom yapabilir, sağ tıkla odaklayabilirsin."
                });
                ui.add_space(6.0);
                if let Ok(mut hs) = self.hud_shared.lock() {
                    ui.checkbox(&mut hs.minimap_visible, if en { "Show Mini-Map" } else { "Mini-Map Göster" });
                    ui.horizontal_wrapped(|ui| {
                        ui.label("HUD Zoom:");
                        for (zi, zlbl) in [(0, if en { "0.75x (Out)" } else { "0.75x (Uzak)" }), (1, "1.0x"), (2, "1.5x"), (3, "2.2x")] {
                            if ui.selectable_label(hs.minimap_zoom == zi, zlbl).clicked() {
                                hs.minimap_zoom = zi;
                                if zi <= 1 {
                                    hs.minimap_pan = (0.5, 0.5);
                                }
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(if en { "Corner Capture:" } else { "Köşe Yakalama:" });
                        for (ci, clbl) in [(0, if en { "Tight" } else { "Dar" }), (1, "Normal"), (2, if en { "Wide (Zoom-Out)" } else { "Geniş (Zoom-Out)" })] {
                            if ui.selectable_label(hs.minimap_capture_mode == ci, clbl).clicked() {
                                hs.minimap_capture_mode = ci;
                            }
                        }
                    });
                    ui.label(egui::RichText::new(format!(
                        "{}: {} · {}: {} · {}: %{} · {}: {}",
                        if en { "Zone" } else { "Bölge" },
                        hs.current_zone,
                        if en { "Active Layout" } else { "Aktif Şablon" },
                        hs.active_layout_file.as_deref().unwrap_or(if en { "Waiting / Polygon" } else { "Bekleniyor / Poligon" }),
                        if en { "Score" } else { "Puan" },
                        (hs.layout_score * 100.0).round() as i32,
                        if en { "Mode" } else { "Mod" },
                        if hs.manual_layout_locked { if en { "Manual Locked" } else { "Manuel Kilitli" } } else if en { "Auto" } else { "Otomatik" }
                    )).small().color(egui::Color32::from_rgb(0xE2, 0xC0, 0x7D)));

                    ui.add_space(6.0);
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new(if en { "Zone Layouts (Ranked):" } else { "Harita Layoutları (Puan Sıralı):" }).strong());
                        let auto_lbl = if hs.manual_layout_locked {
                            if en { "🔄 Return to Auto Layout" } else { "🔄 Otomatik Layout'a Dön" }
                        } else if en {
                            "✓ Auto Mode Active"
                        } else {
                            "✓ Otomatik Mod Aktif"
                        };
                        if ui.add_enabled(hs.manual_layout_locked, egui::Button::new(auto_lbl)).clicked() {
                            hs.manual_layout_locked = false;
                            hs.user_overrode_orientation = false;
                            if let Some((best_idx, best_file, best_sc)) = hs.scored_layouts.first().cloned() {
                                hs.layout_index = best_idx;
                                hs.active_layout_file = Some(best_file);
                                hs.layout_score = best_sc;
                                hs.layout_confident = true;
                            }
                        }
                        if ui.button("↻ 90°").clicked() {
                            hs.layout_rotation = (hs.layout_rotation + 1) % 4;
                            hs.user_overrode_orientation = true;
                        }
                        if ui.button(if en { "⇄ Flip" } else { "⇄ Çevir" }).clicked() {
                            hs.layout_flip_x = !hs.layout_flip_x;
                            hs.user_overrode_orientation = true;
                        }
                        if ui.button(if en { "Reset Orient" } else { "Yön Sıfırla" }).clicked() {
                            hs.layout_rotation = 0;
                            hs.layout_flip_x = false;
                            hs.user_overrode_orientation = false;
                        }
                    });

                    let mut manual_log: Option<String> = None;
                    if hs.scored_layouts.is_empty() {
                        ui.label(
                            egui::RichText::new(if en {
                                "No scored templates for this zone yet (populates once outside town)."
                            } else {
                                "Bu bölge için henüz puanlanan şablon yok (kasaba dışında haritaya girince listelenir)."
                            })
                            .small()
                            .color(egui::Color32::from_rgb(0x8E, 0x93, 0xA2)),
                        );
                    } else {
                        let list = hs.scored_layouts.clone();
                        for (rank, (t_idx, fname, sc)) in list.iter().enumerate() {
                            let is_active = hs.active_layout_file.as_deref() == Some(fname.as_str());
                            let pct = (sc * 100.0).round() as i32;
                            let row_txt = format!("#{} · {} · {}: %{}", rank + 1, fname, if en { "Match" } else { "Benzerlik" }, pct);
                            let btn_txt = if is_active { if en { "✓ Selected" } else { "✓ Seçili" } } else if en { "Select" } else { "Seç" };
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(row_txt).color(if is_active {
                                        egui::Color32::from_rgb(0x78, 0xE1, 0x91)
                                    } else {
                                        egui::Color32::from_rgb(0xD2, 0xD6, 0xE0)
                                    }),
                                );
                                if ui.add_enabled(!is_active, egui::Button::new(btn_txt)).clicked() {
                                    hs.active_layout_file = Some(fname.clone());
                                    hs.layout_index = *t_idx;
                                    hs.layout_score = *sc;
                                    hs.layout_confident = true;
                                    hs.manual_layout_locked = true;
                                    manual_log = Some(format!("Manuel layout seçildi & öğrenildi: {fname} (%{pct})"));
                                    if let Some(aid) = layout_assets::zone_to_area_id(&hs.current_zone) {
                                        let aid_s = aid.to_string();
                                        let fn_s = fname.clone();
                                        let rot = hs.layout_rotation;
                                        let flip = hs.layout_flip_x;
                                        let cap_m = hs.minimap_capture_mode;
                                        std::thread::spawn(move || {
                                            if let Ok(mm) = capture::capture_corner_minimap_mode(cap_m) {
                                                let _ = layout_assets::record_user_layout_preference(&aid_s, &fn_s, rot, flip, &mm);
                                            }
                                        });
                                    }
                                }
                            });
                        }
                    }
                    if let Some(msg) = manual_log {
                        drop(hs);
                        hud_widgets::push_log(&self.hud_shared, &msg);
                    }
                }
            }
            5 => {
                self.render_trade_pob_tab(ui, floating);
            }
            6 => {
                self.render_poe_tools_tab(ui);
            }
            _ => {
                self.render_hotkeys_tab(ui);
            }
        }
    }

    fn render_hotkeys_tab(&mut self, ui: &mut egui::Ui) {
        let en = self.lang_en;
        ui.label(
            egui::RichText::new(if en { "Hotkey Management" } else { "Kısayol Tuşları Yönetimi" })
                .color(egui::Color32::from_rgb(0xE2, 0xC0, 0x7D))
                .strong(),
        );
        ui.label(
            egui::RichText::new(if en {
                "Format: F10, Ctrl+D, Alt+O, F5 or 'None' to disable, then click Save."
            } else {
                "Örnek format: F10, Ctrl+D, Alt+O, F5 veya devre dışı için 'Yok' yazıp Kaydet'e bas."
            })
            .small()
            .color(egui::Color32::from_rgb(0x9A, 0x9F, 0xAE)),
        );
        ui.add_space(6.0);

        let mut rows: [(&str, &mut String); 8] = if en {
            [
                ("F10 Build & Trade Window", &mut self.hotkeys.pob_trade),
                ("In-Game Item Price Check", &mut self.hotkeys.price_check),
                ("Toggle Transparent Overlay", &mut self.hotkeys.overlay_toggle),
                ("Life / Mana Alert Test", &mut self.hotkeys.ocr_test),
                ("Quit Application", &mut self.hotkeys.quit_app),
                ("Macro: /hideout", &mut self.hotkeys.macro_hideout),
                ("Macro: /remaining", &mut self.hotkeys.macro_remaining),
                ("Macro: /oos", &mut self.hotkeys.macro_oos),
            ]
        } else {
            [
                ("F10 Build & Trade Penceresi", &mut self.hotkeys.pob_trade),
                ("Eşya Fiyat Kontrolü (Oyun içi)", &mut self.hotkeys.price_check),
                ("Şeffaf Overlay Aç / Kapat", &mut self.hotkeys.overlay_toggle),
                ("Can / Mana Uyarı Testi", &mut self.hotkeys.ocr_test),
                ("Uygulamayı Kapat", &mut self.hotkeys.quit_app),
                ("Makro: /hideout", &mut self.hotkeys.macro_hideout),
                ("Makro: /remaining", &mut self.hotkeys.macro_remaining),
                ("Makro: /oos", &mut self.hotkeys.macro_oos),
            ]
        };
        egui::Grid::new("hotkeys_grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                for (lbl, val) in rows.iter_mut() {
                    ui.label(*lbl);
                    ui.add(egui::TextEdit::singleline(*val).desired_width(110.0));
                    ui.end_row();
                }
            });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(if en { "Save Hotkeys" } else { "Kısayolları Kaydet" }).clicked() {
                if let Ok(mut os) = self.overlay_shared.lock() {
                    os.hotkeys = self.hotkeys.clone();
                }
                self.save_current_config();
                self.hotkey_status = if en {
                    "Hotkeys saved and active.".to_string()
                } else {
                    "Kısayollar kaydedildi ve aktif edildi.".to_string()
                };
            }
            if ui.button(if en { "Reset Defaults" } else { "Varsayılana Dön" }).clicked() {
                self.hotkeys = config::HotkeyConfig::default();
                if let Ok(mut os) = self.overlay_shared.lock() {
                    os.hotkeys = self.hotkeys.clone();
                }
                self.save_current_config();
                self.hotkey_status = if en {
                    "Default hotkeys restored.".to_string()
                } else {
                    "Varsayılan kısayollar yüklendi.".to_string()
                };
            }
        });
        if !self.hotkey_status.is_empty() {
            ui.label(
                egui::RichText::new(&self.hotkey_status)
                    .small()
                    .color(egui::Color32::from_rgb(0x78, 0xE1, 0x91)),
            );
        }

        ui.add_space(8.0);
        ui.separator();
        ui.label(
            egui::RichText::new(if en {
                "How to Use Every Tab (Quick Summary)"
            } else {
                "Tüm Sekmeler Nasıl Kullanılır? (Hızlı Özet)"
            })
            .color(egui::Color32::from_rgb(0xE2, 0xC0, 0x7D))
            .strong(),
        );
        let guide_items = if en {
            [
                ("OVERLAY", "Toggle the transparent in-game HUD via the top button (or hotkey); use 'Overlay Edit' to drag widgets."),
                ("LIFE / MANA", "Alerts with screen-edge flash + sound when Life+ES or Mana drops below your % threshold."),
                ("CAMPAIGN HUD", "Tracks Client.txt zone changes, speedrun quest order, and on-screen directional arrows."),
                ("MINI-MAP", "Matches the corner minimap to full zone layouts; includes manual override, zoom, and learn mode."),
                ("TRADE & PoB", "Parses pobb.in, PoB codes, or saved build_html/ files; press Ctrl+D in-game to price-check items."),
                ("Waystone & Regex", "Ctrl+C a Waystone in-game and click Analyze to flag lethal mods; generate Stash/Vendor regex."),
                ("Compare Item", "Compare a Ctrl+C candidate item against your active PoB slot to see Life/ES/Res/Speed deltas."),
                ("Atlas & Craft", "Quick cheat sheets for Sekhemas, Chaos, Breach, Ritual, Citadels + PoE 2 Essence/Omen crafting steps."),
                ("Loot Filter", "Scans Documents\\My Games\\Path of Exile 2 for .filter files, opens the folder, and tests alert sounds."),
                ("Macro & Stash", "Sends /hideout, /remaining, /oos, /exit in one click/key; estimates Exalted/Divine value from clipboard."),
                ("Timer & Level", "Measures map run durations via Client.txt, logs drops, and shows passive/gem tips on level-up."),
            ]
        } else {
            [
                ("OVERLAY", "Üstteki 'Şeffaf Overlay'i Aç' butonuyla (veya kısayoluyla) şeffaf HUD'u açar; 'Overlay Edit' ile kutuları sürükleyip konumlandırırsın."),
                ("CAN / MANA", "Can+ES veya Mana belirlediğin % eşiğinin altına düşünce ekran kenarında uyarı çerçevesi ve ses verir."),
                ("CAMPAIGN HUD", "Client.txt üzerinden bulunduğun bölgeyi izler, speedrun görev sırasını ve ekrandaki yön oklarını gösterir."),
                ("MINI-MAP", "Sağ üstteki mini-map'i tarayıp tam şablonu tahmin eder; pusula ve zoom/öğrenme seçeneklerini sunar."),
                ("TRADE & PoB", "pobb.in, PoB kodu veya build_html/ klasöründeki HTML'i analiz eder; oyun içinde eşyaya Ctrl+D ile canlı fiyat bakar."),
                ("Waystone & Regex", "Waystone'a Ctrl+C yapıp panodan okutarak tehlikeli modları gör; Stash/Vendor için otomatik Regex kopyala."),
                ("Eşya Kıyasla", "Build'indeki seçili slot eşyasıyla oyunda Ctrl+C yaptığın yeni eşyanın Life/ES/Res/Hız farkını kıyaslar."),
                ("Atlas & Boss / Crafting", "Sekhemas, Chaos, Breach, Ritual, Citadel ipuçları ile PoE 2 Essence/Omen crafting sırasını özetler."),
                ("Loot Filter", "Documents\\My Games\\Path of Exile 2 içindeki .filter dosyalarını listeler, klasörü açar ve ses testi yapar."),
                ("Makro & Stash", "Tek tık veya kısayolla /hideout, /remaining, /oos gönderir; kopyalanan currency metninden Exalted/Divine değerini hesaplar."),
                ("Zamanlayıcı & Seviye", "Harita giriş-çıkış süresini otomatik ölçer, drop notu tutar ve seviye atlayınca sıradaki pasif/gem hatırlatması verir."),
            ]
        };
        for (title, desc) in guide_items {
            ui.label(
                egui::RichText::new(format!("• {title}: {desc}"))
                    .small()
                    .color(egui::Color32::from_rgb(0xC8, 0xCC, 0xD8)),
            );
        }
    }

    fn render_poe_tools_tab(&mut self, ui: &mut egui::Ui) {
        let en = self.lang_en;
        ui.label(
            egui::RichText::new(if en {
                "PoE 2 Companion Tools"
            } else {
                "PoE 2 Yardımcı Araçlar (Basit Görünüm)"
            })
            .color(egui::Color32::from_rgb(0xE2, 0xC0, 0x7D))
            .strong(),
        );
        ui.add_space(4.0);
        let subtabs = if en {
            [
                "Waystone & Item",
                "Macro & Stash",
                "Timer & Filter",
                "Atlas & Craft Guide",
            ]
        } else {
            [
                "Waystone & Eşya",
                "Makro & Stash",
                "Zamanlayıcı & Filter",
                "Atlas & Craft Rehber",
            ]
        };
        ui.horizontal_wrapped(|ui| {
            for (idx, lbl) in subtabs.iter().enumerate() {
                if ui.selectable_label(self.tools_subtab == idx, *lbl).clicked() {
                    self.tools_subtab = idx;
                    if idx == 2 && self.loot_filters.is_empty() {
                        let (dir, list) = poe_tools::scan_poe2_filters();
                        self.loot_filter_dir = dir.display().to_string();
                        self.loot_filters = list;
                    }
                }
            }
        });
        ui.separator();

        match self.tools_subtab {
            0 => {
                ui.label(egui::RichText::new(if en { "1) Waystone Danger Check & Regex" } else { "1) Waystone Tehlike Analizi & Regex" }).strong());
                ui.horizontal(|ui| {
                    if ui.button(if en { "Analyze Waystone from Clipboard" } else { "Panodan Waystone Analiz Et" }).clicked() {
                        if let Some(txt) = price_check::read_clipboard_text() {
                            self.waystone_input = txt;
                            self.waystone_report = Some(poe_tools::analyze_waystone_mods(&self.waystone_input));
                        }
                    }
                    if ui.button(if en { "Copy Regex" } else { "Regex Kopyala" }).clicked() {
                        ui.ctx().copy_text(self.regex_output.clone());
                    }
                });
                if let Some(rep) = &self.waystone_report {
                    let vcol = if rep.verdict.contains("TEHLİKELİ") {
                        egui::Color32::from_rgb(0xFF, 0x5C, 0x5C)
                    } else if rep.verdict.contains("DİKKATLİ") {
                        egui::Color32::from_rgb(0xFF, 0xB8, 0x4D)
                    } else {
                        egui::Color32::from_rgb(0x78, 0xE1, 0x91)
                    };
                    ui.label(egui::RichText::new(format!("{} — {}", rep.title, rep.verdict)).color(vcol).strong());
                    for w in &rep.warnings {
                        ui.label(egui::RichText::new(format!("• {} -> {}", w.mod_line, w.reason)).small());
                    }
                }
                let avoid_defs = [
                    ("Reflect", "reflect"),
                    ("No Regen", "no reg"),
                    ("-Max Res", "max.*res"),
                    ("Ele Pen", "penetrat"),
                    ("Less Recovery", "less rec"),
                    ("Crit", "critical"),
                ];
                let mut changed = false;
                ui.horizontal_wrapped(|ui| {
                    for (i, (lbl, _)) in avoid_defs.iter().enumerate() {
                        if ui.checkbox(&mut self.regex_avoid[i], *lbl).changed() {
                            changed = true;
                        }
                    }
                    ui.label("Min %:");
                    if ui.add(egui::DragValue::new(&mut self.regex_min_drop).range(0..=500).speed(5)).changed() {
                        changed = true;
                    }
                });
                if changed {
                    let avoids: Vec<&str> = avoid_defs
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| self.regex_avoid[*i])
                        .map(|(_, (_, tok))| *tok)
                        .collect();
                    let min_opt = (self.regex_min_drop > 0).then_some(self.regex_min_drop);
                    self.regex_output = poe_tools::build_waystone_regex(&avoids, &[], min_opt);
                }
                ui.add(egui::TextEdit::singleline(&mut self.regex_output).desired_width(f32::INFINITY));

                ui.add_space(6.0);
                ui.separator();
                ui.label(egui::RichText::new(if en { "2) Compare Item (Active Build Slot vs Clipboard)" } else { "2) Eşya Kıyasla (Aktif Build Slotu vs Pano)" }).strong());
                let active_items: Vec<ItemEntry> = self
                    .tabs
                    .get(self.selected_tab)
                    .map(|t| t.items.clone())
                    .unwrap_or_default();
                if active_items.is_empty() {
                    ui.label(egui::RichText::new("Önce 'TRADE & PoB' sekmesinden bir build analiz et.").small());
                } else {
                    if self.compare_slot_idx >= active_items.len() {
                        self.compare_slot_idx = 0;
                    }
                    ui.horizontal(|ui| {
                        let cur_lbl = format!(
                            "[{}] {}",
                            active_items[self.compare_slot_idx].slot,
                            active_items[self.compare_slot_idx].name
                        );
                        egui::ComboBox::from_id_salt("cmp_slot_combo")
                            .selected_text(cur_lbl)
                            .show_ui(ui, |ui| {
                                for (i, it) in active_items.iter().enumerate() {
                                    ui.selectable_value(
                                        &mut self.compare_slot_idx,
                                        i,
                                        format!("[{}] {}", it.slot, it.name),
                                    );
                                }
                            });
                        if ui.button("Panodan Oku & Kıyasla").clicked() {
                            if let Some(txt) = price_check::read_clipboard_text() {
                                self.compare_input = txt;
                            }
                            self.compare_result = Some(
                                poe_tools::compare_candidate_to_equipped(
                                    &self.compare_input,
                                    &active_items[self.compare_slot_idx],
                                )
                                .map_err(|e| e.to_string()),
                            );
                        }
                    });
                    if let Some(res) = &self.compare_result {
                        match res {
                            Ok(cmp) => {
                                ui.label(egui::RichText::new(format!("{}  vs  {}", cmp.equipped_name, cmp.candidate_name)).strong());
                                for d in &cmp.deltas {
                                    let (sign, col) = if d.delta > 0.05 {
                                        ("+", egui::Color32::from_rgb(0x78, 0xE1, 0x91))
                                    } else if d.delta < -0.05 {
                                        ("", egui::Color32::from_rgb(0xFF, 0x6B, 0x6B))
                                    } else {
                                        ("", egui::Color32::from_rgb(0xA0, 0xA4, 0xB2))
                                    };
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "• {}: {:.0} -> {:.0} ({sign}{:.0})",
                                            d.label, d.equipped, d.candidate, d.delta
                                        ))
                                        .small()
                                        .color(col),
                                    );
                                }
                            }
                            Err(e) => {
                                ui.label(egui::RichText::new(e).small().color(egui::Color32::from_rgb(0xFF, 0x6B, 0x6B)));
                            }
                        }
                    }
                }
            }
            1 => {
                ui.label(egui::RichText::new(if en { "Single-Action Chat Macros" } else { "Tek-Eylem Chat Makroları" }).strong());
                ui.horizontal_wrapped(|ui| {
                    for cmd in ["/hideout", "/remaining", "/oos", "/exit"] {
                        if ui.button(cmd).clicked() {
                            match poe_tools::send_poe_chat_command(cmd) {
                                Ok(_) => self.macro_status = format!("Gönderildi: {cmd}"),
                                Err(e) => self.macro_status = format!("Hata: {e}"),
                            }
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.macro_custom_cmd).desired_width(170.0));
                    if ui.button(if en { "Send" } else { "Gönder" }).clicked() {
                        let c = self.macro_custom_cmd.clone();
                        match poe_tools::send_poe_chat_command(&c) {
                            Ok(_) => self.macro_status = format!("{}: {c}", if en { "Sent" } else { "Gönderildi" }),
                            Err(e) => self.macro_status = format!("{}: {e}", if en { "Error" } else { "Hata" }),
                        }
                    }
                });
                if !self.macro_status.is_empty() {
                    ui.label(egui::RichText::new(&self.macro_status).small().color(egui::Color32::from_rgb(0x78, 0xE1, 0x91)));
                }
                ui.add_space(6.0);
                ui.separator();
                ui.label(egui::RichText::new(if en { "Stash / Inventory Value Summary" } else { "Stash / Envanter Değer Özeti" }).strong());
                ui.horizontal(|ui| {
                    ui.label("1 Divine =");
                    ui.add(egui::DragValue::new(&mut self.stash_div_ratio).range(1.0..=1000.0).speed(1.0));
                    ui.label("Ex");
                    if ui.button(if en { "Calculate from Clipboard" } else { "Panodan Hesapla" }).clicked() {
                        if let Some(txt) = price_check::read_clipboard_text() {
                            self.stash_input = txt;
                        }
                        self.stash_summary = Some(poe_tools::summarize_stash_text(&self.stash_input, self.stash_div_ratio));
                    }
                });
                ui.add(
                    egui::TextEdit::multiline(&mut self.stash_input)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .hint_text(if en { "e.g. 'Divine Orb x2' or Ctrl+C currency text..." } else { "Örn: 'Divine Orb x2' veya oyundan Ctrl+C yapılan currency metni..." }),
                );
                if let Some(sum) = &self.stash_summary {
                    ui.label(
                        egui::RichText::new(format!(
                            "{}: {:.1} Exalted (~{:.2} Divine)",
                            if en { "Total" } else { "Toplam" },
                            sum.total_exalted,
                            sum.total_divine
                        ))
                        .color(egui::Color32::from_rgb(0xE2, 0xC0, 0x7D))
                        .strong(),
                    );
                    for it in &sum.items {
                        ui.label(egui::RichText::new(format!("• {} x{} -> {:.1} Ex", it.name, it.count, it.total_exalted)).small());
                    }
                }
            }
            2 => {
                let active_txt = match &self.run_timer.active_zone {
                    Some(z) => format!("{}: {} ({})", if en { "Active Map" } else { "Aktif Harita" }, z, poe_tools::format_duration(self.run_timer.active_elapsed_secs())),
                    None => if en { "Active Map: Town / Hideout (idle)".to_string() } else { "Aktif Harita: Kasaba / Hideout (beklemede)".to_string() },
                };
                ui.label(egui::RichText::new(active_txt).color(egui::Color32::from_rgb(0x78, 0xE1, 0x91)).strong());
                ui.label(
                    egui::RichText::new(format!(
                        "{}: {} | {}: {}",
                        if en { "Completed Runs" } else { "Tamamlanan Run" },
                        self.run_timer.completed.len(),
                        if en { "Average" } else { "Ortalama" },
                        poe_tools::format_duration(self.run_timer.avg_duration_secs())
                    ))
                    .small(),
                );
                if let Some(tip) = &self.run_timer.level_tip {
                    ui.label(egui::RichText::new(format!("{}: {tip}", if en { "Level" } else { "Seviye" })).small().color(egui::Color32::from_rgb(0xE2, 0xC0, 0x7D)));
                }
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.drop_note_input).desired_width(210.0).hint_text(if en { "Drop note (e.g. 1 Divine)..." } else { "Drop notu (ör. 1 Divine)..." }));
                    if ui.button(if en { "Save" } else { "Kaydet" }).clicked() && !self.drop_note_input.trim().is_empty() {
                        let z = self.run_timer.active_zone.clone().unwrap_or_else(|| if en { "General".to_string() } else { "Genel".to_string() });
                        self.run_timer.drop_logs.insert(0, format!("[{z}] {}", self.drop_note_input.trim()));
                        self.drop_note_input.clear();
                    }
                });
                for r in self.run_timer.completed.iter().take(4) {
                    ui.label(egui::RichText::new(format!("• {} — {}", r.zone, poe_tools::format_duration(r.duration_secs))).small());
                }
                for d in self.run_timer.drop_logs.iter().take(4) {
                    ui.label(egui::RichText::new(format!("★ {d}")).small().color(egui::Color32::from_rgb(0x8E, 0xD2, 0xFF)));
                }
                ui.add_space(6.0);
                ui.separator();
                ui.label(egui::RichText::new(if en { "Loot Filter Manager" } else { "Loot Filter Yöneticisi" }).strong());
                ui.horizontal(|ui| {
                    if ui.button(if en { "Scan Filters" } else { "Filtreleri Tara" }).clicked() {
                        let (dir, list) = poe_tools::scan_poe2_filters();
                        self.loot_filter_dir = dir.display().to_string();
                        self.loot_filters = list;
                    }
                    if ui.button(if en { "Open Folder" } else { "Klasörü Aç" }).clicked() {
                        poe_tools::open_folder_in_explorer(std::path::Path::new(&self.loot_filter_dir));
                    }
                    if ui.button(if en { "Test Sound" } else { "Test Sesi" }).clicked() {
                        overlay::play_alert_sound(ocr::AlertMode::Red);
                    }
                });
                for lf in &self.loot_filters {
                    ui.label(
                        egui::RichText::new(format!(
                            "• {} ({} KB) — {} | Show: {}, Hide: {}",
                            lf.name, lf.size_kb, lf.strictness_hint, lf.show_blocks, lf.hide_blocks
                        ))
                        .small(),
                    );
                }
            }
            _ => {
                ui.label(egui::RichText::new(if en { "Atlas & Boss Cheat Sheet" } else { "Atlas & Boss Kopya Kağıdı" }).strong());
                for sec in poe_tools::cheat_sheets() {
                    egui::CollapsingHeader::new(format!("{} — {}", sec.title, sec.subtitle))
                        .default_open(false)
                        .show(ui, |ui| {
                            for b in sec.bullets {
                                ui.label(egui::RichText::new(format!("• {b}")).small());
                            }
                        });
                }
                ui.add_space(6.0);
                ui.separator();
                ui.label(egui::RichText::new(if en { "Crafting Assistant" } else { "Crafting Asistanı" }).strong());
                let guides = poe_tools::crafting_guides();
                ui.horizontal_wrapped(|ui| {
                    for (i, g) in guides.iter().enumerate() {
                        if ui.selectable_label(self.crafting_idx == i, g.slot).clicked() {
                            self.crafting_idx = i;
                        }
                    }
                });
                if let Some(g) = guides.get(self.crafting_idx) {
                    ui.label(egui::RichText::new(g.min_ilvl).small().color(egui::Color32::from_rgb(0x8E, 0xD2, 0xFF)));
                    for st in g.steps {
                        ui.label(egui::RichText::new(*st).small());
                    }
                    for om in g.key_omens {
                        ui.label(egui::RichText::new(format!("• {om}")).small().color(egui::Color32::from_rgb(0xE2, 0xC0, 0x7D)));
                    }
                }
            }
        }
    }

    fn render_trade_pob_tab(&mut self, ui: &mut egui::Ui, floating: bool) {
        let en = self.lang_en;
        ui.heading(egui::RichText::new(if en { "Trade & PoB Assistant (F10 / Ctrl+D)" } else { "Trade & PoB Asistanı (F10 / Ctrl+D)" }).color(egui::Color32::from_rgb(0xE2, 0xC0, 0x7D)));
        ui.label(if en {
            "Parses pobb.in, PoB codes, Mobalytics, Maxroll, poe.ninja and poebuild.net links. Save Cloudflare 403 pages via Ctrl+S into 'build_html' and pick below."
        } else {
            "Ne işe yarar: pobb.in, PoB kodu, Mobalytics, Maxroll, poe.ninja ve poebuild.net linklerini çözer. Cloudflare 403 veren sayfaları tarayıcıdan Ctrl+S ile HTML olarak 'build_html' klasörüne kaydedip aşağıdan seçebilirsin."
        });
        let html_dir = pob::build_html_dir();
        let saved_htmls = pob::list_saved_build_htmls();
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new(format!("{}: {}", if en { "HTML Folder" } else { "HTML Klasörü" }, html_dir.display()))
                    .small()
                    .color(egui::Color32::from_rgb(0x95, 0x99, 0xA6)),
            );
            if !saved_htmls.is_empty() {
                egui::ComboBox::from_id_salt("saved_html_picker")
                    .selected_text(if en { "Select Saved HTML" } else { "Kayıtlı HTML Seç" })
                    .width(150.0)
                    .show_ui(ui, |ui| {
                        for p in &saved_htmls {
                            let name = p
                                .file_name()
                                .map(|s| s.to_string_lossy().to_string())
                                .unwrap_or_default();
                            if ui.selectable_label(false, &name).clicked() {
                                self.pob_input = p.display().to_string();
                            }
                        }
                    });
            }
        });
        ui.add_space(4.0);
        // Üst satır: PoB kodu + lig + analiz
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.pob_input)
                    .hint_text(if en { "Paste pobb.in link or PoB code..." } else { "pobb.in linki veya PoB kodu yapıştır..." })
                    .desired_width(if floating { 220.0 } else { 320.0 }),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.league)
                    .hint_text(if en { "League" } else { "Lig" })
                    .desired_width(110.0),
            );
            let leagues = self.leagues.clone();
            egui::ComboBox::from_id_salt("league_picker")
                .selected_text(if en { "Pick League" } else { "Lig Seç" })
                .width(70.0)
                .show_ui(ui, |ui| {
                    for l in &leagues {
                        if ui.selectable_label(false, l).clicked() {
                            self.league = l.clone();
                        }
                    }
                });
            if ui.add_enabled(!self.busy, egui::Button::new(if en { "Analyze" } else { "Analiz Et" })).clicked() {
                self.start_analysis(false);
            }
        });

        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.variant_name)
                    .hint_text(if en { "New tab name..." } else { "Yeni sekme adı..." })
                    .desired_width(if floating { 180.0 } else { 260.0 }),
            );
            if ui.add_enabled(!self.busy, egui::Button::new(if en { "+ Add Variant" } else { "+ Varyant Ekle" })).clicked() {
                self.start_analysis(true);
            }
            ui.checkbox(&mut self.auto_min_80, if en { "Auto 80% Min" } else { "Otomatik %80 Min" });
        });

        ui.label(&self.status);
        ui.separator();

        if !self.summary.is_empty() {
            ui.label(egui::RichText::new(format!("{}: {}", if en { "Character" } else { "Karakter" }, self.summary)).strong());
        }
        if !self.tree_phases.is_empty() {
            egui::CollapsingHeader::new(if en { "Passive Tree Phases & Key Nodes" } else { "Pasif Ağacı Aşamaları & Önemli Düğümler" })
                .default_open(true)
                .show(ui, |ui| {
                    for s in &self.tree_phases {
                        ui.label(format!("• {s}"));
                    }
                    if !self.tree_keystones.is_empty() {
                        ui.label(
                            egui::RichText::new(format!("Keystones: {}", self.tree_keystones.join(", ")))
                                .color(egui::Color32::from_rgb(0xE2, 0xA0, 0x55))
                                .small(),
                        );
                    }
                    if !self.tree_notables.is_empty() {
                        ui.label(
                            egui::RichText::new(format!("Notables ({}): {}", self.tree_notables.len(), self.tree_notables.join(", ")))
                                .color(egui::Color32::from_rgb(0x9A, 0xC5, 0xE8))
                                .small(),
                        );
                    }
                });
        }

        if self.tabs.is_empty() {
            ui.label(if en {
                "No analysis yet. Paste a pobb.in/build link and click Analyze."
            } else {
                "Henüz analiz sonucu yok. Bir pobb.in linki yapıştırıp 'Analiz Et'e bas."
            });
            return;
        }

        if self.selected_tab >= self.tabs.len() {
            self.selected_tab = self.tabs.len() - 1;
        }

        ui.label(
            egui::RichText::new(format!(
                "{} ({} {})",
                if en { "Item Variants & Priority" } else { "Eşya Varyantları & Öncelik Sırası" },
                self.tabs.len(),
                if en { "variants" } else { "varyant" }
            ))
            .color(egui::Color32::from_rgb(0xE2, 0xC0, 0x7D))
            .strong(),
        );
        egui::ScrollArea::horizontal()
            .id_salt("variant_tabs")
            .max_height(40.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (i, tab) in self.tabs.iter().enumerate() {
                        if ui.selectable_label(self.selected_tab == i, &tab.title).clicked() {
                            self.selected_tab = i;
                        }
                    }
                });
            });
        ui.separator();

        let selected = self.selected_tab;
        let tab_items: Vec<ItemEntry> = self.tabs[selected].items.clone();
        self.render_items(ui, &tab_items);
        self.render_extras(ui);
    }

    /// F10 yüzen paneli kapatır; ana pencereyi normal moda döndürür.
    fn exit_floating(&mut self, ctx: &egui::Context) {
        self.floating_panel = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(egui::WindowLevel::Normal));
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(980.0, 860.0)));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    fn save_current_config(&self) {
        let (thr, snd) = self
            .overlay_shared
            .lock()
            .map(|os| (os.alert_threshold_pct as i32, os.sound_enabled))
            .unwrap_or((40, true));
        let (ms, mz, mcm, cp, mp, pp) = self
            .hud_shared
            .lock()
            .map(|hs| {
                (
                    hs.minimap_scale,
                    hs.minimap_zoom,
                    hs.minimap_capture_mode,
                    hs.campaign_pos,
                    hs.minimap_pos,
                    hs.pob_pos,
                )
            })
            .unwrap_or((1, 1, 1, None, None, None));
        let cfg = config::AppConfig {
            alert_threshold_pct: thr,
            sound_enabled: snd,
            league: self.league.clone(),
            language: if self.lang_en { "en".to_string() } else { "tr".to_string() },
            auto_min_80: self.auto_min_80,
            client_log_path: self.client_log_path.clone(),
            minimap_scale: ms,
            minimap_zoom: mz,
            minimap_capture_mode: mcm,
            campaign_pos: cp,
            minimap_pos: mp,
            pob_pos: pp,
            hotkeys: self.hotkeys.clone(),
        };
        config::save_config(&cfg);
    }

    /// Tek pencerenin yüzen widget görünümüyle çizimi (ikincil viewport açmadan, çökmesiz).
    fn render_floating_panel(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(egui::Color32::from_rgba_unmultiplied(20, 20, 25, 242))
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        egui::Color32::from_rgb(0xE2, 0xC0, 0x7D),
                    ))
                    .corner_radius(egui::CornerRadius::ZERO)
                    .inner_margin(egui::Margin::same(10)),
            )
            .show(ctx, |ui| {
                self.render_panel(ui, true);
            });
    }
}

impl Drop for PoeApp {
    fn drop(&mut self) {
        self.save_current_config();
        self.hotkey_stop
            .store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(j) = self.hotkey_join.take() {
            let _ = j.join();
        }
    }
}

impl eframe::App for PoeApp {
    // Overlay işçisi PoeApp düşünce OverlayHandle::drop ile durur; ayrıca
    // on_exit'e gerek yok.

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_outcome();
        self.poll_price_outcome();
        self.poll_campaign_log();
        self.consume_hotkey_requests(ctx);
        if let Ok(hs) = self.hud_shared.lock() {
            if let Ok(mut os) = self.overlay_shared.lock() {
                os.edit_mode = hs.edit_mode;
            }
        }
        // Her durumda düzenli yoklama: hotkey istekleri ve overlay durumu taze kalsın
        let repaint_ms = if self.rx.is_some() {
            100
        } else if self.overlay_enabled {
            60
        } else {
            160
        };
        ctx.request_repaint_after(Duration::from_millis(repaint_ms));

        if self.floating_panel {
            self.render_floating_panel(ctx);
        } else {
            egui::CentralPanel::default().show(ctx, |ui| {
                self.render_panel(ui, false);
            });
        }
    }
}

fn configure_modern_theme(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();

    // Yazı boyutlarını %25 küçültülmüş dengeli ölçekte ayarla
    style.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::proportional(21.0),
    );
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::proportional(16.0),
    );
    style.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::proportional(15.5),
    );
    style.text_styles.insert(
        egui::TextStyle::Monospace,
        egui::FontId::monospace(15.0),
    );
    style.text_styles.insert(
        egui::TextStyle::Small,
        egui::FontId::proportional(13.5),
    );

    // Modern boşluk ve buton ölçüleri
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size = egui::vec2(48.0, 30.0);
    style.spacing.scroll.bar_width = 10.0;

    // Modern PoE 2 Koyu Tema (obsidyen + yumuşak altın vurgu)
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = egui::Color32::from_rgb(0x10, 0x12, 0x17);
    visuals.window_fill = egui::Color32::from_rgb(0x14, 0x16, 0x1D);
    visuals.extreme_bg_color = egui::Color32::from_rgb(0x0B, 0x0C, 0x10);
    visuals.faint_bg_color = egui::Color32::from_rgb(0x19, 0x1C, 0x24);

    let r = egui::CornerRadius::same(7);
    visuals.widgets.noninteractive.corner_radius = r;
    visuals.widgets.inactive.corner_radius = r;
    visuals.widgets.hovered.corner_radius = r;
    visuals.widgets.active.corner_radius = r;

    visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(0x20, 0x23, 0x2D);
    visuals.widgets.inactive.weak_bg_fill = egui::Color32::from_rgb(0x1D, 0x20, 0x29);
    visuals.widgets.inactive.bg_stroke =
        egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(0x36, 0x3A, 0x48));
    visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(0x2B, 0x2E, 0x3A);
    visuals.widgets.hovered.bg_stroke =
        egui::Stroke::new(1.2_f32, egui::Color32::from_rgb(0xE2, 0xC0, 0x7D));
    visuals.widgets.active.bg_fill = egui::Color32::from_rgb(0x3A, 0x31, 0x22);
    visuals.widgets.active.bg_stroke =
        egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(0xE2, 0xC0, 0x7D));
    visuals.selection.bg_fill = egui::Color32::from_rgb(0x3D, 0x31, 0x1E);
    visuals.selection.stroke = egui::Stroke::new(1.2_f32, egui::Color32::from_rgb(0xE2, 0xC0, 0x7D));

    style.visuals = visuals;
    ctx.set_style(style);
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1060.0, 860.0])
            .with_min_inner_size([760.0, 560.0])
            .with_title("PoE 2 Build & Trade Assistant (OQUS 3.1)"),
        ..Default::default()
    };
    eframe::run_native(
        "OQUS 3.1 · PoE 2 Asistan",
        options,
        Box::new(|cc| {
            configure_modern_theme(&cc.egui_ctx);
            Ok(Box::new(PoeApp::new()))
        }),
    )
}
