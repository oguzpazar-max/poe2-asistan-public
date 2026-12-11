//! Trade tarafı: stats.json indeksleme, mod eşleştirme ve PoE 2 Trade URL üretimi.
//! Python `pob_analyzer.py` içindeki `_normalize_stat_text`, `_load_stats_by_group`,
//! `_match_stat_filters` ve `_build_trade_url` fonksiyonlarının portudur.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use flate2::write::GzEncoder;
use flate2::Compression;
use regex::Regex;
use serde_json::{json, Value};

/// stats.json / leagues.json gibi kaynak dosyaların aranacağı yollar:
/// 1) Çalışma dizini, 2) exe dizini, 3) ../poe2_asistan, 4) geliştirme kolaylığı
/// için eski Python klasörü (Desktop\poe2_asistan).
pub fn resource_paths(file_name: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        paths.push(cwd.join(file_name));
        paths.push(cwd.join("..").join("poe2_asistan").join(file_name));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            paths.push(dir.join(file_name));
            paths.push(dir.join("..").join("poe2_asistan").join(file_name));
        }
    }
    paths.push(
        Path::new(r"C:\Users\ogus\Desktop\poe2_asistan").join(file_name),
    );
    paths
}

pub fn find_resource(file_name: &str) -> Option<PathBuf> {
    resource_paths(file_name).into_iter().find(|p| p.is_file())
}

/// leagues.json dosyasından güncel PoE 2 liglerini okur (Python: get_active_leagues).
pub fn get_active_leagues() -> Vec<String> {
    let default_leagues = vec![
        "Conquerors of Wraeclast".to_string(),
        "HC Conquerors of Wraeclast".to_string(),
        "SSF Conquerors of Wraeclast".to_string(),
        "Standard".to_string(),
        "Hardcore".to_string(),
    ];
    let Some(path) = find_resource("leagues.json") else {
        return default_leagues;
    };
    let Ok(content) = std::fs::read_to_string(&path) else {
        return default_leagues;
    };
    let Ok(data) = serde_json::from_str::<Value>(&content) else {
        return default_leagues;
    };
    let entries = match &data {
        Value::Object(_) => data.get("result").cloned().unwrap_or(Value::Null),
        other => other.clone(),
    };
    let mut leagues = Vec::new();
    if let Value::Array(items) = entries {
        for entry in items {
            if let Some(id) = entry.get("id").and_then(Value::as_str) {
                if !id.is_empty() {
                    leagues.push(id.to_string());
                }
            }
        }
    }
    if leagues.is_empty() {
        default_leagues
    } else {
        leagues
    }
}

/// Mod metnindeki sayıları # ile değiştirip Trade stats.json formatına benzetir.
/// Python `_normalize_stat_text` ile birebir aynı davranış:
/// - `{...}` etiketleri (örn. `{variant:1}`) silinir
/// - `Bonded:` ile başlayan satırlar elenir
/// - `[+-]?\d+(\.\d+)?` -> `#`  (örn. "+45 to maximum Life" -> "# to maximum Life")
pub fn normalize_stat_text(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    static BRACE_RE: OnceLock<Regex> = OnceLock::new();
    static NUM_RE: OnceLock<Regex> = OnceLock::new();
    static WS_RE: OnceLock<Regex> = OnceLock::new();
    let brace_re = BRACE_RE.get_or_init(|| Regex::new(r"\{[^}]*\}").unwrap());
    let num_re = NUM_RE.get_or_init(|| Regex::new(r"[+-]?\d+(?:\.\d+)?").unwrap());
    let ws_re = WS_RE.get_or_init(|| Regex::new(r"\s+").unwrap());

    let s = brace_re.replace_all(text, "").trim().to_string();
    if s.is_empty() || s.starts_with("Bonded:") {
        return String::new();
    }
    let s = num_re.replace_all(&s, "#").to_string();
    ws_re.replace_all(s.trim(), " ").trim().to_string()
}

/// Grup -> normalize edilmiş stat metni -> stat id indeksi.
pub type StatGroups = HashMap<String, HashMap<String, String>>;

/// stats.json içeriğini (zaten parse edilmiş JSON) gruplara göre indeksler.
/// Python `_load_stats_by_group` ile aynı: başındaki '+' işaretsiz hal de yedeklenir.
pub fn build_stat_index(data: &Value) -> StatGroups {
    let mut groups: StatGroups = HashMap::new();
    let result = match data.get("result") {
        Some(Value::Array(arr)) => arr.clone(),
        _ => Vec::new(),
    };
    for grp in &result {
        let grp_id = grp
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_lowercase();
        if grp_id.is_empty() {
            continue;
        }
        let bucket = groups.entry(grp_id).or_default();
        let entries = match grp.get("entries") {
            Some(Value::Array(arr)) => arr,
            _ => continue,
        };
        for entry in entries {
            let (Some(sid), Some(stext)) = (
                entry.get("id").and_then(Value::as_str),
                entry.get("text").and_then(Value::as_str),
            ) else {
                continue;
            };
            if sid.is_empty() || stext.is_empty() {
                continue;
            }
            let norm = normalize_stat_text(stext);
            if !norm.is_empty() && !bucket.contains_key(&norm) {
                bucket.insert(norm.clone(), sid.to_string());
            }
            let no_plus = norm.trim_start_matches('+').trim().to_string();
            if !no_plus.is_empty() && !bucket.contains_key(&no_plus) {
                bucket.insert(no_plus, sid.to_string());
            }
        }
    }
    groups
}

/// stats.json dosyasını bulup indeksler. Bulunamazsa boş indeks döner
/// (bu durumda Trade filtreleri oluşmaz ama analiz yine çalışır).
pub fn load_stats_by_group() -> StatGroups {
    static CACHE: OnceLock<StatGroups> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            let Some(path) = find_resource("stats.json") else {
                return StatGroups::new();
            };
            let Ok(content) = std::fs::read_to_string(&path) else {
                return StatGroups::new();
            };
            match serde_json::from_str::<Value>(&content) {
                Ok(data) => build_stat_index(&data),
                Err(_) => StatGroups::new(),
            }
        })
        .clone()
}

/// Sadece kendi grubunda %100 kesin eşleşen modları (stat_id, ilk_sayı) olarak döner.
pub fn match_stat_filters_with_values(
    mods: &[(String, String)],
    stat_groups: &StatGroups,
) -> Vec<(String, Option<f64>)> {
    static FIRST_NUM_RE: OnceLock<Regex> = OnceLock::new();
    let num_re = FIRST_NUM_RE.get_or_init(|| Regex::new(r"[+-]?(\d+(?:\.\d+)?)").unwrap());

    let mut filters = Vec::new();
    let mut seen_ids: HashSet<&str> = HashSet::new();
    for (grp, text) in mods {
        if grp == "rune" {
            continue;
        }
        let norm = normalize_stat_text(text);
        if norm.is_empty() {
            continue;
        }
        let Some(bucket) = stat_groups.get(grp.as_str()) else {
            continue;
        };
        let no_plus = norm.trim_start_matches('+').trim().to_string();
        let Some(stat_id) = bucket.get(&norm).or_else(|| bucket.get(&no_plus)) else {
            continue;
        };
        if seen_ids.insert(stat_id.as_str()) {
            let val = num_re
                .captures(text)
                .and_then(|c| c[1].parse::<f64>().ok());
            filters.push((stat_id.clone(), val));
        }
    }
    filters
}

/// Sadece kendi grubunda %100 kesin eşleşen modları Trade filtresine ekler.
/// `mods` (group, text) çiftleridir; `rune` grubu hariç tutulur (Python ile aynı).
#[allow(dead_code)]
pub fn match_stat_filters(
    mods: &[(String, String)],
    stat_groups: &StatGroups,
) -> Vec<String> {
    match_stat_filters_with_values(mods, stat_groups)
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}

fn percent_encode(s: &str) -> String {
    // Lig adları için basit percent-encoding (boşluk -> %20 vb.)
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

/// İsteğe bağlı otomatik `Min` yüzdesiyle (örn. `Some(0.80)`) PoE 2 Trade linki oluşturur.
pub fn build_trade_url_with_mins(
    league: &str,
    item_name: &str,
    is_unique: bool,
    stat_filters: &[(String, Option<f64>)],
    min_pct: Option<f64>,
) -> String {
    let mut query = json!({ "status": { "option": "available" } });
    if is_unique && !item_name.is_empty() {
        query["name"] = Value::String(item_name.to_string());
    }
    if !stat_filters.is_empty() {
        let filters: Vec<Value> = stat_filters
            .iter()
            .map(|(id, val)| {
                let mut entry = json!({ "id": id });
                if let (Some(pct), Some(v)) = (min_pct, val) {
                    if *v > 1.0 && pct > 0.0 {
                        let min_v = (*v * pct).floor();
                        if min_v >= 1.0 {
                            entry["value"] = json!({ "min": min_v });
                        }
                    }
                }
                entry
            })
            .collect();
        query["stats"] = json!([{ "type": "and", "filters": filters }]);
    }
    let raw_json = serde_json::to_string(&query).unwrap_or_default();
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    let _ = encoder.write_all(raw_json.as_bytes());
    let gz = encoder.finish().unwrap_or_default();
    let b64 = URL_SAFE_NO_PAD.encode(&gz);
    let league_enc = percent_encode(if league.is_empty() { "Standard" } else { league });
    format!("https://www.pathofexile.com/trade2/search/poe2/{league_enc}/{b64}")
}

/// PoE 2 Trade (Instant Buyout and In Person) linki oluşturur.
/// JSON -> gzip -> base64url (padding'siz); Python `_build_trade_url` ile aynı format.
pub fn build_trade_url(league: &str, item_name: &str, is_unique: bool, stat_filters: &[String]) -> String {
    let pairs: Vec<(String, Option<f64>)> = stat_filters
        .iter()
        .map(|id| (id.clone(), None))
        .collect();
    build_trade_url_with_mins(league, item_name, is_unique, &pairs, None)
}

/// Trade URL'ini varsayılan tarayıcıda açar.
/// Windows'ta ShellExecuteW ("open") kullanılır — `rundll32` yoluna göre güvenilir.
pub fn open_url(url: &str) -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let wide_url: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
        let wide_op: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
        let ret = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                wide_op.as_ptr(),
                wide_url.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL as i32,
            )
        };
        // ShellExecuteW başarıda 32'den büyük değer döner
        if (ret as isize) > 32 {
            return Ok(());
        }
        anyhow::bail!("ShellExecuteW başarısız (kod {})", ret as isize);
    }
    #[cfg(not(windows))]
    {
        let _ = url;
        anyhow::bail!("Tarayıcı açma yalnızca Windows'ta desteklenir")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_replaces_numbers() {
        assert_eq!(
            normalize_stat_text("Adds 30 to 53 Physical Damage"),
            "Adds # to # Physical Damage"
        );
        assert_eq!(
            normalize_stat_text("+45 to maximum Life"),
            "# to maximum Life"
        );
        assert_eq!(
            normalize_stat_text("{variant:1}+12% increased Attack Speed"),
            "#% increased Attack Speed"
        );
        assert_eq!(normalize_stat_text("Bonded: Something"), "");
        assert_eq!(normalize_stat_text(""), "");
    }

    #[test]
    fn build_trade_url_roundtrip() {
        let url = build_trade_url(
            "Standard",
            "Headhunter",
            true,
            &["explicit.stat_3299347043".to_string()],
        );
        assert!(url.starts_with(
            "https://www.pathofexile.com/trade2/search/poe2/Standard/"
        ));
        let payload = url.rsplit('/').next().unwrap();
        let gz = URL_SAFE_NO_PAD.decode(payload).unwrap();
        let mut decoder = flate2::read::GzDecoder::new(&gz[..]);
        use std::io::Read;
        let mut json_str = String::new();
        decoder.read_to_string(&mut json_str).unwrap();
        let v: Value = serde_json::from_str(&json_str).unwrap();
        assert_eq!(v["status"]["option"], "available");
        assert_eq!(v["name"], "Headhunter");
        assert_eq!(v["stats"][0]["filters"][0]["id"], "explicit.stat_3299347043");
    }

    #[test]
    fn build_trade_url_encodes_league_and_skips_name_for_rare() {
        let url = build_trade_url("Hardcore Mode", "Some Rare", false, &[]);
        assert!(url.contains("/Hardcore%20Mode/"));
        let payload = url.rsplit('/').next().unwrap();
        let gz = URL_SAFE_NO_PAD.decode(payload).unwrap();
        let mut decoder = flate2::read::GzDecoder::new(&gz[..]);
        use std::io::Read;
        let mut json_str = String::new();
        decoder.read_to_string(&mut json_str).unwrap();
        let v: Value = serde_json::from_str(&json_str).unwrap();
        assert!(v.get("name").is_none());
        assert!(v.get("stats").is_none());
    }

    #[test]
    fn index_and_match_stats() {
        let data = json!({
            "result": [{
                "id": "explicit",
                "entries": [
                    {"id": "explicit.stat_1", "text": "+# to maximum Life"},
                    {"id": "explicit.stat_2", "text": "#% increased Attack Speed"}
                ]
            }]
        });
        let groups = build_stat_index(&data);
        // "+45 to maximum Life" -> "# to maximum Life" (no_plus yedeği ile eşleşmeli)
        let mods = vec![
            ("explicit".to_string(), "+45 to maximum Life".to_string()),
            ("explicit".to_string(), "8% increased Attack Speed".to_string()),
            ("explicit".to_string(), "+45 to maximum Life".to_string()), // duplicate elenir
            ("rune".to_string(), "+45 to maximum Life".to_string()),     // rune elenir
            ("explicit".to_string(), "Bilinmeyen bir mod".to_string()),  // eşleşmez
        ];
        let filters = match_stat_filters(&mods, &groups);
        assert_eq!(filters, vec!["explicit.stat_1", "explicit.stat_2"]);
    }

    #[test]
    fn leagues_fallback_when_file_missing() {
        // find_resource bu makinede dosyayı bulabilir; burada sadece
        // fonksiyonun boş dönmediğini ve Standard içerebildiğini doğruluyoruz.
        let leagues = get_active_leagues();
        assert!(!leagues.is_empty());
    }
}
