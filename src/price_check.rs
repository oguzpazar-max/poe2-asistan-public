//! Ctrl+D Eşya Değer Kontrolü (Awakened PoE Trade tarzı etkileşimli fiyat sorgusu).
//!
//! Oyun içinde eşyanın üzerindeyken `Ctrl+D` basıldığında:
//! 1. `Ctrl+C` gönderilip pano metni okunur.
//! 2. Eşya adı, nadirlik, base, corrupted durumu ve modlar ayrıştırılır.
//! 3. `stats.json` ile eşleşen modlar işaretlenebilir filtre listesine çevrilir.
//! 4. `pathofexile.com/api/trade2/search/poe2/<lig>` üzerinden aktif satış ilanları,
//!    fiyatlar ve listelenme zamanları (`3 gün önce` vb.) çekilir.

use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, Context, Result};
use regex::Regex;
use serde_json::{json, Value};

use crate::trade;

#[derive(Debug, Clone)]
pub struct ParsedGameItem {
    pub rarity: String,
    pub name: String,
    pub base_type: String,
    pub item_level: Option<u32>,
    pub corrupted: bool,
    pub mods: Vec<(String, String, Option<f64>)>, // (group, text, first_number)
}

#[derive(Debug, Clone)]
pub struct ModFilterOption {
    pub enabled: bool,
    pub stat_id: Option<String>,
    pub group: String,
    pub text: String,
    pub min_val: Option<f64>,
    pub step: f64,
}

#[derive(Debug, Clone)]
pub struct PriceListing {
    pub amount: f64,
    pub currency: String,
    pub account: String,
    pub listed_ago: String,
}

#[derive(Debug, Clone)]
pub struct PriceCheckResult {
    pub item_name: String,
    pub total: u64,
    pub median_price: Option<(f64, String)>,
    pub listings: Vec<PriceListing>,
    pub trade_url: String,
}

/// Oyun içi `Ctrl+C` ile panoya kopyalanan PoE 2 eşya metnini ayrıştırır.
pub fn parse_ingame_item(raw: &str) -> Option<ParsedGameItem> {
    if !raw.contains("Rarity:") {
        return None;
    }
    let normalized = raw.replace("\r\n", "\n");
    let sections: Vec<Vec<&str>> = normalized
        .split("--------")
        .map(|sec| {
            sec.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|v| !v.is_empty())
        .collect();

    if sections.is_empty() {
        return None;
    }

    let header = &sections[0];
    let mut rarity = "Rare".to_string();
    let mut name_lines: Vec<String> = Vec::new();
    for line in header {
        if line.starts_with("Item Class:") {
            continue;
        }
        if let Some(r) = line.strip_prefix("Rarity:") {
            rarity = r.trim().to_string();
        } else {
            name_lines.push((*line).to_string());
        }
    }
    if name_lines.is_empty() {
        return None;
    }
    let name = name_lines[0].clone();
    let base_type = name_lines.get(1).cloned().unwrap_or_default();

    let mut item_level: Option<u32> = None;
    let mut corrupted = false;
    let mut mods: Vec<(String, String, Option<f64>)> = Vec::new();
    let num_re = Regex::new(r"[+-]?(\d+(?:\.\d+)?)").ok();

    for sec in sections.iter().skip(1) {
        if sec.len() == 1 && sec[0] == "Corrupted" {
            corrupted = true;
            continue;
        }
        if sec.len() == 1 && matches!(sec[0], "Mirrored" | "Unidentified") {
            continue;
        }
        if sec.iter().any(|l| {
            l.starts_with("Requirements:")
                || l.starts_with("Sockets:")
                || l.starts_with("Quality:")
                || l.starts_with("Armour:")
                || l.starts_with("Evasion Rating:")
                || l.starts_with("Energy Shield:")
                || l.starts_with("Physical Damage:")
                || l.starts_with("Attacks per Second:")
                || l.starts_with("Critical Hit Chance:")
                || l.starts_with("Item Level:")
        }) {
            for l in sec {
                if let Some(rest) = l.strip_prefix("Item Level:") {
                    item_level = rest.trim().parse().ok();
                }
            }
            continue;
        }

        for line in sec {
            if line.starts_with("Note:") || line.starts_with('{') {
                continue;
            }
            let (grp, clean) = if let Some(s) = line.strip_suffix("(implicit)") {
                ("implicit", s.trim().to_string())
            } else if let Some(s) = line.strip_suffix("(enchant)") {
                ("enchant", s.trim().to_string())
            } else if let Some(s) = line.strip_suffix("(rune)") {
                ("rune", s.trim().to_string())
            } else if let Some(s) = line.strip_suffix("(crafted)") {
                ("explicit", s.trim().to_string())
            } else if let Some(s) = line.strip_suffix("(fractured)") {
                ("explicit", s.trim().to_string())
            } else {
                ("explicit", (*line).to_string())
            };

            let first_num = num_re
                .as_ref()
                .and_then(|re| re.captures(&clean))
                .and_then(|c| c[1].parse::<f64>().ok());

            mods.push((grp.to_string(), clean, first_num));
        }
    }

    Some(ParsedGameItem {
        rarity,
        name,
        base_type,
        item_level,
        corrupted,
        mods,
    })
}

/// PoE 2 oyun içi `Ctrl+C` mod metnindeki `(10-15)` gibi roll aralıklarını temizler.
pub fn strip_roll_ranges(text: &str) -> String {
    use std::sync::OnceLock;
    static RANGE_RE: OnceLock<Regex> = OnceLock::new();
    let re = RANGE_RE.get_or_init(|| {
        Regex::new(r"\([+-]?\d+(?:\.\d+)?\s*[-–]\s*[+-]?\d+(?:\.\d+)?\)").unwrap()
    });
    re.replace_all(text, "").to_string()
}

/// PoE 2 mod metnindeki küçük ifade farklarını (Has ..., per player level, a/an) normalize eder.
fn find_stat_id_smart(
    grp: &str,
    clean_roll: &str,
    stat_groups: &crate::trade::StatGroups,
) -> Option<String> {
    let mut candidates = vec![clean_roll.to_string()];
    let stripped_has = clean_roll
        .strip_prefix("Has ")
        .or_else(|| clean_roll.strip_prefix("has "))
        .unwrap_or(clean_roll);
    if stripped_has != clean_roll {
        candidates.push(stripped_has.to_string());
    }
    let replaced = stripped_has
        .replace("per player level", "per Level")
        .replace("a Endurance", "an Endurance");
    if replaced != stripped_has {
        candidates.push(replaced);
    }

    let search_groups = [grp, "explicit", "implicit", "enchant", "pseudo"];
    for cand in &candidates {
        let norm = trade::normalize_stat_text(cand);
        if norm.is_empty() {
            continue;
        }
        let no_plus = norm.trim_start_matches('+').trim().to_string();
        for g in search_groups {
            if let Some(bucket) = stat_groups.get(g) {
                if let Some(id) = bucket.get(&norm).or_else(|| bucket.get(&no_plus)) {
                    return Some(id.clone());
                }
            }
        }
    }

    // Token-overlap yedek araması (aynı '#' sayısı + yüksek kelime örtüşmesi)
    let norm = trade::normalize_stat_text(stripped_has);
    if norm.is_empty() {
        return None;
    }
    let hash_cnt = norm.matches('#').count();
    let words: std::collections::HashSet<&str> = norm
        .split_whitespace()
        .filter(|w| w.len() > 2 && *w != "#")
        .collect();
    if words.is_empty() {
        return None;
    }

    let mut best: Option<(f32, String)> = None;
    for g in [grp, "explicit", "implicit"] {
        let Some(bucket) = stat_groups.get(g) else { continue };
        for (k, id) in bucket {
            if k.matches('#').count() != hash_cnt {
                continue;
            }
            let k_words: std::collections::HashSet<&str> = k
                .split_whitespace()
                .filter(|w| w.len() > 2 && *w != "#")
                .collect();
            if k_words.is_empty() {
                continue;
            }
            let common = words.intersection(&k_words).count() as f32;
            let union = words.len().max(k_words.len()) as f32;
            let ratio = common / union;
            if ratio >= 0.72 && best.as_ref().map(|(b, _)| ratio > *b).unwrap_or(true) {
                best = Some((ratio, id.clone()));
            }
        }
    }
    best.map(|(_, id)| id)
}

/// Ayrıştırılmış eşyadan kullanıcı tarafından açılıp kapatılabilen mod filtre listesi üretir.
pub fn build_mod_filter_options(item: &ParsedGameItem) -> Vec<ModFilterOption> {
    let stat_groups = trade::load_stats_by_group();
    let is_unique = item.rarity.eq_ignore_ascii_case("Unique");
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for (grp, text, num) in &item.mods {
        if grp == "rune" {
            continue;
        }
        // "Damage Penetrates 11(10-15)% Fire Resistance" -> "Damage Penetrates 11% Fire Resistance"
        let clean_roll = strip_roll_ranges(text);
        let stat_id = find_stat_id_smart(grp.as_str(), &clean_roll, &stat_groups);
        if let Some(ref sid) = stat_id {
            if !seen.insert(sid.clone()) {
                continue;
            }
        }
        let min_val = num.map(|v| if v > 1.0 { (v * 0.85).floor() } else { v });
        let step = num
            .map(|v| if v >= 50.0 { 5.0 } else { 1.0 })
            .unwrap_or(1.0);
        // Unique eşyalarda varsayılan olarak sadece isimle ara; modlar kullanıcı isterse işaretlensin
        let enabled = stat_id.is_some() && !is_unique;
        out.push(ModFilterOption {
            enabled,
            stat_id,
            group: grp.clone(),
            text: text.clone(),
            min_val,
            step,
        });
    }
    out
}

/// Seçili mod filtreleriyle PoE 2 Trade API'den canlı satış ilanlarını sorgular.
pub fn query_with_filters(
    item: &ParsedGameItem,
    filters: &[ModFilterOption],
    league: &str,
) -> Result<PriceCheckResult> {
    let league = if league.trim().is_empty() {
        "Standard"
    } else {
        league.trim()
    };
    let is_unique = item.rarity.eq_ignore_ascii_case("Unique");
    let is_currency_or_gem = matches!(
        item.rarity.to_lowercase().as_str(),
        "currency" | "gem" | "normal"
    );

    let mut api_filters = Vec::new();
    let mut filter_ids = Vec::new();
    for f in filters {
        if !f.enabled {
            continue;
        }
        let Some(ref sid) = f.stat_id else {
            continue;
        };
        filter_ids.push(sid.clone());
        let mut entry = json!({ "id": sid });
        if let Some(mv) = f.min_val {
            entry["value"] = json!({ "min": mv });
        }
        api_filters.push(entry);
    }

    let trade_url = trade::build_trade_url(league, &item.name, is_unique, &filter_ids);

    let mut query_obj = json!({
        "status": { "option": "available" }
    });
    if is_unique {
        // PoE 2 Trade API'de Unique aramasında sadece `name` kullanmak
        // base_type farklılıklarından kaynaklanan 0 sonuç hatasını önler
        query_obj["name"] = Value::String(item.name.clone());
    } else if is_currency_or_gem {
        query_obj["type"] = Value::String(item.name.clone());
    } else if !item.base_type.is_empty() && api_filters.is_empty() {
        query_obj["type"] = Value::String(item.base_type.clone());
    }
    if !api_filters.is_empty() {
        query_obj["stats"] = json!([{ "type": "and", "filters": api_filters }]);
    }

    let body = json!({
        "query": query_obj,
        "sort": { "price": "asc" }
    });

    let client = reqwest::blocking::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .timeout(std::time::Duration::from_secs(12))
        .build()?;

    let search_url = format!(
        "https://www.pathofexile.com/api/trade2/search/poe2/{}",
        urlencoding_simple(league)
    );
    let resp = client
        .post(&search_url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .body(serde_json::to_string(&body)?)
        .send()
        .context("PoE 2 Trade API isteği başarısız")?;

    let status = resp.status();
    if status.as_u16() == 429 {
        return Err(anyhow!("Trade API hız limiti (429). Birkaç saniye sonra tekrar dene."));
    }
    if status.as_u16() == 403 {
        return Err(anyhow!("Trade API Cloudflare engeli (403). Tarayıcıdan açmayı dene."));
    }
    if !status.is_success() {
        return Err(anyhow!("Trade API hatası: HTTP {status}"));
    }

    let resp_text = resp.text().context("Trade API yanıtı okunamadı")?;
    let search_json: Value =
        serde_json::from_str(&resp_text).context("Trade API JSON yanıtı okunamadı")?;
    let query_id = search_json
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let total = search_json
        .get("total")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let ids: Vec<String> = search_json
        .get("result")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .take(10)
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let mut listings = Vec::new();
    if !ids.is_empty() && !query_id.is_empty() {
        let fetch_url = format!(
            "https://www.pathofexile.com/api/trade2/fetch/{}?query={query_id}",
            ids.join(",")
        );
        if let Ok(fresp) = client.get(&fetch_url).send() {
            if fresp.status().is_success() {
                if let Ok(ftext) = fresp.text() {
                    if let Ok(fjson) = serde_json::from_str::<Value>(&ftext) {
                        if let Some(arr) = fjson.get("result").and_then(Value::as_array) {
                            for entry in arr {
                                let price = &entry["listing"]["price"];
                                let amount = price.get("amount").and_then(Value::as_f64).unwrap_or(0.0);
                                let currency = price
                                    .get("currency")
                                    .and_then(Value::as_str)
                                    .unwrap_or("?")
                                    .to_string();
                                let account = entry["listing"]["account"]["name"]
                                    .as_str()
                                    .unwrap_or("?")
                                    .to_string();
                                let indexed = entry["listing"]["indexed"]
                                    .as_str()
                                    .unwrap_or("");
                                let listed_ago = format_relative_time(indexed);
                                if amount > 0.0 {
                                    listings.push(PriceListing {
                                        amount,
                                        currency,
                                        account,
                                        listed_ago,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let median_price = if listings.is_empty() {
        None
    } else {
        let mid = &listings[listings.len() / 2];
        Some((mid.amount, mid.currency.clone()))
    };

    Ok(PriceCheckResult {
        item_name: item.name.clone(),
        total,
        median_price,
        listings,
        trade_url,
    })
}

/// ISO-8601 UTC zamanını (`2026-12-10T15:20:00Z`) görece Türkçe metne çevirir.
pub fn format_relative_time(iso: &str) -> String {
    let Some(ts) = parse_iso8601_utc(iso) else {
        return "—".to_string();
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(ts);
    let diff = (now - ts).max(0);
    if diff < 60 {
        "az önce".to_string()
    } else if diff < 3600 {
        format!("{} dk önce", diff / 60)
    } else if diff < 86400 {
        format!("{} saat önce", diff / 3600)
    } else {
        format!("{} gün önce", diff / 86400)
    }
}

fn parse_iso8601_utc(s: &str) -> Option<i64> {
    if s.len() < 19 {
        return None;
    }
    let y: i64 = s[0..4].parse().ok()?;
    let m: i64 = s[5..7].parse().ok()?;
    let d: i64 = s[8..10].parse().ok()?;
    let hh: i64 = s[11..13].parse().ok()?;
    let mm: i64 = s[14..16].parse().ok()?;
    let ss: i64 = s[17..19].parse().ok()?;
    // Howard Hinnant civil-from-days tersi: 1970-01-01'e göre gün sayısı
    let y_adj = y - if m <= 2 { 1 } else { 0 };
    let era = y_adj.div_euclid(400);
    let yoe = y_adj.rem_euclid(400);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(days * 86400 + hh * 3600 + mm * 60 + ss)
}

fn urlencoding_simple(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Windows üzerinde aktif pencereye `Ctrl+C` gönderir ve panodaki metni okur.
#[cfg(windows)]
pub fn copy_hovered_item_text() -> Option<String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_C,
    };

    unsafe {
        let make_key = |vk: u16, flags: u32| -> INPUT {
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        wScan: 0,
                        dwFlags: flags,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            }
        };
        let inputs = [make_key(VK_C, 0), make_key(VK_C, KEYEVENTF_KEYUP)];
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
    }

    std::thread::sleep(std::time::Duration::from_millis(85));
    read_clipboard_text()
}

/// Panodan UTF-16 metni doğrudan okur.
#[cfg(windows)]
pub fn read_clipboard_text() -> Option<String> {
    use windows_sys::Win32::Foundation::HGLOBAL;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, OpenClipboard,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let mut out = None;
        let handle = GetClipboardData(CF_UNICODETEXT);
        if !handle.is_null() {
            let ptr = GlobalLock(handle as HGLOBAL) as *const u16;
            if !ptr.is_null() {
                let mut len = 0usize;
                while *ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                out = Some(String::from_utf16_lossy(slice));
                GlobalUnlock(handle as HGLOBAL);
            }
        }
        CloseClipboard();
        out
    }
}

#[cfg(not(windows))]
pub fn read_clipboard_text() -> Option<String> {
    None
}

#[cfg(not(windows))]
pub fn copy_hovered_item_text() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_poe2_rare_item_from_clipboard() {
        let sample = "Item Class: Boots\nRarity: Rare\nStorm Stride\nFencing Boots\n--------\nItem Level: 75\n--------\n20% increased Movement Speed (implicit)\n--------\n+45 to maximum Life\n+30% to Fire Resistance\n--------\nCorrupted";
        let item = parse_ingame_item(sample).unwrap();
        assert_eq!(item.rarity, "Rare");
        assert_eq!(item.name, "Storm Stride");
        assert_eq!(item.base_type, "Fencing Boots");
        assert_eq!(item.item_level, Some(75));
        assert!(item.corrupted);
        assert_eq!(item.mods.len(), 3);
        assert_eq!(item.mods[0].0, "implicit");
        assert_eq!(item.mods[1].2, Some(45.0));
    }

    #[test]
    fn parses_iso8601_epoch_correctly() {
        assert_eq!(parse_iso8601_utc("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso8601_utc("2026-12-10T00:00:00Z").is_some(), true);
    }

    #[test]
    fn strips_roll_ranges_for_stat_matching() {
        let cleaned = strip_roll_ranges("Damage Penetrates 11(10-15)% Fire Resistance");
        assert_eq!(
            trade::normalize_stat_text(&cleaned),
            "Damage Penetrates #% Fire Resistance"
        );
    }
}
