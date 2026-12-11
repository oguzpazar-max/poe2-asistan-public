//! PoE 2 yardımcı araçları:
//! 1. Endgame Waystone / Map Mod Uyarıcısı & Stash/Vendor Regex Üreticisi
//! 2. Eşya Karşılaştırma / Upgrade Hesaplayıcı (F10 Build vs Pano Eşyası)
//! 3. Atlas / Endgame Boss & Mekanik Kopya Kağıdı (Cheat Sheet)
//! 4. PoE 2 Crafting Asistanı (Essence / Omen / ilvl Rehberi)
//! 5. Loot Filter Yöneticisi (Documents\My Games\Path of Exile 2 taraması + ses testi)
//! 6. Tek-Eylem İzinli Chat Makroları (/hideout, /remaining, /oos, /exit)
//! 7. Currency & Stash Değer Özeti
//! 8. Run / Map Zamanlayıcı, Drop Logu & Seviye Atladıkça Pasif/Gem Bildirimi

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{anyhow, Result};

use crate::pob::{ItemEntry, SkillGroup};

// ===========================================================================
// 1. Waystone / Map Mod Uyarıcısı & Regex Üreticisi
// ===========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ModSeverity {
    Medium,
    High,
    Critical,
}

#[derive(Debug, Clone)]
pub struct WaystoneWarning {
    pub severity: ModSeverity,
    pub mod_line: String,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct WaystoneReport {
    pub title: String,
    pub waystone_drop_pct: Option<u32>,
    pub warnings: Vec<WaystoneWarning>,
    pub danger_score: u32,
    pub verdict: String,
}

pub fn analyze_waystone_mods(raw: &str) -> WaystoneReport {
    let mut title = String::from("Waystone / Tablet");
    let mut waystone_drop_pct = None;
    let mut warnings = Vec::new();
    let mut danger_score = 0u32;

    let lines: Vec<&str> = raw.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    for (i, &line) in lines.iter().enumerate() {
        if i <= 3 && (line.contains("Waystone") || line.contains("Tablet")) && !line.starts_with("Item Class") {
            title = line.to_string();
        }
        let lower = line.to_lowercase();
        if lower.contains("waystone drop chance") || lower.contains("waystones found") {
            if let Some(pct) = extract_first_number(&lower) {
                waystone_drop_pct = Some(pct as u32);
            }
        }
        if lower.starts_with("rarity:") || lower.starts_with("item class:") || line == "--------" {
            continue;
        }

        let matched = if lower.contains("reflect") {
            Some((ModSeverity::Critical, 45, "Yansıma (Reflect) — tek vuruşta kendini öldürebilir"))
        } else if lower.contains("cannot regenerate") || lower.contains("no regeneration") {
            Some((ModSeverity::Critical, 40, "Can/Mana/ES yenilenmesi kapalı"))
        } else if lower.contains("maximum player resistances") || lower.contains("-max") && lower.contains("res") {
            Some((ModSeverity::Critical, 40, "Maksimum direnci düşürür (ani ölüm riski)"))
        } else if lower.contains("penetrate") && lower.contains("resistance") {
            Some((ModSeverity::Critical, 35, "Düşmanlar direnci deler"))
        } else if lower.contains("less recovery rate") {
            Some((ModSeverity::High, 25, "Can/ES/Mana toparlanma hızını ciddi azaltır"))
        } else if lower.contains("critical strike") && (lower.contains("chance") || lower.contains("multiplier")) {
            Some((ModSeverity::High, 25, "Yüksek kritik hasar riski"))
        } else if lower.contains("gain") && lower.contains("as extra") {
            Some((ModSeverity::High, 22, "Düşmanlara ekstra element/kaos hasarı"))
        } else if (lower.contains("attack speed") || lower.contains("cast speed") || lower.contains("movement speed"))
            && lower.contains("monster")
        {
            Some((ModSeverity::High, 20, "Hızlı düşmanlar tepki süresini kısaltır"))
        } else if lower.contains("temporal chains") || lower.contains("vulnerability") || lower.contains("elemental weakness") {
            Some((ModSeverity::High, 20, "Lanet (Curse) etkisi altında oynanış"))
        } else if lower.contains("reduced") && lower.contains("armour") || lower.contains("less block") {
            Some((ModSeverity::Medium, 12, "Savunma katmanı zayıflar"))
        } else if lower.contains("chilled ground") || lower.contains("burning ground") || lower.contains("shocked ground") {
            Some((ModSeverity::Medium, 10, "Zemin hasarı / yavaşlatma"))
        } else if lower.contains("more monster life") || lower.contains("energy shield") && lower.contains("monster") {
            Some((ModSeverity::Medium, 10, "Düşmanlar daha tanky (temizleme süresi uzar)"))
        } else {
            None
        };

        if let Some((sev, pts, reason)) = matched {
            danger_score += pts;
            warnings.push(WaystoneWarning {
                severity: sev,
                mod_line: line.to_string(),
                reason: reason.to_string(),
            });
        }
    }

    warnings.sort_by(|a, b| b.severity.cmp(&a.severity));

    let verdict = if warnings.iter().any(|w| w.severity == ModSeverity::Critical) || danger_score >= 60 {
        "TEHLİKELİ — REROLL / ATLA".to_string()
    } else if danger_score >= 25 {
        "DİKKATLİ OL — ORTA RİSK".to_string()
    } else {
        "GÜVENLİ — KOŞULABİLİR".to_string()
    };

    WaystoneReport {
        title,
        waystone_drop_pct,
        warnings,
        danger_score,
        verdict,
    }
}

pub fn build_waystone_regex(avoid_tokens: &[&str], want_tokens: &[&str], min_drop_pct: Option<u32>) -> String {
    let mut parts = Vec::new();
    let avoid_clean: Vec<&str> = avoid_tokens.iter().copied().filter(|s| !s.trim().is_empty()).collect();
    if !avoid_clean.is_empty() {
        parts.push(format!("\"!{}\"", avoid_clean.join("|")));
    }
    let want_clean: Vec<&str> = want_tokens.iter().copied().filter(|s| !s.trim().is_empty()).collect();
    if !want_clean.is_empty() {
        parts.push(format!("\"{}\"", want_clean.join("|")));
    }
    if let Some(pct) = min_drop_pct {
        if pct >= 100 {
            let tens = (pct / 10) % 10;
            parts.push(format!("\"e dr.*([1-9][{tens}-9]\\d|[2-9]\\d\\d)%\""));
        } else if pct > 0 {
            let tens = pct / 10;
            parts.push(format!("\"e dr.*([{tens}-9]\\d|\\d\\d\\d)%\""));
        }
    }
    parts.join(" ")
}

// ===========================================================================
// 2. Eşya Karşılaştırma / Upgrade Hesaplayıcı
// ===========================================================================

#[derive(Debug, Clone, Default)]
pub struct ItemStatProfile {
    pub life: f32,
    pub es: f32,
    pub mana: f32,
    pub armour: f32,
    pub evasion: f32,
    pub total_ele_res: f32,
    pub chaos_res: f32,
    pub move_speed: f32,
    pub atk_cast_speed: f32,
    pub crit_chance: f32,
    pub phys_or_ele_dmg: f32,
    pub attributes: f32,
    pub spirit: f32,
}

#[derive(Debug, Clone)]
pub struct StatDelta {
    pub label: String,
    pub equipped: f32,
    pub candidate: f32,
    pub delta: f32,
}

#[derive(Debug, Clone)]
pub struct ItemComparison {
    pub equipped_name: String,
    pub candidate_name: String,
    pub deltas: Vec<StatDelta>,
}

fn extract_first_number(s: &str) -> Option<f32> {
    let mut buf = String::new();
    let mut started = false;
    for ch in s.chars() {
        if ch.is_ascii_digit() || (ch == '.' && started) {
            buf.push(ch);
            started = true;
        } else if ch == '-' && !started {
            buf.push(ch);
            started = true;
        } else if started {
            break;
        }
    }
    if buf.is_empty() || buf == "-" {
        None
    } else {
        buf.parse::<f32>().ok()
    }
}

fn extract_range_avg(s: &str) -> Option<f32> {
    // Örn: "Adds 12 to 24 Fire Damage" -> (12+24)/2 = 18
    let mut nums = Vec::new();
    let mut cur = String::new();
    for ch in s.chars() {
        if ch.is_ascii_digit() || ch == '.' {
            cur.push(ch);
        } else if !cur.is_empty() {
            if let Ok(v) = cur.parse::<f32>() {
                nums.push(v);
            }
            cur.clear();
        }
    }
    if !cur.is_empty() {
        if let Ok(v) = cur.parse::<f32>() {
            nums.push(v);
        }
    }
    if nums.len() >= 2 {
        Some((nums[0] + nums[1]) * 0.5)
    } else {
        nums.first().copied()
    }
}

pub fn extract_stat_profile_from_lines<'a, I: IntoIterator<Item = &'a str>>(lines: I) -> ItemStatProfile {
    let mut p = ItemStatProfile::default();
    for raw in lines {
        let l = raw.trim();
        let lower = l.to_lowercase();
        if lower.is_empty()
            || lower.starts_with("requires")
            || lower.starts_with("item level")
            || lower.starts_with("rarity:")
            || lower.starts_with("sockets:")
        {
            continue;
        }
        // Yerel zırh/kaçınma satırları ("Armour: 420" veya "+45 to Armour")
        if lower.starts_with("armour:") || lower.contains("to armour") {
            if let Some(v) = extract_first_number(&lower) {
                p.armour += v;
            }
        } else if lower.starts_with("evasion rating:") || lower.contains("to evasion rating") {
            if let Some(v) = extract_first_number(&lower) {
                p.evasion += v;
            }
        } else if lower.starts_with("energy shield:") || lower.contains("to maximum energy shield") {
            if let Some(v) = extract_first_number(&lower) {
                p.es += v;
            }
        } else if lower.contains("to maximum life") {
            if let Some(v) = extract_first_number(&lower) {
                p.life += v;
            }
        } else if lower.contains("to maximum mana") {
            if let Some(v) = extract_first_number(&lower) {
                p.mana += v;
            }
        } else if lower.contains("to spirit") {
            if let Some(v) = extract_first_number(&lower) {
                p.spirit += v;
            }
        } else if lower.contains("to all elemental resistances") {
            if let Some(v) = extract_first_number(&lower) {
                p.total_ele_res += v * 3.0;
            }
        } else if lower.contains("to fire resistance")
            || lower.contains("to cold resistance")
            || lower.contains("to lightning resistance")
        {
            if let Some(v) = extract_first_number(&lower) {
                p.total_ele_res += v;
            }
        } else if lower.contains("to chaos resistance") {
            if let Some(v) = extract_first_number(&lower) {
                p.chaos_res += v;
            }
        } else if lower.contains("increased movement speed") {
            if let Some(v) = extract_first_number(&lower) {
                p.move_speed += v;
            }
        } else if lower.contains("increased attack speed") || lower.contains("increased cast speed") {
            if let Some(v) = extract_first_number(&lower) {
                p.atk_cast_speed += v;
            }
        } else if lower.contains("critical hit chance") || lower.contains("critical strike chance") {
            if let Some(v) = extract_first_number(&lower) {
                p.crit_chance += v;
            }
        } else if lower.contains("adds ") && lower.contains("damage") {
            if let Some(v) = extract_range_avg(&lower) {
                p.phys_or_ele_dmg += v;
            }
        } else if lower.contains("to all attributes") {
            if let Some(v) = extract_first_number(&lower) {
                p.attributes += v * 3.0;
            }
        } else if lower.contains("to strength") || lower.contains("to dexterity") || lower.contains("to intelligence") {
            if let Some(v) = extract_first_number(&lower) {
                p.attributes += v;
            }
        }
    }
    p
}

pub fn compare_candidate_to_equipped(candidate_raw: &str, equipped: &ItemEntry) -> Result<ItemComparison> {
    let cand_lines: Vec<&str> = candidate_raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && *l != "--------")
        .collect();
    if cand_lines.is_empty() {
        return Err(anyhow!("Karşılaştırmak için geçerli bir eşya metni yapıştır."));
    }
    let candidate_name = cand_lines
        .iter()
        .find(|l| !l.starts_with("Item Class:") && !l.starts_with("Rarity:"))
        .copied()
        .unwrap_or("Aday Eşya")
        .to_string();

    let cand_prof = extract_stat_profile_from_lines(cand_lines);

    let mut eq_lines: Vec<&str> = Vec::new();
    for m in &equipped.mods_grouped {
        eq_lines.push(m.text.as_str());
    }
    let eq_prof = extract_stat_profile_from_lines(eq_lines);

    let pairs = [
        ("Maximum Life", eq_prof.life, cand_prof.life),
        ("Energy Shield", eq_prof.es, cand_prof.es),
        ("Maximum Mana", eq_prof.mana, cand_prof.mana),
        ("Spirit", eq_prof.spirit, cand_prof.spirit),
        ("Armour", eq_prof.armour, cand_prof.armour),
        ("Evasion", eq_prof.evasion, cand_prof.evasion),
        ("Toplam Ele Res (%)", eq_prof.total_ele_res, cand_prof.total_ele_res),
        ("Chaos Res (%)", eq_prof.chaos_res, cand_prof.chaos_res),
        ("Movement Speed (%)", eq_prof.move_speed, cand_prof.move_speed),
        ("Attack/Cast Speed (%)", eq_prof.atk_cast_speed, cand_prof.atk_cast_speed),
        ("Crit Chance (%)", eq_prof.crit_chance, cand_prof.crit_chance),
        ("Ort. Flat Hasar", eq_prof.phys_or_ele_dmg, cand_prof.phys_or_ele_dmg),
        ("Toplam Attribute", eq_prof.attributes, cand_prof.attributes),
    ];

    let deltas = pairs
        .into_iter()
        .filter(|(_, a, b)| *a != 0.0 || *b != 0.0)
        .map(|(label, equipped_v, candidate_v)| StatDelta {
            label: label.to_string(),
            equipped: equipped_v,
            candidate: candidate_v,
            delta: candidate_v - equipped_v,
        })
        .collect();

    Ok(ItemComparison {
        equipped_name: format!("[{}] {}", equipped.slot, equipped.name),
        candidate_name,
        deltas,
    })
}

// ===========================================================================
// 3. Atlas / Endgame Boss & Mekanik Kopya Kağıdı (Cheat Sheet)
// ===========================================================================

#[derive(Debug, Clone)]
pub struct CheatSheetSection {
    pub title: &'static str,
    pub subtitle: &'static str,
    pub bullets: &'static [&'static str],
}

pub fn cheat_sheets() -> Vec<CheatSheetSection> {
    vec![
        CheatSheetSection {
            title: "1.0: Conquerors of Wraeclast & Atlas Reforged",
            subtitle: "Yeni Lig, 75 Puan Atlas, 6 Act & 6 Charm",
            bullets: &[
                "Conquerors of Wraeclast: Varric ile Karui/Ezomyte/Maraketh birlikleri topla; 100+ kaleyi kuşatıp global Item Rarity ve özel haritalar aç.",
                "Campaign (1.0): Interlude'lar kaldırıldı; Act 5 & Act 6 (Oriath) eklendi. Haritalardaki Supply Cache'leri topla.",
                "Atlas Reforged: Eski 300+ düğümlü ağaç 75 puanlık yoğun Atlas ağacına indirildi; lig mekanik hub'larına (Breach/Ritual vb.) doğrudan gidilebiliyor.",
                "Pinnacle Bosslar 3 Atlas puanı verir; Death Recap ile ölüm sebebini ve hasar tipini görebilirsin.",
                "1.0 Denge: Maksimum 6 Charm Slotu; Spell Gem sınırları (Staff +4, Wand +3, Focus +1); Jewel'larda Crit Chance artık yok; Bleed 2x güçlendi.",
            ],
        },
        CheatSheetSection {
            title: "Trial of the Sekhemas",
            subtitle: "Honour & Relic Yönetimi",
            bullets: &[
                "Relic'lerde öncelik: Honour Resistance (%75 cap) + Maximum Honour + Boss Damage.",
                "Oda seçiminde 'Merchant' ve 'Sacred Water' odalarını erken topla; Boons al.",
                "Kaçınılacak Affliction'lar: 'Random Room', 'No Armour/ES', 'Reduced Movement Speed', 'Lose Honour on Hit'.",
                "Zarokh (4. Kat Boss): Saat mekaniğinde zaman yavaşlarken tüm kum saatlerine hızlıca dokun.",
            ],
        },
        CheatSheetSection {
            title: "Trial of Chaos",
            subtitle: "Ultimatum & Soul Core",
            bullets: &[
                "Ödül odaklı git: Soul Core ve Vaal / Fate parçaları yüksek getirili.",
                "Tehlikeli Tribulation'lar: 'Volatile Fiends', 'Stalking Shade', 'Petrifying Statues', 'Reduced Recovery'.",
                "Escort / Survive odalarında hareket hızı ve stun/slow koruması kritik.",
            ],
        },
        CheatSheetSection {
            title: "Breach & Delirium",
            subtitle: "Harita İçi Mekanikler & Ödüller",
            bullets: &[
                "Breach: Kenarlardaki elleri aç, nadir düşmanlardan Breach Splinter (300 -> Breachstone) ve Catalyst topla.",
                "Breach Boss (Xesht): Fiziksel/Soğuk/Yıldırım alan saldırılarından yanlara kaç; el düşüşünü takip et.",
                "Delirium: Waystone'ları Distilled Emotions ile 'Instill' ederek ekstra mod + Delirious % ekle; Simulacrum Splinter biriktir.",
            ],
        },
        CheatSheetSection {
            title: "Ritual & Expedition",
            subtitle: "Tribute & Patlayıcı Önceliği",
            bullets: &[
                "Ritual: Önce Boss'a yakın sunağı yaparsan diğer sunaklarda da Boss spawn olur (daha çok Tribute).",
                "Değerli eşyaları (Omen, Audience with the King, Divine) alamıyorsan mutlaka 'Defer' et.",
                "Expedition: Önce büyük kafataslı Runic Monster direklerini ve Logbook/Currency Remnant'larını patlat.",
                "DİKKAT: 'Monsters are Immune to [Senin Hasar Tipin]' Remnant'ını patlatma!",
            ],
        },
        CheatSheetSection {
            title: "Atlas, Tablet & Pinnacle Bosslar",
            subtitle: "Citadel & Arbiter of Ash",
            bullets: &[
                "Precursor Tablet'leri Tower'lara takarak çevredeki haritalara Quantity, Rarity ve Breach/Ritual ekle.",
                "Citadel'ler (Copper / Iron / Stone): Crisis Fragment düşürür; Waystone Drop Chance % yüksek tut.",
                "Arbiter of Ash (Burning Monolith): 3 farklı Crisis Fragment ile açılır; ateş koridoru ve zamanlı patlamalarda kenarlara kaç.",
            ],
        },
    ]
}

// ===========================================================================
// 4. PoE 2 Crafting Asistanı
// ===========================================================================

#[derive(Debug, Clone)]
pub struct CraftingGuide {
    pub slot: &'static str,
    pub min_ilvl: &'static str,
    pub steps: &'static [&'static str],
    pub key_omens: &'static [&'static str],
}

pub fn crafting_guides() -> Vec<CraftingGuide> {
    vec![
        CraftingGuide {
            slot: "Silah (Sword / Dagger / Bow / Quarterstaff / Wand / Mace)",
            min_ilvl: "ilvl 81-82+ (1.0: Staff max +4, Wand max +3, Focus max +1 Gem)",
            steps: &[
                "1) Beyaz (Normal) yüksek ilvl taban bul -> Orb of Transmutation + Orb of Augmentation ile 2 iyi prefix/suffix yakala.",
                "2) Tek mod beyaz tabanda garantili mod için uygun Essence (Phys / Fire / Cold / Lightning / Caster) kullan.",
                "3) İyi 2 modlu Magic eşyaya Greater Essence veya Regal Orb atıp Rare yap.",
                "4) Boş slotları Exalted Orb ile doldur; kötü düşük tier mod gelirse Omen of Whittling + Chaos Orb ile temizle.",
                "5) 1.0 Notu: Duelist (Sword) ve Shadow (Dagger/Trap) tabanlarında Flat Phys + Attack Speed öncelikli; Caster silahlarda +Gem sınırlarını (+4/+3/+1) unutma.",
            ],
            key_omens: &[
                "Omen of Whittling: Bir sonraki Chaos Orb'un en düşük level modifier'ı silmesini sağlar.",
                "Omen of Sinistral / Dextral Exaltation: Exalted Orb'un yalnızca Prefix veya Suffix eklemesini sağlar.",
            ],
        },
        CraftingGuide {
            slot: "Boots (Hareket Hızı & Direnç)",
            min_ilvl: "ilvl 82+ (%35 Movement Speed için)",
            steps: &[
                "1) Saf ES / Evasion / Armour tabanında Transmute + Augment ile %30-%35 Movement Speed yakala.",
                "2) Regal Orb veya Greater Essence of Speed/Resistance ile Rare'e çevir.",
                "3) Prefix'te Life/ES, Suffix'te 2+ Elemental/Chaos Resistance için Exalted ekle.",
            ],
            key_omens: &[
                "Omen of Sinistral Erasure: Chaos Orb kullanırken yalnızca Prefix siler.",
                "Omen of Dextral Erasure: Chaos Orb kullanırken yalnızca Suffix siler.",
            ],
        },
        CraftingGuide {
            slot: "Body Armour / Helmet / Gloves",
            min_ilvl: "ilvl 80+ (T1 Life / Flat+Percent Defans için)",
            steps: &[
                "1) Yüksek base defanslı (ör. Expert / Advanced taban) beyaz eşyaya Essence veya Transmute+Augment uygula.",
                "2) Prefix tarafında Maximum Life + % Defans + Flat Defans (veya Spirit) hedefle.",
                "3) Suffix tarafında Direnç + Attribute / Attack Speed (Gloves) / Crit (Helmet) için Exalted kullan.",
            ],
            key_omens: &[
                "Omen of Greater Exaltation: Tek Exalted Orb ile 2 mod birden ekler (maliyet düşürür).",
            ],
        },
        CraftingGuide {
            slot: "Rings & Amulet",
            min_ilvl: "ilvl 79-82+ (+3 Skill Level / T1 Flat Dmg / Spirit)",
            steps: &[
                "1) Amulet'te hedef: +Skill Gems, Spirit, Life/ES, Crit Multiplier; ardından Distilled Emotions ile Notable Anoint yap!",
                "2) Ring'lerde hedef: Flat Attack Damage (Breach Ring çok güçlü), Life/Mana, Dirençler ve Attribute.",
                "3) Breach Ring'lere Catalyst basarak %40 kaliteye kadar statları güçlendir.",
            ],
            key_omens: &[
                "Omen of Whittling + Chaos Orb: +Skill veya T1 Life dışındaki çöp modu değiştirme.",
            ],
        },
    ]
}

// ===========================================================================
// 5. Loot Filter Yöneticisi
// ===========================================================================

#[derive(Debug, Clone)]
pub struct LootFilterInfo {
    pub name: String,
    pub size_kb: u64,
    pub show_blocks: usize,
    pub hide_blocks: usize,
    pub sound_blocks: usize,
    pub strictness_hint: String,
}

pub fn poe2_filter_dir() -> PathBuf {
    let user_profile = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".to_string());
    let primary = PathBuf::from(&user_profile)
        .join("Documents")
        .join("My Games")
        .join("Path of Exile 2");
    if primary.is_dir() {
        return primary;
    }
    let onedrive = PathBuf::from(&user_profile)
        .join("OneDrive")
        .join("Documents")
        .join("My Games")
        .join("Path of Exile 2");
    if onedrive.is_dir() {
        return onedrive;
    }
    primary
}

pub fn scan_poe2_filters() -> (PathBuf, Vec<LootFilterInfo>) {
    let dir = poe2_filter_dir();
    let mut list = Vec::new();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return (dir, list);
    };
    for ent in entries.flatten() {
        let p = ent.path();
        let is_filter = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("filter"))
            .unwrap_or(false);
        if !is_filter {
            continue;
        }
        let size_kb = ent.metadata().map(|m| m.len() / 1024).unwrap_or(0);
        let text = std::fs::read_to_string(&p).unwrap_or_default();
        let mut show_blocks = 0usize;
        let mut hide_blocks = 0usize;
        let mut sound_blocks = 0usize;
        for line in text.lines() {
            let t = line.trim();
            if t.starts_with("Show") {
                show_blocks += 1;
            } else if t.starts_with("Hide") {
                hide_blocks += 1;
            } else if t.contains("PlayAlertSound") || t.contains("CustomAlertSound") {
                sound_blocks += 1;
            }
        }
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("filter")
            .to_string();
        let lower_name = name.to_lowercase();
        let strictness_hint = if lower_name.contains("uber") {
            "Uber Strict".to_string()
        } else if lower_name.contains("very") {
            "Very Strict".to_string()
        } else if lower_name.contains("strict") {
            "Strict".to_string()
        } else if hide_blocks > show_blocks {
            "Sıkı (Hide ağırlıklı)".to_string()
        } else {
            "Standart / Semi-Strict".to_string()
        };
        list.push(LootFilterInfo {
            name,
            size_kb,
            show_blocks,
            hide_blocks,
            sound_blocks,
            strictness_hint,
        });
    }
    list.sort_by(|a, b| a.name.cmp(&b.name));
    (dir, list)
}

pub fn open_folder_in_explorer(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer").arg(dir).spawn();
    }
}

// ===========================================================================
// 6. Kısayol Makroları (İzinli Tek-Eylem Chat Komutları)
// ===========================================================================

#[cfg(windows)]
fn write_clipboard_text(text: &str) -> Result<()> {
    use windows_sys::Win32::Foundation::HGLOBAL;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    const CF_UNICODETEXT: u32 = 13;

    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = wide.len() * 2;
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return Err(anyhow!("Pano açılamadı."));
        }
        EmptyClipboard();
        let hmem: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, byte_len);
        if hmem.is_null() {
            CloseClipboard();
            return Err(anyhow!("Pano belleği ayrılamadı."));
        }
        let ptr = GlobalLock(hmem) as *mut u16;
        if ptr.is_null() {
            CloseClipboard();
            return Err(anyhow!("Pano belleği kilitlenemedi."));
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        GlobalUnlock(hmem);
        SetClipboardData(CF_UNICODETEXT, hmem as _);
        CloseClipboard();
    }
    Ok(())
}

#[cfg(windows)]
pub fn send_poe_chat_command(command: &str) -> Result<()> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_CONTROL,
        VK_RETURN, VK_V,
    };

    let cmd = command.trim();
    if cmd.is_empty() {
        return Err(anyhow!("Boş komut gönderilemez."));
    }

    write_clipboard_text(cmd)?;

    // PoE 2 penceresini öne getirmeyi dene (bulunamazsa aktif pencereye gönderir)
    focus_poe_window_if_present();
    std::thread::sleep(std::time::Duration::from_millis(60));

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

    unsafe {
        let open_chat = [make_key(VK_RETURN, 0), make_key(VK_RETURN, KEYEVENTF_KEYUP)];
        SendInput(
            open_chat.len() as u32,
            open_chat.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
        std::thread::sleep(std::time::Duration::from_millis(35));

        let paste = [
            make_key(VK_CONTROL, 0),
            make_key(VK_V, 0),
            make_key(VK_V, KEYEVENTF_KEYUP),
            make_key(VK_CONTROL, KEYEVENTF_KEYUP),
        ];
        SendInput(
            paste.len() as u32,
            paste.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
        std::thread::sleep(std::time::Duration::from_millis(35));

        let send_chat = [make_key(VK_RETURN, 0), make_key(VK_RETURN, KEYEVENTF_KEYUP)];
        SendInput(
            send_chat.len() as u32,
            send_chat.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn send_poe_chat_command(_command: &str) -> Result<()> {
    Err(anyhow!("Makro gönderimi yalnızca Windows'ta desteklenir."))
}

#[cfg(windows)]
fn focus_poe_window_if_present() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow};

    for title in ["Path of Exile 2", "Path of Exile"] {
        let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let hwnd = FindWindowW(std::ptr::null(), wide.as_ptr());
            if !hwnd.is_null() {
                SetForegroundWindow(hwnd);
                break;
            }
        }
    }
}

// ===========================================================================
// 7. Currency & Stash Değer Özeti
// ===========================================================================

#[derive(Debug, Clone)]
pub struct StashLineSummary {
    pub name: String,
    pub count: u32,
    pub total_exalted: f32,
}

#[derive(Debug, Clone)]
pub struct StashSummary {
    pub items: Vec<StashLineSummary>,
    pub total_exalted: f32,
    pub total_divine: f32,
}

pub fn summarize_stash_text(raw: &str, exalted_per_divine: f32) -> StashSummary {
    let mut counts: HashMap<String, (u32, f32)> = HashMap::new();
    let ratio = exalted_per_divine.max(1.0);

    let known_rates = |lower: &str| -> Option<(&'static str, f32)> {
        if lower.contains("mirror of kalandra") {
            Some(("Mirror of Kalandra", ratio * 800.0))
        } else if lower.contains("divine orb") {
            Some(("Divine Orb", ratio))
        } else if lower.contains("perfect jeweller") {
            Some(("Perfect Jeweller's Orb", ratio * 0.45))
        } else if lower.contains("greater jeweller") {
            Some(("Greater Jeweller's Orb", 12.0))
        } else if lower.contains("exalted orb") {
            Some(("Exalted Orb", 1.0))
        } else if lower.contains("chaos orb") {
            Some(("Chaos Orb", 0.5))
        } else if lower.contains("vaal orb") {
            Some(("Vaal Orb", 0.35))
        } else if lower.contains("orb of alchemy") {
            Some(("Orb of Alchemy", 0.25))
        } else if lower.contains("regal orb") {
            Some(("Regal Orb", 0.2))
        } else if lower.contains("gemcutter") {
            Some(("Gemcutter's Prism", 1.5))
        } else if lower.contains("breachstone") {
            Some(("Breachstone", ratio * 0.4))
        } else if lower.contains("simulacrum") && !lower.contains("splinter") {
            Some(("Simulacrum", ratio * 0.5))
        } else if lower.contains("audience with the king") {
            Some(("Audience with the King", ratio * 1.2))
        } else {
            None
        }
    };

    // Tekil Ctrl+C blokları veya satır bazlı özet ("Divine Orb x3" / "Stack Size: 12/20")
    let blocks: Vec<&str> = raw.split("Rarity:").collect();
    if blocks.len() > 1 {
        for blk in blocks.into_iter().skip(1) {
            let mut stack = 1u32;
            let mut matched: Option<(&'static str, f32)> = None;
            for line in blk.lines().map(str::trim) {
                let low = line.to_lowercase();
                if low.starts_with("stack size:") {
                    if let Some(n) = extract_first_number(&low) {
                        stack = (n as u32).max(1);
                    }
                } else if matched.is_none() {
                    matched = known_rates(&low);
                }
            }
            if let Some((canon, rate)) = matched {
                let entry = counts.entry(canon.to_string()).or_insert((0, rate));
                entry.0 += stack;
            }
        }
    } else {
        for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let low = line.to_lowercase();
            if let Some((canon, rate)) = known_rates(&low) {
                let qty = extract_first_number(&low).map(|n| (n as u32).max(1)).unwrap_or(1);
                let entry = counts.entry(canon.to_string()).or_insert((0, rate));
                entry.0 += qty;
            }
        }
    }

    let mut items: Vec<StashLineSummary> = counts
        .into_iter()
        .map(|(name, (count, rate))| StashLineSummary {
            name,
            count,
            total_exalted: count as f32 * rate,
        })
        .collect();
    items.sort_by(|a, b| {
        b.total_exalted
            .partial_cmp(&a.total_exalted)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let total_exalted: f32 = items.iter().map(|i| i.total_exalted).sum();
    let total_divine = total_exalted / ratio;
    StashSummary {
        items,
        total_exalted,
        total_divine,
    }
}

// ===========================================================================
// 8. Run / Map Zamanlayıcı, Drop Logu & Seviye Rehberi
// ===========================================================================

#[derive(Debug, Clone)]
pub struct CompletedRun {
    pub zone: String,
    pub duration_secs: u64,
}

#[derive(Debug, Clone)]
pub struct RunTimerState {
    pub active_zone: Option<String>,
    pub started_at: Option<Instant>,
    pub completed: Vec<CompletedRun>,
    pub drop_logs: Vec<String>,
    pub current_level: Option<(String, u32)>,
    pub level_tip: Option<String>,
}

impl Default for RunTimerState {
    fn default() -> Self {
        Self {
            active_zone: None,
            started_at: None,
            completed: Vec::new(),
            drop_logs: Vec::new(),
            current_level: None,
            level_tip: None,
        }
    }
}

impl RunTimerState {
    pub fn on_zone_entered(&mut self, zone: &str) {
        let now = Instant::now();
        if let (Some(prev), Some(st)) = (self.active_zone.take(), self.started_at.take()) {
            let secs = now.duration_since(st).as_secs();
            if secs >= 5 && !is_town_or_hideout(&prev) {
                self.completed.insert(
                    0,
                    CompletedRun {
                        zone: prev,
                        duration_secs: secs,
                    },
                );
                if self.completed.len() > 30 {
                    self.completed.truncate(30);
                }
            }
        }
        if !is_town_or_hideout(zone) {
            self.active_zone = Some(zone.to_string());
            self.started_at = Some(now);
        }
    }

    pub fn active_elapsed_secs(&self) -> u64 {
        self.started_at.map(|st| st.elapsed().as_secs()).unwrap_or(0)
    }

    pub fn avg_duration_secs(&self) -> u64 {
        if self.completed.is_empty() {
            return 0;
        }
        let sum: u64 = self.completed.iter().map(|r| r.duration_secs).sum();
        sum / self.completed.len() as u64
    }
}

pub fn is_town_or_hideout(zone: &str) -> bool {
    let low = zone.to_lowercase();
    low.contains("hideout")
        || low.contains("encampment")
        || low.contains("caravan")
        || low.contains("ziggurat refuge")
        || low.contains("kingsmarch")
        || low == "oriath"
        || low.contains("oriath docks")
}

pub fn format_duration(secs: u64) -> String {
    let m = secs / 60;
    let s = secs % 60;
    format!("{m:02}:{s:02}")
}

pub fn build_level_up_tip(
    level: u32,
    keystones: &[String],
    notables: &[String],
    skills: &[SkillGroup],
) -> String {
    let mut parts = vec![format!("Seviye {level} oldu! +1 Pasif Puanı")];
    if let Some(ks) = keystones.first() {
        parts.push(format!("Keystone hedefi: {ks}"));
    } else if let Some(nt) = notables.first() {
        parts.push(format!("Öncelikli Notable: {nt}"));
    }
    if let Some(sg) = skills.first() {
        let active_gems: Vec<&str> = sg
            .gems
            .iter()
            .filter(|g| !g.is_support)
            .take(2)
            .map(|g| g.name.as_str())
            .collect();
        if !active_gems.is_empty() {
            parts.push(format!("Ana Gem: {}", active_gems.join(", ")));
        }
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pob::{ModGroup, ModLine};

    #[test]
    fn waystone_flags_critical_mods_and_builds_regex() {
        let sample = "Rarity: Rare\nDeadly Waystone\n--------\nWaystone Drop Chance: +140%\nMonsters reflect 18% of Elemental Damage\nPlayers cannot Regenerate Life, Mana or Energy Shield\nMonsters have 30% increased Attack Speed";
        let rep = analyze_waystone_mods(sample);
        assert_eq!(rep.waystone_drop_pct, Some(140));
        assert!(rep.danger_score >= 85);
        assert!(rep.verdict.contains("TEHLİKELİ"));
        assert_eq!(rep.warnings[0].severity, ModSeverity::Critical);

        let rx = build_waystone_regex(&["reflect", "no reg"], &["quantity"], Some(120));
        assert!(rx.contains("\"!reflect|no reg\""));
        assert!(rx.contains("\"quantity\""));
    }

    #[test]
    fn compares_candidate_against_equipped_item() {
        let equipped = ItemEntry {
            slot: "Boots".to_string(),
            name: "Old Boots".to_string(),
            rarity: "RARE".to_string(),
            base: "Greaves".to_string(),
            is_unique: false,
            mods_grouped: vec![
                ModLine { group: ModGroup::Explicit, text: "+40 to Maximum Life".to_string() },
                ModLine { group: ModGroup::Explicit, text: "20% increased Movement Speed".to_string() },
                ModLine { group: ModGroup::Explicit, text: "+25% to Fire Resistance".to_string() },
            ],
            trade_url: String::new(),
            trade_url_min80: String::new(),
            priority: 1,
        };
        let cand = "Item Class: Boots\nRarity: Rare\nSwift Greaves\n--------\n+75 to Maximum Life\n35% increased Movement Speed\n+30% to Cold Resistance\n+25% to Fire Resistance";
        let cmp = compare_candidate_to_equipped(cand, &equipped).unwrap();
        let life = cmp.deltas.iter().find(|d| d.label == "Maximum Life").unwrap();
        assert_eq!(life.delta, 35.0);
        let ms = cmp.deltas.iter().find(|d| d.label.contains("Movement")).unwrap();
        assert_eq!(ms.delta, 15.0);
        let res = cmp.deltas.iter().find(|d| d.label.contains("Ele Res")).unwrap();
        assert_eq!(res.delta, 30.0);
    }

    #[test]
    fn summarizes_stash_currency_text() {
        let raw = "Divine Orb x2\nExalted Orb x15\nChaos Orb x10";
        let sum = summarize_stash_text(raw, 100.0);
        assert!((sum.total_exalted - 220.0).abs() < 0.01);
        assert!((sum.total_divine - 2.2).abs() < 0.01);
    }

    #[test]
    fn run_timer_ignores_towns_and_records_maps() {
        let mut rt = RunTimerState::default();
        rt.on_zone_entered("The Ziggurat Refuge");
        assert!(rt.active_zone.is_none());
        rt.on_zone_entered("Savannah");
        assert_eq!(rt.active_zone.as_deref(), Some("Savannah"));
    }
}
