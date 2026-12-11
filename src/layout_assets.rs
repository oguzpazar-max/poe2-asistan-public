//! Gerçek PoE 2 Keşfedilmiş Harita Şablonları (Exile-UI Act-Decoder varlıkları).
//!
//! Lailloken/Exile-UI deposundaki gerçek keşfedilmiş bölge haritası `.jpg`
//! şablonlarını (`zones 2/*.jpg`) indirip yerel `layouts_cache/` klasöründe
//! önbelleğe alır, sağ üst köşe minimap konturlarıyla eşleştirir ve
//! siyah arka planı saydamlaştırarak oyun üzerine çizer.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use image::RgbImage;
use serde_json::Value;

/// PoE 2 iç alan ID'si <-> Bölge adı eşleşmeleri (Act 1 - Act 4 + Interludes).
pub static AREA_TABLE: &[(&str, &str)] = &[
    // Act 1
    ("g1_1", "The Riverbank"),
    ("g1_town", "Clearfell Encampment"),
    ("g1_2", "Clearfell"),
    ("g1_3", "Mud Burrow"),
    ("g1_4", "The Grelwood"),
    ("g1_5", "The Red Vale"),
    ("g1_6", "The Grim Tangle"),
    ("g1_7", "Cemetery of the Eternals"),
    ("g1_8", "Mausoleum of the Praetor"),
    ("g1_9", "Tomb of the Consort"),
    ("g1_10", "Root Hollow"),
    ("g1_11", "Hunting Grounds"),
    ("g1_12", "Freythorn"),
    ("g1_13_1", "Ogham Farmlands"),
    ("g1_13_2", "Ogham Village"),
    ("g1_14", "The Manor Ramparts"),
    ("g1_15", "Ogham Manor"),
    // Act 2
    ("g2_1", "Vastiri Outskirts"),
    ("g2_town", "The Ardura Caravan"),
    ("g2_2", "Traitor's Passage"),
    ("g2_3", "The Halani Gates"),
    ("g2_4_1", "Keth"),
    ("g2_4_2", "The Lost City"),
    ("g2_4_3", "Buried Shrines"),
    ("g2_5_1", "Mastodon Badlands"),
    ("g2_5_2", "The Bone Pits"),
    ("g2_6", "Valley of the Titans"),
    ("g2_7", "The Titan Grotto"),
    ("g2_8", "Deshar"),
    ("g2_9_1", "Path of Mourning"),
    ("g2_9_2", "The Spires of Deshar"),
    ("g2_10_1", "Mawdun Quarry"),
    ("g2_10_2", "Mawdun Mine"),
    ("g2_12_1", "The Dreadnought"),
    ("g2_12_2", "The Dreadnought Vanguard"),
    ("g2_13", "Trial of the Sekhemas"),
    // Act 3
    ("g3_1", "Sandswept Marsh"),
    ("g3_town", "Ziggurat Encampment"),
    ("g3_2_1", "Infested Barrens"),
    ("g3_2_2", "The Matlan Waterways"),
    ("g3_3", "Jungle Ruins"),
    ("g3_4", "The Venom Crypts"),
    ("g3_5", "Chimeral Wetlands"),
    ("g3_6_1", "Jiquani's Machinarium"),
    ("g3_6_2", "Jiquani's Sanctum"),
    ("g3_7", "The Azak Bog"),
    ("g3_8", "The Drowned City"),
    ("g3_9", "The Molten Vault"),
    ("g3_10_airlock", "The Temple of Chaos"),
    ("g3_11", "Apex of Filth"),
    ("g3_12", "Temple of Kopec"),
    ("g3_14", "Utzaal"),
    ("g3_16", "Aggorat"),
    ("g3_17", "The Black Chambers"),
    // Act 4
    ("g4_town", "Kingsmarch"),
    ("g4_1_1", "Isle of Kin"),
    ("g4_1_2", "Volcanic Warrens"),
    ("g4_2_1", "Kedge Bay"),
    ("g4_2_2", "Journey's End"),
    ("g4_3_1", "Whakapanu Island"),
    ("g4_3_2", "Singing Caverns"),
    ("g4_4_1", "Eye of Hinekora"),
    ("g4_4_2", "Halls of the Dead"),
    ("g4_4_3", "Trial of the Ancestors"),
    ("g4_5_1", "Abandoned Prison"),
    ("g4_5_2", "Solitary Confinement"),
    ("g4_7", "Shrike Island"),
    ("g4_8a", "Arastas"),
    ("g4_8b", "Arastas (Hostile)"),
    ("g4_10", "The Excavation"),
    ("g4_11_1a", "Ngakanu"),
    ("g4_11_1b", "Ngakanu (Hostile)"),
    ("g4_11_2", "Heart of the Tribe"),
    // Interludes
    ("p1_town", "The Refuge"),
    ("p1_1", "Scorched Farmlands"),
    ("p1_2", "Stones of Serle"),
    ("p1_3", "The Blackwood"),
    ("p1_4", "Holten"),
    ("p1_5", "Wolvenhold"),
    ("p1_6", "Holten Estate"),
    ("p2_town", "The Khari Bazaar"),
    ("p2_1", "Khari Crossing"),
    ("p2_2", "Pools of Khatal"),
    ("p2_3", "Sel Khari Sanctuary"),
    ("p2_5", "The Galai Gates"),
    ("p2_6", "Qimah"),
    ("p2_7", "Qimah Reservoir"),
    ("p3_town", "The Glade"),
    ("p3_1", "Ashen Forest"),
    ("p3_2", "Kriar Village"),
    ("p3_3", "Glacial Tarn"),
    ("p3_4", "Howling Caves"),
    ("p3_5", "Kriar Peaks"),
    ("p3_6", "Etched Ravine"),
    ("p3_7", "Cuachic Vault"),
    ("g_endgame_town", "The Ziggurat Refuge"),
];

fn normalize_zone_key(s: &str) -> String {
    let low = s.trim().to_lowercase();
    let no_the = low.strip_prefix("the ").unwrap_or(&low);
    no_the.replace(" of the ", " of ").trim().to_string()
}

/// Bölge adını (veya doğrudan `g1_2` gibi ID'yi) Exile-UI alan ID'sine çevirir.
pub fn zone_to_area_id(name_or_id: &str) -> Option<&'static str> {
    let raw = name_or_id.trim().to_lowercase();
    for &(id, zname) in AREA_TABLE {
        if id == raw {
            return Some(id);
        }
        if normalize_zone_key(zname) == normalize_zone_key(&raw) {
            return Some(id);
        }
    }
    None
}

/// Alan ID'sinden okunabilir bölge adını döner (`g1_4` -> `"The Grelwood"`).
pub fn area_id_to_name(area_id: &str) -> Option<&'static str> {
    let raw = area_id.trim().to_lowercase();
    AREA_TABLE
        .iter()
        .find(|&&(id, _)| id == raw)
        .map(|&(_, name)| name)
}

fn cache_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("layouts_cache");
            if std::fs::create_dir_all(&p).is_ok() {
                return p;
            }
        }
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let p = cwd.join("layouts_cache");
    let _ = std::fs::create_dir_all(&p);
    p
}

fn http_client() -> Option<reqwest::blocking::Client> {
    reqwest::blocking::Client::builder()
        .user_agent("PoE2Asistan/0.2")
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .ok()
}

fn load_file_list() -> Vec<String> {
    static LIST: OnceLock<Vec<String>> = OnceLock::new();
    LIST.get_or_init(|| {
        let cache_file = cache_dir().join("file-list.json");
        let raw = if cache_file.is_file() {
            std::fs::read_to_string(&cache_file).ok()
        } else {
            None
        }
        .or_else(|| {
            let url = "https://raw.githubusercontent.com/Lailloken/Exile-UI/main/img/GUI/act-decoder/file-list%202.json";
            let text = http_client()?.get(url).send().ok()?.text().ok()?;
            let _ = std::fs::write(&cache_file, &text);
            Some(text)
        });

        let Some(json_str) = raw else {
            return Vec::new();
        };
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&json_str) else {
            return Vec::new();
        };
        let mut names: Vec<String> = map.keys().cloned().collect();
        names.sort();
        names
    })
    .clone()
}

/// PoE 2 yerel kurulum tarama sonucu.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Poe2InstallInfo {
    pub root_dir: PathBuf,
    pub client_txt: Option<PathBuf>,
    pub has_bundles2: bool,
    pub custom_layouts_count: usize,
}

/// Bilgisayardaki PoE 2 kurulum klasörünü (`Steam` / `Standalone`) ve `Bundles2` + `Client.txt` yollarını tarar.
pub fn scan_poe2_installation() -> Option<Poe2InstallInfo> {
    let mut candidates = Vec::new();
    for fixed in [
        r"C:\Program Files (x86)\Steam\steamapps\common\Path of Exile 2",
        r"C:\Program Files\Steam\steamapps\common\Path of Exile 2",
        r"C:\Program Files (x86)\Grinding Gear Games\Path of Exile 2",
        r"C:\Program Files\Grinding Gear Games\Path of Exile 2",
    ] {
        candidates.push(PathBuf::from(fixed));
    }
    for letter in b'D'..=b'H' {
        let drv = format!("{}:\\", letter as char);
        candidates.push(PathBuf::from(&drv).join(r"SteamLibrary\steamapps\common\Path of Exile 2"));
        candidates.push(PathBuf::from(&drv).join(r"Games\Path of Exile 2"));
        candidates.push(PathBuf::from(&drv).join("Path of Exile 2"));
    }

    let root = candidates.into_iter().find(|p| p.is_dir())?;
    let client_txt = [
        root.join("logs").join("Client.txt"),
        root.join("logs").join("LatestClient.txt"),
    ]
    .into_iter()
    .find(|p| p.is_file());
    let has_bundles2 = root.join("Bundles2").join("_.index.bin").is_file()
        || root.join("Content.ggpk").is_file();

    let custom_dir = cache_dir().join("custom");
    let custom_layouts_count = std::fs::read_dir(&custom_dir)
        .map(|rd| rd.flatten().count())
        .unwrap_or(0);

    Some(Poe2InstallInfo {
        root_dir: root,
        client_txt,
        has_bundles2,
        custom_layouts_count,
    })
}

fn sanitize_map_slug(zone_name: &str) -> String {
    let mut out = String::with_capacity(zone_name.len());
    let mut prev_us = false;
    for ch in zone_name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_us = false;
        } else if !prev_us && !out.is_empty() {
            out.push('_');
            prev_us = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        "Unknown_Map".to_string()
    } else {
        out
    }
}

/// Oyundaki açık tam harita (`Tab` haritası) yakalamasından yalnızca ince/keskin harita duvar
/// çizgilerini (yerel kontrast filtresiyle zemin/kum gürültüsünü eleyerek) ayıklayıp
/// `layouts_cache/custom/<MapAdi>_<area_id>/` klasörüne hem işlenmiş `.png` şablonu hem de
/// `_raw.jpg` ekran görüntüsüyle birlikte kaydeder; dosya anahtarını döner.
pub fn learn_layout_from_capture(
    area_id: &str,
    zone_name: &str,
    center_capture: &RgbImage,
) -> Option<String> {
    let id_low = area_id.trim().to_lowercase();
    let slug = sanitize_map_slug(zone_name);
    let folder_name = format!("{slug}_{id_low}");
    let staging_dir = std::env::temp_dir()
        .join("poe2_asistan_drive_staging")
        .join(&folder_name);
    let _ = std::fs::create_dir_all(&staging_dir);

    let (w, h) = (center_capture.width(), center_capture.height());
    if w < 16 || h < 16 {
        return None;
    }

    // Parlaklık haritası (çöl kumu gibi geniş parlak alanları ince duvar çizgilerinden ayırmak için)
    let wu = w as usize;
    let hu = h as usize;
    let mut lum_map = vec![0u16; wu * hu];
    for (x, y, px) in center_capture.enumerate_pixels() {
        let [r, g, b] = px.0;
        lum_map[y as usize * wu + x as usize] = (r as u16 + g as u16 + b as u16) / 3;
    }

    let mut mask = vec![0u8; wu * hu]; // 0=boş, 1=duvar, 2=turuncu kapı
    for y in 3..(hu - 3) {
        for x in 3..(wu - 3) {
            let idx = y * wu + x;
            let px = center_capture.get_pixel(x as u32, y as u32).0;
            let [r, g, b] = px;
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let sat = max_c - min_c;
            let lum = lum_map[idx];

            // Turuncu kapı / waypoint ikonu
            if r > 185 && g > 70 && g < 165 && b < 85 {
                mask[idx] = 2;
                continue;
            }

            // İnce parlak harita çizgisi: parlaklık >= 110 + düşük doygunluk + 7x7 komşuluğundan belirgin parlaklık farkı
            if lum >= 110 && sat <= 50 {
                let mut sum_ring = 0u32;
                let mut cnt = 0u32;
                for dy in [-3isize, 0, 3] {
                    for dx in [-3isize, 0, 3] {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let ny = (y as isize + dy) as usize;
                        let nx = (x as isize + dx) as usize;
                        sum_ring += lum_map[ny * wu + nx] as u32;
                        cnt += 1;
                    }
                }
                let avg_ring = (sum_ring / cnt) as u16;
                if lum > avg_ring + 18 {
                    mask[idx] = 1;
                }
            }
        }
    }

    // Tekil 1px gürültü noktalarını ele, bağlantılı çizgileri temiz siyah zemin üzerine çiz
    let mut cleaned = RgbImage::new(w, h);
    let mut wall_pixels = 0u32;
    for y in 1..(hu - 1) {
        for x in 1..(wu - 1) {
            let idx = y * wu + x;
            let kind = mask[idx];
            if kind == 0 {
                continue;
            }
            let mut neighbors = 0u8;
            for dy in -1isize..=1 {
                for dx in -1isize..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nidx = (y as isize + dy) as usize * wu + (x as isize + dx) as usize;
                    if mask[nidx] != 0 {
                        neighbors += 1;
                    }
                }
            }
            if neighbors >= 1 {
                let col = if kind == 2 {
                    image::Rgb([255, 130, 40])
                } else {
                    image::Rgb([220, 235, 250])
                };
                cleaned.put_pixel(x as u32, y as u32, col);
                wall_pixels += 1;
            }
        }
    }

    if wall_pixels < 110 {
        return None;
    }

    let resized = image::imageops::resize(&cleaned, 420, 420, image::imageops::FilterType::CatmullRom);
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    // Ham ekran görüntüsü ve taslakları uygulama klasörüne değil harici Drive aktarım klasörüne yaz
    let raw_jpg_name = format!("{id_low}_{slug}_raw_{ts}.jpg");
    let _ = center_capture.save_with_format(staging_dir.join(&raw_jpg_name), image::ImageFormat::Jpeg);
    let info_staging = staging_dir.join("map_info.txt");
    if !info_staging.is_file() {
        let _ = std::fs::write(&info_staging, format!("Map: {zone_name}\r\nAreaID: {id_low}\r\n"));
    }

    // Yalnızca yüksek duvar yoğunluklu, tamamlanmış/emin olunan şablonları uygulama içine kaydet
    if wall_pixels < 180 {
        let draft_png_name = format!("{id_low}_{slug}_draft_{ts}.png");
        let _ = resized.save(staging_dir.join(&draft_png_name));
        return None;
    }

    let map_dir = cache_dir().join("custom").join(&folder_name);
    std::fs::create_dir_all(&map_dir).ok()?;
    let info_path = map_dir.join("map_info.txt");
    if !info_path.is_file() {
        let _ = std::fs::write(&info_path, format!("Map: {zone_name}\r\nAreaID: {id_low}\r\n"));
    }

    let existing_count = std::fs::read_dir(&map_dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .to_lowercase()
                        .ends_with(".png")
                })
                .count()
        })
        .unwrap_or(0);
    let layout_num = existing_count + 1;
    let base_name = format!("{id_low}_{slug}_layout_{layout_num:02}_{ts}");
    let png_name = format!("{base_name}.png");

    resized.save(map_dir.join(&png_name)).ok()?;
    Some(format!("custom/{folder_name}/{png_name}"))
}

/// Bir şablonun gerçek keşfedilmiş harita silüeti mi yoksa seyrek/soyut 2 çizgili şema mı
/// olduğunu kontrol eder. Seyrek şemalar (`g1_14`, `g1_5` vb.) elenip yerine tahmini poligon gösterilir.
pub fn is_template_detailed_map(tmpl: &RgbImage) -> bool {
    let (w, h) = (tmpl.width().max(1), tmpl.height().max(1));
    let total_px = (w * h) as f32;
    let mut wall_px = 0u32;
    let mut cells = [0u32; 64];

    for (x, y, px) in tmpl.enumerate_pixels() {
        let [r, g, b] = px.0;
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let lum = (r as u16 + g as u16 + b as u16) / 3;
        let sat = max_c - min_c;
        if lum >= 75 && sat <= 48 {
            wall_px += 1;
            let gx = ((x * 8) / w).min(7) as usize;
            let gy = ((y * 8) / h).min(7) as usize;
            cells[gy * 8 + gx] += 1;
        }
    }

    let wall_ratio = wall_px as f32 / total_px;
    let active_cells = cells.iter().filter(|&&c| c >= 4).count();
    wall_ratio >= 0.015 && active_cells >= 10
}

/// Exile-UI'da bu bölge için kaç adet ana `.jpg` şablonu olduğunu döner (`0` veya `1` ise oto-öğrenme aktiftir).
pub fn exile_ui_template_count(area_id: &str) -> usize {
    let prefix_sp = format!("{} ", area_id.to_lowercase());
    let all = load_file_list();
    let count = all
        .iter()
        .filter(|name| {
            if !name.starts_with(&prefix_sp) || !name.ends_with(".jpg") {
                return false;
            }
            let suffix = &name[prefix_sp.len()..name.len() - 4];
            suffix.chars().all(|c| c.is_ascii_digit())
        })
        .count();
    if count > 0 {
        count
    } else {
        all.iter()
            .filter(|name| name.starts_with(&prefix_sp) && name.ends_with(".jpg") && !name.contains(" x"))
            .take(4)
            .count()
    }
}

/// Belirli bir `area_id` için ana layout `.jpg`/`.png` dosya adlarını döner.
/// `layouts_cache/custom/` (ve alt harita klasörleri) altında öğrenilmiş görseller varsa öncelik alır (`*_raw.jpg` hariç).
pub fn get_area_layout_files(area_id: &str) -> Vec<String> {
    let id_low = area_id.to_lowercase();
    let prefix_sp = format!("{id_low} ");
    let prefix_us = format!("{id_low}_");
    let suffix_us = format!("_{id_low}");

    let custom_dir = cache_dir().join("custom");
    if custom_dir.is_dir() {
        let mut custom_files = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&custom_dir) {
            for e in entries.flatten() {
                let path = e.path();
                let name = e.file_name().to_string_lossy().to_string();
                let low = name.to_lowercase();
                if path.is_dir() && (low.ends_with(&suffix_us) || low.starts_with(&prefix_us) || low == id_low) {
                    if let Ok(sub_entries) = std::fs::read_dir(&path) {
                        for se in sub_entries.flatten() {
                            let sname = se.file_name().to_string_lossy().to_string();
                            let slow = sname.to_lowercase();
                            let is_tpl = (slow.ends_with(".png") || slow.ends_with(".jpg") || slow.ends_with(".jpeg"))
                                && !slow.ends_with("_raw.jpg");
                            if is_tpl {
                                custom_files.push(format!("custom/{name}/{sname}"));
                            }
                        }
                    }
                } else {
                    let is_img = (low.ends_with(".jpg") || low.ends_with(".jpeg") || low.ends_with(".png"))
                        && !low.ends_with("_raw.jpg");
                    if is_img && (low.starts_with(&prefix_sp) || low.starts_with(&prefix_us) || low == format!("{id_low}.jpg") || low == format!("{id_low}.png")) {
                        custom_files.push(format!("custom/{name}"));
                    }
                }
            }
        }
        custom_files.sort();
        if !custom_files.is_empty() {
            return custom_files;
        }
    }

    let all = load_file_list();
    let mut primary: Vec<String> = all
        .iter()
        .filter(|name| {
            if !name.starts_with(&prefix_sp) || !name.ends_with(".jpg") {
                return false;
            }
            let suffix = &name[prefix_sp.len()..name.len() - 4];
            // Ana varyantlar ("1", "2", "3", "4"...) önce seçilir; x/explanation hariç
            suffix.chars().all(|c| c.is_ascii_digit())
        })
        .cloned()
        .collect();
    if primary.is_empty() {
        primary = all
            .into_iter()
            .filter(|name| name.starts_with(&prefix_sp) && name.ends_with(".jpg") && !name.contains(" x"))
            .take(4)
            .collect();
    }
    primary
}

/// Şematik (prosedürel karo) PoE 2 bölgeleri için hızlı okuma ipucu döner.
pub fn zone_schematic_hint(area_id: &str) -> Option<&'static str> {
    match area_id.to_lowercase().as_str() {
        "g1_5" => Some("Şema: Orta çizgi simetrisi · Turuncu hat boyunca 3 Obelisk → Rust King"),
        "g1_13_1" => Some("Şema: Kenarları takip et · Lute sandığı çiftliklerde · Ogham Village çıkışı"),
        "g2_6" => Some("Şema: 3 Antik Mühür kenarlarda · Titan Grotto çıkışı merkez/kenar"),
        "g2_8" => Some("Şema: Köşegen ilerle · Ölü mektup (+2 Pasif) · Spires of Deshar'a çık"),
        "g3_2_1" => Some("Şema: Sınır duvarını takip et · Waypoint ve Chimeral Wetlands geçişi"),
        "g3_5" => Some("Şema: Zehirli havuz kenarlarından Machinarum + Temple of Chaos'u ara"),
        "g3_7" => Some("Şema: Kurbağa/ateş sunaklarını geç · Ignagduk (+30 Spirit) için düz ilerle"),
        _ => None,
    }
}

/// `.jpg` harita şablonunu yerel önbellekten veya GitHub'dan yükleyip `RgbImage` döner.
pub fn load_layout_image(filename: &str) -> Option<RgbImage> {
    static MEM_CACHE: OnceLock<Mutex<HashMap<String, RgbImage>>> = OnceLock::new();
    let mem = MEM_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = mem.lock() {
        if let Some(img) = guard.get(filename) {
            return Some(img.clone());
        }
    }

    let local_path = if let Some(rel) = filename.strip_prefix("custom/") {
        cache_dir().join("custom").join(rel)
    } else {
        cache_dir().join(filename)
    };
    let bytes = if local_path.is_file() {
        std::fs::read(&local_path).ok()
    } else if filename.starts_with("custom/") {
        None
    } else {
        let encoded = filename.replace(' ', "%20");
        let url = format!(
            "https://raw.githubusercontent.com/Lailloken/Exile-UI/main/img/GUI/act-decoder/zones%202/{encoded}"
        );
        let resp = http_client()?.get(&url).send().ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let b = resp.bytes().ok()?.to_vec();
        let _ = std::fs::write(&local_path, &b);
        Some(b)
    }?;

    let decoded = image::load_from_memory(&bytes).ok()?.to_rgb8();
    if let Ok(mut guard) = mem.lock() {
        guard.insert(filename.to_string(), decoded.clone());
    }
    Some(decoded)
}

/// Exile-UI `.jpg` şablonunun dış 4px beyaz çerçevesini kırpar, ayna ve döndürmeyi uygular.
pub fn prepare_transformed_template(src: &RgbImage, rot: u8, flip_x: bool) -> RgbImage {
    let cw = src.width().saturating_sub(8).max(16);
    let ch = src.height().saturating_sub(8).max(16);
    let mut img = image::imageops::crop_imm(src, 4, 4, cw, ch).to_image();
    if flip_x {
        img = image::imageops::flip_horizontal(&img);
    }
    match rot % 4 {
        1 => image::imageops::rotate90(&img),
        2 => image::imageops::rotate180(&img),
        3 => image::imageops::rotate270(&img),
        _ => img,
    }
}

/// Dönüştürülmüş şablonu bellek önbelleğinden getirir (her karede yeniden kırpma/döndürmeyi önler).
pub fn load_transformed_layout_image(
    filename: &str,
    rot: u8,
    flip_x: bool,
) -> Option<std::sync::Arc<RgbImage>> {
    type Key = (String, u8, bool);
    static TRANS_CACHE: OnceLock<Mutex<HashMap<Key, std::sync::Arc<RgbImage>>>> = OnceLock::new();
    let cache = TRANS_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (filename.to_string(), rot % 4, flip_x);
    if let Ok(guard) = cache.lock() {
        if let Some(img) = guard.get(&key) {
            return Some(img.clone());
        }
    }
    let src = load_layout_image(filename)?;
    let transformed = std::sync::Arc::new(prepare_transformed_template(&src, rot % 4, flip_x));
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, transformed.clone());
    }
    Some(transformed)
}

/// Gerçek `.jpg` harita şablonunun içindeki yeşil rota / turuncu hedef piksellerinden
/// pusula yön vektörünü `(dx, dy)` doğrudan hesaplar.
pub fn compute_template_compass_dir(
    src: &RgbImage,
    rot: u8,
    flip_x: bool,
) -> Option<(f32, f32)> {
    let img = prepare_transformed_template(src, rot, flip_x);
    let (w, h) = (img.width().max(1) as f32, img.height().max(1) as f32);

    let (mut gx, mut gy, mut gc) = (0.0f32, 0.0f32, 0u32);
    let (mut ox, mut oy, mut oc) = (0.0f32, 0.0f32, 0u32);

    for (x, y, px) in img.enumerate_pixels() {
        let [r, g, b] = px.0;
        // Parlak yeşil rota/ok pikselleri
        if g > 95 && g as i16 > r as i16 + 28 && g as i16 > b as i16 + 28 {
            gx += x as f32 / w;
            gy += y as f32 / h;
            gc += 1;
        }
        // Parlak turuncu/mor hedef/kapı ok pikselleri
        if (r > 180 && g > 65 && g < 165 && b < 90)
            || (r > 110 && b > 120 && g < 80)
        {
            ox += x as f32 / w;
            oy += y as f32 / h;
            oc += 1;
        }
    }

    let (dx, dy) = if oc >= 10 && gc >= 10 {
        // Yeşil rota merkezinden turuncu/mor hedef noktasına doğru vektör
        ((ox / oc as f32) - (gx / gc as f32), (oy / oc as f32) - (gy / gc as f32))
    } else if oc >= 10 {
        ((ox / oc as f32) - 0.5, (oy / oc as f32) - 0.5)
    } else if gc >= 10 {
        ((gx / gc as f32) - 0.5, (gy / gc as f32) - 0.5)
    } else {
        return None;
    };

    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.02 {
        return None;
    }
    Some((dx / len, dy / len))
}

#[inline]
fn is_minimap_wall_pixel(r: u8, g: u8, b: u8) -> bool {
    let max_c = r.max(g).max(b);
    let min_c = r.min(g).min(b);
    let lum = (r as u16 + g as u16 + b as u16) / 3;
    let sat = max_c - min_c;
    // PoE 2 minimap duvar/sınır çizgileri: Act 1'de mavimsi-beyaz, Act 2'de kum/gri,
    // Act 3'te gri/yeşilimsi olabilir; yüksek doygunluklu kırmızı/yeşil/sarı UI ikonlarını hariç tut.
    (85..=240).contains(&lum) && sat <= 48
}

/// Görüntünün 8×8 uzamsal yoğunluk parmak izini (64 eleman) çıkarır.
fn grid8_from_minimap(minimap: &RgbImage) -> Option<[f32; 64]> {
    let (w, h) = (minimap.width().max(1), minimap.height().max(1));
    let mut bins = [0.0f32; 64];
    let mut total = 0u32;
    for (x, y, px) in minimap.enumerate_pixels() {
        let [r, g, b] = px.0;
        if is_minimap_wall_pixel(r, g, b) {
            let gx = ((x * 8) / w).min(7) as usize;
            let gy = ((y * 8) / h).min(7) as usize;
            bins[gy * 8 + gx] += 1.0;
            total += 1;
        }
    }
    if total < 45 {
        return None;
    }
    let norm: f32 = bins.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-5);
    for v in &mut bins {
        *v /= norm;
    }
    Some(bins)
}

fn grid8_from_template(tmpl: &RgbImage) -> [f32; 64] {
    let (w, h) = (tmpl.width().max(1), tmpl.height().max(1));
    let mut bins = [0.0f32; 64];
    for (x, y, px) in tmpl.enumerate_pixels() {
        let [r, g, b] = px.0;
        if r > 45 || g > 45 || b > 45 {
            let gx = ((x * 8) / w).min(7) as usize;
            let gy = ((y * 8) / h).min(7) as usize;
            bins[gy * 8 + gx] += 1.0;
        }
    }
    let norm: f32 = bins.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-5);
    for v in &mut bins {
        *v /= norm;
    }
    bins
}

fn transform_grid8(src: &[f32; 64], rot: u8, flip_x: bool) -> [f32; 64] {
    let mut out = [0.0f32; 64];
    for y in 0..8usize {
        for x in 0..8usize {
            let fx = if flip_x { 7 - x } else { x };
            let (nx, ny) = match rot % 4 {
                1 => (7 - y, fx),
                2 => (7 - fx, 7 - y),
                3 => (y, 7 - fx),
                _ => (fx, y),
            };
            out[ny * 8 + nx] = src[y * 8 + x];
        }
    }
    out
}

fn transform_grid32(src: &[f32; 32 * 32], rot: u8, flip_x: bool) -> [f32; 32 * 32] {
    let mut out = [0.0f32; 32 * 32];
    for y in 0..32usize {
        for x in 0..32usize {
            let fx = if flip_x { 31 - x } else { x };
            let (nx, ny) = match rot % 4 {
                1 => (31 - y, fx),
                2 => (31 - fx, 31 - y),
                3 => (y, 31 - fx),
                _ => (fx, y),
            };
            out[ny * 32 + nx] = src[y * 32 + x];
        }
    }
    out
}

fn grid32_from_template(tmpl: &RgbImage) -> [f32; 32 * 32] {
    let (w, h) = (tmpl.width().max(1), tmpl.height().max(1));
    let mut bins = [0.0f32; 32 * 32];
    for (x, y, px) in tmpl.enumerate_pixels() {
        let [r, g, b] = px.0;
        if r > 45 || g > 45 || b > 45 {
            let gx = ((x * 32) / w).min(31) as usize;
            let gy = ((y * 32) / h).min(31) as usize;
            bins[gy * 32 + gx] = 1.0;
        }
    }
    bins
}

fn patch16_from_minimap(minimap: &RgbImage) -> Option<([f32; 16 * 16], f32)> {
    let (w, h) = (minimap.width().max(1), minimap.height().max(1));
    let mut bins = [0.0f32; 16 * 16];
    let mut total = 0u32;
    for (x, y, px) in minimap.enumerate_pixels() {
        let [r, g, b] = px.0;
        if is_minimap_wall_pixel(r, g, b) {
            let gx = ((x * 16) / w).min(15) as usize;
            let gy = ((y * 16) / h).min(15) as usize;
            bins[gy * 16 + gx] += 1.0;
            total += 1;
        }
    }
    if total < 45 {
        return None;
    }
    let mut norm_sq = 0.0f32;
    for v in &mut bins {
        if *v > 0.0 {
            *v = v.min(4.0);
            norm_sq += *v * *v;
        }
    }
    if norm_sq < 1e-4 {
        return None;
    }
    Some((bins, norm_sq.sqrt()))
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LearnedPreference {
    pub area_id: String,
    pub chosen_file: String,
    pub rot: u8,
    pub flip_x: bool,
    pub sig64: Vec<f32>,
}

fn preferences_path() -> PathBuf {
    cache_dir().join("learned_preferences.json")
}

fn load_preferences() -> Vec<LearnedPreference> {
    let p = preferences_path();
    let Ok(txt) = std::fs::read_to_string(&p) else {
        return Vec::new();
    };
    serde_json::from_str(&txt).unwrap_or_default()
}

/// Oyuncunun manuel seçtiği layout'u ve o anki köşe minimap parmak izini kaydeder.
/// Böylece sonraki girişlerde uygulama oyuncunun seçimine göre aynı düzeni öne çıkarır.
pub fn record_user_layout_preference(
    area_id: &str,
    chosen_file: &str,
    rot: u8,
    flip_x: bool,
    minimap: &RgbImage,
) -> bool {
    let Some(sig) = grid8_from_minimap(minimap) else {
        return false;
    };
    let mut prefs = load_preferences();
    prefs.push(LearnedPreference {
        area_id: area_id.to_lowercase(),
        chosen_file: chosen_file.to_string(),
        rot: rot % 4,
        flip_x,
        sig64: sig.to_vec(),
    });
    if prefs.len() > 200 {
        let excess = prefs.len() - 200;
        prefs.drain(0..excess);
    }
    let Ok(json) = serde_json::to_string_pretty(&prefs) else {
        return false;
    };
    let ok = std::fs::write(preferences_path(), &json).is_ok();
    let staging = std::env::temp_dir().join("poe2_asistan_drive_staging");
    let _ = std::fs::create_dir_all(&staging);
    let _ = std::fs::write(staging.join("learned_preferences.json"), &json);
    ok
}

/// Canlı köşe minimap'ini daha önce kullanıcının seçtiği örneklerle karşılaştırır;
/// benzerlik >= 0.72 ise `(chosen_file, rot, flip_x, sim)` döner.
pub fn learned_preference_boost(
    area_id: &str,
    minimap: &RgbImage,
) -> Option<(String, u8, bool, f32)> {
    let sig = grid8_from_minimap(minimap)?;
    let id_low = area_id.to_lowercase();
    let prefs = load_preferences();
    let mut best: Option<(String, u8, bool, f32)> = None;
    for p in prefs {
        if p.area_id != id_low || p.sig64.len() != 64 {
            continue;
        }
        let dot: f32 = sig.iter().zip(p.sig64.iter()).map(|(a, b)| a * b).sum();
        if dot >= 0.72 && best.as_ref().map(|b| dot > b.3).unwrap_or(true) {
            best = Some((p.chosen_file, p.rot, p.flip_x, dot));
        }
    }
    best
}

type CachedOrient = (u8, bool, [f32; 64], [f32; 32 * 32]);

fn template_hash(tmpl: &RgbImage) -> u64 {
    let raw = tmpl.as_raw();
    let mut h: u64 = ((tmpl.width() as u64) << 32) | (tmpl.height() as u64);
    let step = (raw.len() / 64).max(1);
    for &b in raw.iter().step_by(step) {
        h = h.wrapping_mul(1099511628211).wrapping_add(b as u64);
    }
    h
}

fn cached_template_orients(tmpl: &RgbImage) -> std::sync::Arc<Vec<CachedOrient>> {
    static CACHE: OnceLock<Mutex<HashMap<u64, std::sync::Arc<Vec<CachedOrient>>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = template_hash(tmpl);
    if let Ok(guard) = cache.lock() {
        if let Some(v) = guard.get(&key) {
            return v.clone();
        }
    }
    let base8 = grid8_from_template(tmpl);
    let base32 = grid32_from_template(tmpl);
    let mut orients = Vec::with_capacity(8);
    for flip_x in [false, true] {
        for rot in 0..4u8 {
            orients.push((
                rot,
                flip_x,
                transform_grid8(&base8, rot, flip_x),
                transform_grid32(&base32, rot, flip_x),
            ));
        }
    }
    let arc = std::sync::Arc::new(orients);
    if let Ok(mut guard) = cache.lock() {
        if guard.len() > 128 {
            guard.clear();
        }
        guard.insert(key, arc.clone());
    }
    arc
}

/// Köşe minimap duvar konturlarını her şablon için önbellekli 8 yönelimde (4 açı × 2 ayna) puanlar;
/// her şablon için `(en_iyi_rot, en_iyi_flip_x, skor)` vektörü döner.
pub fn score_all_templates(
    minimap: &RgbImage,
    templates: &[RgbImage],
) -> Option<Vec<(u8, bool, f32)>> {
    if templates.is_empty() {
        return None;
    }
    let mm_sig = grid8_from_minimap(minimap)?;
    let (patch, p_norm) = patch16_from_minimap(minimap)?;
    let mut results = Vec::with_capacity(templates.len());

    for tmpl in templates {
        let orients = cached_template_orients(tmpl);
        let mut t_best_rot = 0u8;
        let mut t_best_flip = false;
        let mut t_best_adj = -1.0f32;
        let mut t_best_raw = -1.0f32;

        for (rot, flip_x, t8, t32) in orients.iter() {
            let global_dot: f32 = mm_sig.iter().zip(t8.iter()).map(|(a, b)| a * b).sum();
            let mut best_local = 0.0f32;
            for oy in (0..=16usize).step_by(2) {
                for ox in (0..=16usize).step_by(2) {
                    let mut dot = 0.0f32;
                    let mut w_sq = 0.0f32;
                    for py in 0..16usize {
                        let m_row = (oy + py) * 32 + ox;
                        let p_row = py * 16;
                        for px in 0..16usize {
                            let mv = t32[m_row + px];
                            let pv = patch[p_row + px];
                            dot += mv * pv;
                            w_sq += mv * mv;
                        }
                    }
                    if w_sq >= 8.0 {
                        let local_sim = dot / (p_norm * w_sq.sqrt());
                        if local_sim > best_local {
                            best_local = local_sim;
                        }
                    }
                }
            }

            let score = best_local * 0.65 + global_dot * 0.35;
            let adj = if *rot == 0 && !*flip_x { score + 0.14 } else { score };
            if adj > t_best_adj {
                t_best_adj = adj;
                t_best_raw = score;
                t_best_rot = *rot;
                t_best_flip = *flip_x;
            }
        }
        results.push((t_best_rot, t_best_flip, t_best_raw));
    }
    Some(results)
}

/// Köşe minimap duvar konturlarını şablonların en iyi eşleşeniyle kıyaslar;
/// `(en_iyi_indeks, rot, flip_x, en_iyi_skor, ikinci_en_iyi_farklı_şablon_skoru)` döner.
pub fn match_minimap_stable(
    minimap: &RgbImage,
    templates: &[RgbImage],
) -> Option<(usize, u8, bool, f32, f32)> {
    let scores = score_all_templates(minimap, templates)?;
    let mut best_idx = 0;
    let mut best_sim = -1.0f32;
    for (idx, &(_, _, s)) in scores.iter().enumerate() {
        if s > best_sim {
            best_sim = s;
            best_idx = idx;
        }
    }
    let second_best = scores
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != best_idx)
        .map(|(_, &(_, _, s))| s)
        .fold(-1.0f32, f32::max);
    let (best_rot, best_flip, _) = scores[best_idx];
    Some((best_idx, best_rot, best_flip, best_sim, second_best))
}

/// Sağ üst köşe minimap yamasını, aktif dönüştürülmüş şablonun 32×32 duvar haritası üzerinde
/// kaydırarak en yüksek benzerlik puanını veren `(nx, ny, skor)` konumunu döner (yön oku hedeflemesi için).
pub fn estimate_best_position_on_template(
    minimap: &RgbImage,
    transformed_tmpl: &RgbImage,
) -> Option<(f32, f32, f32)> {
    let (patch, p_norm) = patch16_from_minimap(minimap)?;
    let t32 = grid32_from_template(transformed_tmpl);
    let mut best_sim = 0.0f32;
    let mut best_cx = 0.5f32;
    let mut best_cy = 0.5f32;

    for oy in (0..=16usize).step_by(2) {
        for ox in (0..=16usize).step_by(2) {
            let mut dot = 0.0f32;
            let mut w_sq = 0.0f32;
            for py in 0..16usize {
                let m_row = (oy + py) * 32 + ox;
                let p_row = py * 16;
                for px in 0..16usize {
                    let mv = t32[m_row + px];
                    let pv = patch[p_row + px];
                    dot += mv * pv;
                    w_sq += mv * mv;
                }
            }
            if w_sq >= 8.0 {
                let sim = dot / (p_norm * w_sq.sqrt());
                if sim > best_sim {
                    best_sim = sim;
                    best_cx = (ox as f32 + 8.0) / 32.0;
                    best_cy = (oy as f32 + 8.0) / 32.0;
                }
            }
        }
    }

    if best_sim >= 0.45 {
        Some((best_cx.clamp(0.08, 0.92), best_cy.clamp(0.08, 0.92), best_sim))
    } else {
        None
    }
}

/// Köşe minimap konturlarını gerçek `.jpg` harita şablonlarının 8 yönüyle (4 açı × 2 ayna)
/// karşılaştırır; `(şablon_indeksi, rot, flip_x, kosinüs_benzerliği)` döner.
pub fn match_minimap_with_orientation(
    minimap: &RgbImage,
    templates: &[RgbImage],
) -> Option<(usize, u8, bool, f32)> {
    let (idx, rot, flip, sim, _) = match_minimap_stable(minimap, templates)?;
    Some((idx, rot, flip, sim))
}

/// Köşe minimap konturlarını gerçek `.jpg` harita şablonlarıyla karşılaştırır;
/// `(şablon_indeksi, kosinüs_benzerliği)` döner.
#[allow(dead_code)]
pub fn match_minimap_to_templates(
    minimap: &RgbImage,
    templates: &[RgbImage],
) -> Option<(usize, f32)> {
    if templates.is_empty() {
        return None;
    }
    if templates.len() == 1 {
        return Some((0, 1.0));
    }
    let (idx, _, _, sim) = match_minimap_with_orientation(minimap, templates)?;
    Some((idx, sim))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_poe2_zone_names_to_area_ids() {
        assert_eq!(zone_to_area_id("Clearfell"), Some("g1_2"));
        assert_eq!(zone_to_area_id("The Grelwood"), Some("g1_4"));
        assert_eq!(zone_to_area_id("Cemetery of the Eternals"), Some("g1_7"));
        assert_eq!(zone_to_area_id("The Spires of Deshar"), Some("g2_9_2"));
        assert_eq!(zone_to_area_id("G1_4"), Some("g1_4"));
        assert_eq!(area_id_to_name("g1_4"), Some("The Grelwood"));
    }

    #[test]
    fn template_compass_detects_green_to_orange_direction() {
        let mut img = RgbImage::new(100, 100);
        // Alt-sol yeşil rota, üst-sağ turuncu hedef -> Kuzeydoğu (+x, -y)
        for y in 65..75 {
            for x in 20..30 {
                img.put_pixel(x, y, image::Rgb([20, 220, 40]));
            }
        }
        for y in 20..30 {
            for x in 70..80 {
                img.put_pixel(x, y, image::Rgb([240, 110, 20]));
            }
        }
        let (dx, dy) = compute_template_compass_dir(&img, 0, false).unwrap();
        assert!(dx > 0.5 && dy < -0.5, "dx={dx}, dy={dy}");
    }

    #[test]
    fn auto_orientation_detects_rotated_template() {
        let mut tmpl = RgbImage::new(64, 64);
        // Sol üst köşeye L-şekilli parlak yapı çiz
        for y in 4..28 {
            for x in 4..12 {
                tmpl.put_pixel(x, y, image::Rgb([200, 200, 200]));
            }
        }
        // Minimap'te bu yapı 90° saat yönünde dönmüş olsun (sağ üst köşe)
        let mut mm = RgbImage::new(64, 64);
        for y in 4..12 {
            for x in 36..60 {
                mm.put_pixel(x, y, image::Rgb([150, 175, 190]));
            }
        }
        let (idx, rot, flip, sim) = match_minimap_with_orientation(&mm, &[tmpl]).unwrap();
        assert_eq!(idx, 0);
        assert!(sim > 0.65, "sim={sim}");
        assert!(rot == 1 || flip, "rot={rot}, flip={flip}");
    }

    #[test]
    fn schematic_hints_exist_for_red_vale() {
        assert!(zone_schematic_hint("g1_5").is_some());
        assert!(zone_schematic_hint("g1_2").is_none());
    }

    #[test]
    fn learn_layout_filters_sand_and_creates_map_folder() {
        let mut img = RgbImage::new(120, 120);
        // Geniş çöl kumu alanı (düz parlak alan -> filtrelenmeli)
        for y in 5..35 {
            for x in 5..35 {
                img.put_pixel(x, y, image::Rgb([190, 175, 160]));
            }
        }
        // İnce parlak harita duvar çizgileri (yüksek güven >= 260 duvar pikseli -> kalıcı şablon)
        for x in 40..112 {
            for dy in 0..3 {
                img.put_pixel(x, 55 + dy, image::Rgb([225, 230, 235]));
                img.put_pixel(x, 95 + dy, image::Rgb([225, 230, 235]));
            }
        }
        for y in 55..98 {
            for dx in 0..3 {
                img.put_pixel(40 + dx, y, image::Rgb([225, 230, 235]));
                img.put_pixel(109 + dx, y, image::Rgb([225, 230, 235]));
            }
        }

        let key = learn_layout_from_capture("g9_test", "Test Desert", &img).unwrap();
        assert!(key.starts_with("custom/Test_Desert_g9_test/g9_test_Test_Desert_layout_"));
        assert!(key.ends_with(".png"));

        let folder = cache_dir().join("custom").join("Test_Desert_g9_test");
        assert!(folder.join("map_info.txt").is_file());
        let fname = key.rsplit('/').next().unwrap();
        assert!(folder.join(fname).is_file());
        // Ham ekran görüntüsü uygulama klasörüne değil harici staging klasörüne yazılmalı
        let raw_jpg = fname.replace("_layout_01_", "_raw_").replace(".png", ".jpg");
        assert!(!folder.join(&raw_jpg).exists());
        let staging = std::env::temp_dir()
            .join("poe2_asistan_drive_staging")
            .join("Test_Desert_g9_test");
        assert!(staging.join("map_info.txt").is_file());

        // Temizlik
        let _ = std::fs::remove_dir_all(&folder);
        let _ = std::fs::remove_dir_all(&staging);
    }

    #[test]
    fn sparse_squiggle_template_is_rejected_while_detailed_passes() {
        // 2 ince çizgili seyrek şema -> reddedilmeli
        let mut sparse = RgbImage::new(100, 100);
        for i in 10..90 {
            sparse.put_pixel(i, i, image::Rgb([230, 230, 230]));
        }
        assert!(!is_template_detailed_map(&sparse));

        // Harita duvarları birçok hücreye yayılmış yoğun şablon -> kabul edilmeli
        let mut detailed = RgbImage::new(100, 100);
        for row in (10..90).step_by(12) {
            for x in 10..90 {
                detailed.put_pixel(x, row, image::Rgb([200, 210, 220]));
                detailed.put_pixel(x, row + 1, image::Rgb([200, 210, 220]));
            }
        }
        assert!(is_template_detailed_map(&detailed));
    }
}
