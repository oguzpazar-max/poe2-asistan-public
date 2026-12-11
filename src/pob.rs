//! PoB tarafı: PoB kodu / pobb.in linki / Mobalytics sayfası çözme,
//! XML parse etme ve Trade linkli varyant listesi üretme.
//! Python `pob_analyzer.py` portudur; iki Python dosyası arasındaki
//! uyumsuz API (pot.py: summary/specs/item_sets <-> pob_analyzer.py:
//! level/tree_phases/variants) burada tek tipte birleştirilmiştir.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use flate2::read::ZlibDecoder;
use serde_json::Value;

use crate::trade::{self, StatGroups};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModGroup {
    Enchant,
    Implicit,
    Explicit,
    Rune,
}

impl ModGroup {
    pub fn as_str(self) -> &'static str {
        match self {
            ModGroup::Enchant => "enchant",
            ModGroup::Implicit => "implicit",
            ModGroup::Explicit => "explicit",
            ModGroup::Rune => "rune",
        }
    }
    pub fn tag(self) -> &'static str {
        match self {
            ModGroup::Enchant => "[Enchant] ",
            ModGroup::Implicit => "[Implicit] ",
            ModGroup::Explicit => "",
            ModGroup::Rune => "[Rune] ",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ModLine {
    pub group: ModGroup,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct ItemEntry {
    pub slot: String,
    pub name: String,
    pub base: String,
    pub rarity: String,
    #[allow(dead_code)] // testlerde/parite kontrollerinde kullanılıyor
    pub is_unique: bool,
    pub mods_grouped: Vec<ModLine>,
    pub trade_url: String,
    pub trade_url_min80: String,
    pub priority: u8,
}

#[derive(Debug, Clone)]
pub struct GemEntry {
    pub name: String,
    pub level: String,
    pub quality: String,
    pub is_support: bool,
}

#[derive(Debug, Clone)]
pub struct SkillGroup {
    pub slot: String,
    pub label: String,
    pub gems: Vec<GemEntry>,
}

#[derive(Debug, Clone)]
pub struct TreeNodeInfo {
    pub name: String,
    pub is_keystone: bool,
}

impl ItemEntry {
    #[allow(dead_code)] // Python display_mods karşılığı; testlerde kullanılıyor
    pub fn display_mods(&self) -> Vec<String> {
        self.mods_grouped
            .iter()
            .map(|m| format!("{}{}", m.group.tag(), m.text))
            .collect()
    }
}

#[derive(Debug, Clone, Default)]
pub struct ItemSetResult {
    pub name: String,
    pub items: Vec<ItemEntry>,
    pub jewels: Vec<ItemEntry>,
    pub flasks: Vec<ItemEntry>,
    pub charms: Vec<ItemEntry>,
    pub skills: Vec<SkillGroup>,
}

#[derive(Debug, Clone, Default)]
pub struct AnalysisResult {
    pub level: String,
    pub class_name: String,
    pub ascendancy: String,
    pub tree_phases: Vec<String>,
    pub tree_keystones: Vec<String>,
    pub tree_notables: Vec<String>,
    pub variants: Vec<ItemSetResult>,
    // Jewel/Flask/Charm'lar varyantlar arası tekilleştirilerek global toplanır
    // (kullanıcının güncel pob_analyzer.py yapısıyla aynı).
    pub jewels: Vec<ItemEntry>,
    pub flasks: Vec<ItemEntry>,
    pub charms: Vec<ItemEntry>,
    pub skills: Vec<SkillGroup>,
}

impl AnalysisResult {
    /// pot.py'nin beklediği özet satırı (örn. "Karakter: ...").
    pub fn summary(&self) -> String {
        let mut s = format!("Seviye {} {}", self.level, self.class_name);
        if !self.ascendancy.is_empty() {
            s.push_str(&format!(" ({})", self.ascendancy));
        }
        s
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ParsedItem {
    name: String,
    base: String,
    rarity: String,
    is_unique: bool,
    mods_grouped: Vec<ModLine>,
}

const SKIP_PREFIXES: &[&str] = &[
    "Unique ID:", "Item Level:", "Quality:", "Sockets:", "LevelReq:", "Armour:",
    "Evasion:", "Energy Shield:", "Ward:", "Requires", "Prefix:", "Suffix:",
    "Crafted:", "Catalyst:", "CatalystQuality:", "Radius:", "Limited to:",
    "Corrupted", "Mirrored", "Split", "Note:", "Variant:", "Selected Variant:",
    "Has Alt Variant:",
    "Rune:", "Charm Slots:",
];

fn strip_brace_tags(text: &str) -> String {
    // {variant:1}, {crafted}, {rune}, {enchant} gibi etiketleri siler.
    let mut out = String::with_capacity(text.len());
    let mut depth = 0i32;
    for ch in text.chars() {
        match ch {
            '{' => depth += 1,
            '}' => {
                if depth > 0 {
                    depth -= 1;
                }
            }
            _ => {
                if depth == 0 {
                    out.push(ch);
                }
            }
        }
    }
    out
}

/// Tek bir PoB <Item> metnini parçalayıp modları gruplarına ayırır.
pub fn parse_pob_item_block(raw_text: &str) -> ParsedItem {
    let lines: Vec<&str> = raw_text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();

    let mut rarity = "RARE".to_string();
    let mut name = "Unknown Item".to_string();
    let mut base = String::new();

    let mut idx = 0usize;
    if idx < lines.len() && lines[idx].starts_with("Rarity:") {
        rarity = lines[idx]
            .split_once(':')
            .map(|(_, v)| v.trim().to_uppercase())
            .unwrap_or_else(|| "RARE".to_string());
        idx += 1;
    }
    if idx < lines.len() {
        name = lines[idx].to_string();
        idx += 1;
    }
    const BASE_SKIP: &[&str] = &[
        "Item Level:", "Quality:", "Sockets:", "LevelReq:", "Implicits:",
        "Unique ID:", "Crafted:", "Prefix:", "Suffix:", "Armour:", "Evasion:",
        "Energy Shield:", "Ward:", "Requires", "Charm Slots:", "Rune:", "{",
    ];
    if idx < lines.len() && !BASE_SKIP.iter().any(|p| lines[idx].starts_with(p)) {
        base = lines[idx].to_string();
        idx += 1;
    }

    let is_unique = rarity == "UNIQUE";
    let mut implicits_count: usize = 0;
    let mut in_implicits = false;
    let mut implicits_read: usize = 0;
    let mut mods_grouped: Vec<ModLine> = Vec::new();

    // Seçili varyant (örn. Prism of Belief gibi çok varyantlı eşyalarda
    // yalnızca seçili varyantın satırı gösterilmeli)
    let selected_variant: Option<u32> = lines.iter().find_map(|l| {
        l.strip_prefix("Selected Variant:")
            .and_then(|r| r.trim().parse::<u32>().ok())
    });
    let variant_tag_of = |ln: &str| -> Option<u32> {
        let start = ln.find("{variant:")? + "{variant:".len();
        let rest = &ln[start..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        digits.parse().ok()
    };

    for ln in &lines[idx..] {
        if let Some(rest) = ln.strip_prefix("Implicits:") {
            implicits_count = rest.trim().parse().unwrap_or(0);
            in_implicits = implicits_count > 0;
            implicits_read = 0;
            continue;
        }
        if SKIP_PREFIXES.iter().any(|p| ln.starts_with(p)) {
            continue;
        }
        // Seçili olmayan varyant satırlarını bütünüyle atla
        if let (Some(sel), Some(vn)) = (selected_variant, variant_tag_of(ln)) {
            if vn != sel {
                continue;
            }
        }

        let has_rune = ln.contains("{rune}") || ln.contains("Bonded:");
        let has_enchant = ln.contains("{enchant}");
        let clean_text = strip_brace_tags(ln).trim().to_string();
        if clean_text.is_empty() {
            continue;
        }

        // Rune/enchant satırları da Implicits kotasını tüketir
        // (örn. "{enchant}{rune}..." satırı tüketmezse ilk explicit
        // mod yanlışlıkla [Implicit] etiketi alır).
        let grp = if has_rune {
            if in_implicits {
                implicits_read += 1;
                if implicits_read >= implicits_count {
                    in_implicits = false;
                }
            }
            ModGroup::Rune
        } else if has_enchant {
            if in_implicits {
                implicits_read += 1;
                if implicits_read >= implicits_count {
                    in_implicits = false;
                }
            }
            ModGroup::Enchant
        } else if in_implicits {
            implicits_read += 1;
            if implicits_read >= implicits_count {
                in_implicits = false;
            }
            ModGroup::Implicit
        } else {
            ModGroup::Explicit
        };

        mods_grouped.push(ModLine {
            group: grp,
            text: clean_text,
        });
    }

    ParsedItem {
        name,
        base,
        rarity,
        is_unique,
        mods_grouped,
    }
}

pub fn slot_priority(slot_name: &str, is_unique: bool) -> u8 {
    let s = slot_name.to_lowercase();
    if is_unique {
        return 1;
    }
    if s.contains("weapon") {
        2
    } else if s.contains("boots") {
        3
    } else if s.contains("body") {
        4
    } else if s.contains("helmet") {
        5
    } else if s.contains("gloves") {
        6
    } else if s.contains("belt") {
        7
    } else if s.contains("amulet") {
        8
    } else if s.contains("ring") {
        9
    } else {
        10
    }
}

fn http_get_text(url: &str) -> Result<String> {
    let client = reqwest::blocking::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .timeout(std::time::Duration::from_secs(15))
        .build()?;
    let resp = client.get(url).send()?;
    if !resp.status().is_success() {
        return Err(anyhow!("HTTP {}", resp.status()));
    }
    Ok(resp.text()?)
}

/// pobb.in linkinden slug çeker; scheme olmasa da (`pobb.in/xxx`),
/// sonda `/` veya `?query` olsa da çalışır.
fn pobb_slug(text: &str) -> String {
    let t = text.trim();
    let t = t.split(['?', '#']).next().unwrap_or(t);
    let t = t.trim_end_matches('/');
    t.rsplit('/').next().unwrap_or(t).to_string()
}

/// pobb.in linkini, ham XML'i veya PoB kodunu XML metnine çözer.
pub fn decode_pob_to_xml(raw_input: &str) -> Result<String> {
    let mut text = raw_input.trim().to_string();
    // Base64 alfabesinde '.' olmadığı için "pobb.in" alt metni PoB kodunda geçemez;
    // scheme'siz linkler de burada yakalanır.
    if text.contains("pobb.in") {
        let slug = pobb_slug(&text);
        let raw_url = format!("https://pobb.in/{slug}/raw");
        text = http_get_text(&raw_url)
            .with_context(|| format!("pobb.in raw verisi alınamadı: {raw_url}"))?
            .trim()
            .to_string();
    }

    if text.starts_with('<') && text.contains("PathOfBuilding") {
        return Ok(text);
    }

    let mut b64 = text.replace('-', "+").replace('_', "/");
    while b64.len() % 4 != 0 {
        b64.push('=');
    }
    let compressed = STANDARD
        .decode(b64.as_bytes())
        .context("PoB kodu base64 olarak çözülemedi")?;
    let mut decoder = ZlibDecoder::new(&compressed[..]);
    let mut xml = String::new();
    decoder
        .read_to_string(&mut xml)
        .context("PoB kodu zlib olarak açılamadı")?;
    Ok(xml)
}

// ---------------------------------------------------------------------------
// Mobalytics (deneysel, Python portu)
// ---------------------------------------------------------------------------

fn find_key_recursive<'a>(obj: &'a Value, target_key: &str) -> Option<&'a Value> {
    match obj {
        Value::Object(map) => {
            if let Some(v) = map.get(target_key) {
                return Some(v);
            }
            map.values().find_map(|v| find_key_recursive(v, target_key))
        }
        Value::Array(items) => items.iter().find_map(|v| find_key_recursive(v, target_key)),
        _ => None,
    }
}

pub fn normalize_mobalytics_slot(raw_slot: &str) -> String {
    let s = raw_slot.trim().to_lowercase();
    if s == "mainhand" {
        return "Weapon 1".to_string();
    }
    if s == "offhand" {
        return "Weapon 2".to_string();
    }
    if s == "leftring" {
        return "Ring 1".to_string();
    }
    if s == "rightring" {
        return "Ring 2".to_string();
    }
    if s == "extraring" {
        return "Ring 3".to_string();
    }
    let clean: String = s
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    let mapped = match clean.as_str() {
        "weapon1" | "mainhand" | "weapon_1" => Some("Weapon 1"),
        "weapon2" | "offhand" | "weapon_2" => Some("Weapon 2"),
        "helmet" | "helm" | "head" => Some("Helmet"),
        "body" | "bodyarmour" | "body_armour" | "chest" => Some("Body Armour"),
        "gloves" | "hands" => Some("Gloves"),
        "boots" | "feet" => Some("Boots"),
        "amulet" | "neck" => Some("Amulet"),
        "ring1" | "ring_1" | "leftring" => Some("Ring 1"),
        "ring2" | "ring_2" | "rightring" => Some("Ring 2"),
        "belt" | "waist" => Some("Belt"),
        "flask1" | "flask_1" | "lifeflask" => Some("Flask 1"),
        "flask2" | "flask_2" | "manaflask" => Some("Flask 2"),
        "charm1" | "charm_1" => Some("Charm 1"),
        "charm2" | "charm_2" => Some("Charm 2"),
        "charm3" | "charm_3" => Some("Charm 3"),
        "charm4" | "charm_4" => Some("Charm 4"),
        "charm5" | "charm_5" => Some("Charm 5"),
        "charm6" | "charm_6" => Some("Charm 6"),
        _ => None,
    };
    if let Some(m) = mapped {
        return m.to_string();
    }
    if s.contains("jewel") {
        return if raw_slot.contains("Jewel") {
            raw_slot.to_string()
        } else {
            format!("Jewel {raw_slot}")
        };
    }
    if s.contains("flask") {
        return if s.contains('1') {
            "Flask 1".to_string()
        } else {
            "Flask 2".to_string()
        };
    }
    if s.contains("charm") {
        for i in ['1', '2', '3', '4', '5', '6'] {
            if s.contains(i) {
                return format!("Charm {i}");
            }
        }
        return "Charm 1".to_string();
    }
    let trimmed = raw_slot.trim();
    if trimmed.is_empty() {
        "Unknown".to_string()
    } else {
        trimmed.to_string()
    }
}

fn extract_lines(val: Option<&Value>) -> Vec<String> {
    let mut lines = Vec::new();
    match val {
        Some(Value::Array(items)) => {
            for entry in items {
                match entry {
                    Value::String(s) if !s.trim().is_empty() => lines.push(s.trim().to_string()),
                    Value::Object(map) => {
                        for key in ["text", "label", "stat", "description"] {
                            if let Some(Value::String(txt)) = map.get(key) {
                                if !txt.trim().is_empty() {
                                    lines.push(txt.trim().to_string());
                                }
                                break;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        Some(Value::String(s)) if !s.trim().is_empty() => lines.push(s.trim().to_string()),
        _ => {}
    }
    lines
}

fn first_present<'a>(obj: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| obj.get(*k)).filter(|v| !v.is_null())
}

fn slug_to_title(slug: &str) -> String {
    slug.trim()
        .split(['-', '_'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut ch = w.chars();
            match ch.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), ch.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn mobalytics_jewel_to_pob_text(jw: &Value) -> String {
    let is_unique = jw.get("isUnique").and_then(Value::as_bool) == Some(true);
    let rarity = if is_unique { "UNIQUE" } else { "RARE" };
    let slug = jw.get("jewelSlug").and_then(Value::as_str).unwrap_or("jewel");
    let name = slug_to_title(slug);
    let mut mods = extract_lines(jw.get("explicitDescriptions"));
    for key in ["prefixSlugs", "suffixSlugs"] {
        if let Some(Value::Array(arr)) = jw.get(key) {
            for s in arr {
                if let Some(txt) = s.as_str() {
                    if !txt.trim().is_empty() {
                        mods.push(slug_to_title(txt));
                    }
                }
            }
        }
    }
    if is_unique && mods.is_empty() {
        mods.push("Unique Jewel — Trade'de isimle aranır".to_string());
    }
    let mut lines = vec![format!("Rarity: {rarity}"), name, "Implicits: 0".to_string()];
    lines.extend(mods);
    lines.join("\n")
}

fn collect_id_titles(val: &Value, out: &mut HashMap<String, String>) {
    match val {
        Value::Object(map) => {
            if let Some(id_val) = map.get("id") {
                let id_str = match id_val {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    _ => String::new(),
                };
                if !id_str.is_empty() {
                    if let Some(title) = map
                        .get("title")
                        .or_else(|| map.get("name"))
                        .or_else(|| map.get("label"))
                        .and_then(Value::as_str)
                    {
                        let t = title.trim();
                        if !t.is_empty() && !t.eq_ignore_ascii_case("equipment") {
                            out.entry(id_str).or_insert_with(|| t.to_string());
                        }
                    }
                }
            }
            for v in map.values() {
                collect_id_titles(v, out);
            }
        }
        Value::Array(arr) => {
            for v in arr {
                collect_id_titles(v, out);
            }
        }
        _ => {}
    }
}

fn lookup_poe2_unique_mods(name: &str) -> Option<(&'static str, &'static [&'static str])> {
    let key = name.trim().to_lowercase();
    match key.as_str() {
        "mageblood" => Some((
            "Utility Belt",
            &[
                "Has (1-3) Charm Slots",
                "20% of Flask Recovery applied Instantly",
                "4 Random Mage's Legacy modifiers (e.g. +30% Movement Speed, +45% All Ele Res, +60% Max/Res, +2000 Armour/Evasion, +75% Crit, +60% Damage)",
                "All Mage's Legacies have (25-50)% increased effect per duplicate Mage's Legacy you have",
            ],
        )),
        "forgotten warden" => Some((
            "Primal Markings",
            &[
                "Grants Skill: Level (16-20) Spirit Vessel",
                "+(70-100) to Deflection Rating per 50 missing Energy Shield",
                "(150-300)% increased Evasion and Energy Shield",
                "+(20-30) to Dexterity",
                "Companions have (30-50)% increased maximum Life",
                "(10-15)% of Damage from Deflected Hits is taken from Damageable Companion's Life before you",
            ],
        )),
        "kalandra's touch" | "kalandras touch" => Some((
            "Ring",
            &[
                "Reflects your other Ring",
                "Mirrored (cannot be modified)",
            ],
        )),
        "ingenuity" => Some((
            "Utility Belt",
            &[
                "Has (1-3) Charm Slots",
                "20% of Flask Recovery applied Instantly",
                "(20-30)% increased bonuses gained from left Equipped Ring",
                "(20-30)% increased bonuses gained from right Equipped Ring",
                "(-20-20)% reduced Charm Charges gained",
                "(-10-10)% reduced Charm Charges used",
            ],
        )),
        "headhunter" => Some((
            "Heavy Belt",
            &[
                "(20-30)% increased Stun Threshold",
                "Has (1-3) Charm Slots",
                "+(40-60) to maximum Life",
                "+(20-40) to Strength",
                "+(20-40) to Dexterity",
                "When you kill a Rare monster, you gain its Modifiers for 60 seconds",
            ],
        )),
        "astramentis" => Some((
            "Stellar Amulet",
            &[
                "+(5-7) to all Attributes",
                "+(50-100) to all Attributes",
                "-4 Physical Damage taken from Attack Hits",
            ],
        )),
        "temporalis" => Some((
            "Silk Robe",
            &[
                "+(100-150) to maximum Energy Shield",
                "+(10-20)% to all Elemental Resistances",
                "(5-30)% of Damage taken Recouped as Life",
                "(5-30)% of Damage taken Recouped as Mana",
                "Skills have -(2 to 1)s to Cooldown",
            ],
        )),
        "hand of wisdom and action" => Some((
            "Spiral Wraps",
            &[
                "+(15-25) to Dexterity",
                "+(15-25) to Intelligence",
                "1% increased Attack Speed per 20 Dexterity",
                "Adds 1 to 10 Lightning Damage to Attacks per 20 Intelligence",
            ],
        )),
        "dream fragments" => Some((
            "Sapphire Ring",
            &[
                "+(20-30)% to Cold Resistance",
                "(10-15)% increased maximum Mana",
                "(30-50)% increased Mana Regeneration Rate",
                "You cannot be Chilled or Frozen",
            ],
        )),
        _ => None,
    }
}

fn mobalytics_item_to_pob_text(item_obj: &Value) -> String {
    let Some(obj) = item_obj.as_object() else {
        return String::new();
    };
    let _ = obj;
    let mut rarity = first_present(item_obj, &["rarity", "itemRarity"])
        .and_then(Value::as_str)
        .unwrap_or("RARE")
        .to_uppercase();
    if item_obj.get("isUnique").and_then(Value::as_bool) == Some(true) {
        rarity = "UNIQUE".to_string();
    }
    if !matches!(rarity.as_str(), "UNIQUE" | "RARE" | "MAGIC" | "NORMAL") {
        rarity = "RARE".to_string();
    }
    let name = first_present(item_obj, &["name", "title", "itemName"])
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let mut base = first_present(item_obj, &["baseName", "base", "typeLine", "itemClassSlug"])
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if base.contains('-') && !base.contains(' ') {
        base = slug_to_title(&base);
    }

    let get_lines = |keys: &[&str]| -> Vec<String> {
        for k in keys {
            if let Some(v) = item_obj.get(*k) {
                let lines = extract_lines(Some(v));
                if !lines.is_empty() {
                    return lines;
                }
            }
        }
        Vec::new()
    };

    let enchants = get_lines(&["enchantMods", "enchants", "enchantDescriptions"]);
    let implicits = get_lines(&["implicitMods", "implicits", "implicitDescriptions"]);
    let mut explicits = get_lines(&[
        "explicitMods",
        "explicits",
        "explicitDescriptions",
        "mods",
        "stats",
        "modifiers",
    ]);
    explicits.extend(get_lines(&["corruptedDescriptions", "corruptedMods"]));

    let mut rune_lines: Vec<String> = Vec::new();
    if let Some(Value::Array(runes)) = item_obj.get("runes") {
        for r in runes {
            if let Some(slug) = r.get("slug").and_then(Value::as_str) {
                let s = slug.trim();
                if !s.is_empty() {
                    rune_lines.push(format!("Socketed: {}", slug_to_title(s)));
                }
            }
        }
    }

    if name.is_empty() && base.is_empty() && explicits.is_empty() && implicits.is_empty() {
        return String::new();
    }
    if rarity == "UNIQUE" && explicits.is_empty() && implicits.is_empty() && enchants.is_empty() {
        if let Some((u_base, u_mods)) = lookup_poe2_unique_mods(&name) {
            if base.is_empty() || base.eq_ignore_ascii_case("Belt") || base.eq_ignore_ascii_case("Body Armour") {
                base = u_base.to_string();
            }
            for m in u_mods {
                explicits.push((*m).to_string());
            }
        } else {
            explicits.push("Unique eşya — Trade'de isimle aranır".to_string());
        }
    }
    explicits.extend(rune_lines);

    let mut lines = vec![format!("Rarity: {rarity}")];
    if !name.is_empty() {
        lines.push(name.clone());
    }
    if !base.is_empty() && base != name {
        lines.push(base);
    }
    let imp_lines: Vec<String> = enchants
        .iter()
        .map(|m| format!("{{enchant}}{m}"))
        .chain(implicits.iter().cloned())
        .collect();
    lines.push(format!("Implicits: {}", imp_lines.len()));
    lines.extend(imp_lines);
    lines.extend(explicits);
    lines.join("\n")
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn html_unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Cloudflare 403 korumalı sitelerden (Mobalytics, Maxroll, poe.ninja, poebuild.net)
/// tarayıcıda `Ctrl+S` ile kaydedilen `.html` dosyalarının konacağı `build_html/` klasörünü döner.
pub fn build_html_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("build_html");
            if std::fs::create_dir_all(&p).is_ok() {
                return p;
            }
        }
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let p = cwd.join("build_html");
    let _ = std::fs::create_dir_all(&p);
    p
}

/// `build_html/` klasöründeki kayıtlı `.html` / `.htm` dosyalarını listeler.
pub fn list_saved_build_htmls() -> Vec<PathBuf> {
    let dir = build_html_dir();
    let mut out: Vec<PathBuf> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"))
        })
        .collect();
    out.sort();
    out
}

fn resolve_html_source(source: &str) -> Option<PathBuf> {
    let trimmed = source.trim().trim_matches('"');
    let direct = Path::new(trimmed);
    if direct.is_file() {
        return Some(direct.to_path_buf());
    }
    let in_dir = build_html_dir().join(trimmed);
    if in_dir.is_file() {
        return Some(in_dir);
    }
    None
}

fn fetch_html_page(source: &str, site_name: &str) -> Result<String> {
    let source = source.trim();
    if let Some(local_path) = resolve_html_source(source) {
        return std::fs::read_to_string(&local_path)
            .with_context(|| format!("{site_name} HTML dosyası okunamadı: {}", local_path.display()));
    }
    let client = reqwest::blocking::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .timeout(std::time::Duration::from_secs(15))
        .build()?;
    let resp = client
        .get(source)
        .header("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8")
        .header("Accept-Language", "en-US,en;q=0.9")
        .send()
        .with_context(|| format!("{site_name} sayfası açılamadı"))?;
    if resp.status().as_u16() == 403 {
        let dir = build_html_dir();
        return Err(anyhow!(
            "{site_name} Cloudflare koruması (403) bağlantıyı engelledi. \
             Tarayıcıda sayfayı açıp Ctrl+S ile HTML olarak şu klasöre kaydet: {} \
             (ardından dosya adını veya yolunu kutuya yaz).",
            dir.display()
        ));
    }
    if !resp.status().is_success() {
        return Err(anyhow!("{site_name} sayfası açılamadı (HTTP {}).", resp.status()));
    }
    Ok(resp.text()?)
}

/// Mobalytics sayfası (URL veya kaydedilmiş HTML dosyası) -> sentetik PoB XML.
pub fn fetch_mobalytics_as_pob_xml(source: &str) -> Result<String> {
    let page_html = fetch_html_page(source, "Mobalytics")?;
    parse_mobalytics_html(&page_html)
}

pub fn parse_mobalytics_html(page_html: &str) -> Result<String> {

    // Mobalytics boş SSR yükleme kabuğu kontrolü (ör. client-side render veya 'Yalnızca HTML' kaydı)
    if page_html.contains("mobalytics")
        && !page_html.contains("buildVariants")
        && (page_html.contains("data-moba-id=\"loader\"")
            || page_html.contains("\"queries\":[]"))
    {
        return Err(anyhow!(
            "Mobalytics sayfası boş yükleme kabuğu döndürdü (build verisi içermiyor). \
             Bu link SSR ile veri göndermiyor veya 'Yalnızca HTML' olarak kaydedilmiş olabilir. \
             Tarayıcıda sayfa tamamen açılıp eşyalar göründükten sonra Ctrl+S -> 'Web Sayfası, Tamamı' \
             olarak kaydetmeyi dene ya da sayfada varsa pobb.in / PoB kodunu yapıştır."
        ));
    }

    let marker = "window.__PRELOADED_STATE__";
    let idx = page_html
        .find(marker)
        .ok_or_else(|| anyhow!("Mobalytics sayfasında __PRELOADED_STATE__ verisi bulunamadı."))?;
    let eq_idx = page_html[idx..]
        .find('=')
        .map(|i| idx + i)
        .ok_or_else(|| anyhow!("Mobalytics JSON başlangıcı okunamadı."))?;
    let brace_idx = page_html[eq_idx..]
        .find('{')
        .map(|i| eq_idx + i)
        .ok_or_else(|| anyhow!("Mobalytics JSON başlangıcı okunamadı."))?;

    let mut stream =
        serde_json::Deserializer::from_str(&page_html[brace_idx..]).into_iter::<Value>();
    let state = stream
        .next()
        .ok_or_else(|| anyhow!("Mobalytics JSON'u parse edilemedi"))??;

    // HTML'deki data-key etiketlerinden varyant başlıkları (Python ile aynı yedek yöntem)
    let mut html_labels: HashMap<String, String> = HashMap::new();
    if let Ok(re) = regex::Regex::new(r#"data-key="([^"]+)"[^>]*>\s*([^<]{1,60})\s*<"#) {
        for cap in re.captures_iter(&page_html) {
            html_labels.insert(
                cap[1].to_string(),
                html_unescape(cap[2].trim()),
            );
        }
    }

    let build_variants = find_key_recursive(&state, "buildVariants").ok_or_else(|| {
        anyhow!(
            "Mobalytics verisinde 'buildVariants' bulunamadı. \
             (Eğer bu dosya liste/ana sayfadan kaydedildiyse, doğrudan build rehberinin açık olduğu sayfayı Ctrl+S ile kaydet.)"
        )
    })?;
    let values: Vec<Value> = match build_variants {
        Value::Object(map) => match map.get("values") {
            Some(Value::Array(arr)) => arr.clone(),
            _ => Vec::new(),
        },
        Value::Array(arr) => arr.clone(),
        _ => Vec::new(),
    };
    if values.is_empty() {
        return Err(anyhow!("Mobalytics verisinde hiç build varyantı bulunamadı."));
    }

    // Python'daki debug çıktısı: ilk varyantı diske yaz (hata ayıklama için)
    if let Ok(cwd) = std::env::current_dir() {
        let _ = std::fs::write(
            cwd.join("mobalytics_debug.json"),
            serde_json::to_string_pretty(&values[0]).unwrap_or_default(),
        );
    }

    let mut id_titles: HashMap<String, String> = HashMap::new();
    collect_id_titles(&state, &mut id_titles);

    let mut xml_items: Vec<String> = Vec::new();
    let mut xml_sets: Vec<String> = Vec::new();
    let mut xml_skill_sets: Vec<String> = Vec::new();
    let mut next_item_id: u32 = 1;

    for (set_idx, var) in values.iter().enumerate() {
        let set_idx = set_idx + 1;
        let Some(var_obj) = var.as_object() else {
            continue;
        };
        let _ = var_obj;
        let var_id = var
            .get("id")
            .map(|v| match v {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            })
            .unwrap_or_default();
        let var_title = first_present(var, &["title", "name", "label"])
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| id_titles.get(&var_id).cloned())
            .or_else(|| html_labels.get(&var_id).cloned())
            .unwrap_or_else(|| format!("Varyant {set_idx}"));

        // Equipment slotlarını (slot_adı, item) çiftlerine çevir
        let mut slot_entries: Vec<(String, Value)> = Vec::new();
        if let Some(equip) = var.get("equipment") {
            let mut push_entry = |s_key: &str, s_val: &Value| {
                let mut item_data = s_val
                    .get("commonItem")
                    .or_else(|| s_val.get("uniqueItem"))
                    .or_else(|| s_val.get("item"))
                    .filter(|v| v.is_object())
                    .cloned()
                    .unwrap_or_else(|| s_val.clone());
                if let (Some(obj), Some(runes)) = (item_data.as_object_mut(), s_val.get("runes")) {
                    if !obj.contains_key("runes") {
                        obj.insert("runes".to_string(), runes.clone());
                    }
                }
                slot_entries.push((s_key.to_string(), item_data));
            };
            match equip {
                Value::Object(eq_map) => {
                    let raw_slots: &Value = eq_map
                        .get("slots")
                        .filter(|v| {
                            !v.is_null()
                                && v.as_object().map(|m| !m.is_empty()).unwrap_or(true)
                        })
                        .or_else(|| eq_map.get("items"))
                        .unwrap_or(equip);
                    match raw_slots {
                        Value::Object(slots) => {
                            for (s_key, s_val) in slots {
                                if s_val.is_object() {
                                    push_entry(s_key, s_val);
                                }
                            }
                        }
                        Value::Array(arr) => {
                            for entry in arr {
                                if entry.is_object() {
                                    let s_key = first_present(entry, &["slot", "slotName", "type"])
                                        .and_then(Value::as_str)
                                        .unwrap_or("Unknown");
                                    push_entry(s_key, entry);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                Value::Array(arr) => {
                    for entry in arr {
                        if entry.is_object() {
                            let s_key = first_present(entry, &["slot", "slotName", "type"])
                                .and_then(Value::as_str)
                                .unwrap_or("Unknown");
                            push_entry(s_key, entry);
                        }
                    }
                }
                _ => {}
            }
        }

        let mut set_slots_xml: Vec<String> = Vec::new();
        let mut seen_slots_in_set: HashSet<String> = HashSet::new();
        for (raw_slot, item_data) in &slot_entries {
            let pob_text = mobalytics_item_to_pob_text(item_data);
            if pob_text.is_empty() {
                continue;
            }
            let pob_slot = normalize_mobalytics_slot(raw_slot);
            if !seen_slots_in_set.insert(pob_slot.clone()) {
                continue; // Aynı varyant sekmesinde aynı slot tekrarlanmasın
            }
            let item_id = next_item_id;
            next_item_id += 1;
            xml_items.push(format!(
                "<Item id=\"{item_id}\">\n{}\n</Item>",
                xml_escape(&pob_text)
            ));
            set_slots_xml.push(format!(
                "<Slot name=\"{}\" itemId=\"{item_id}\"/>",
                xml_escape(&pob_slot)
            ));
        }

        // Pasif ağacındaki Jewel'lar (`passiveTree.jewels`) bu varyanta özel eklenir
        if let Some(Value::Array(jewels)) = var.get("passiveTree").and_then(|pt| pt.get("jewels")) {
            for (ji, jw) in jewels.iter().enumerate() {
                let pob_text = mobalytics_jewel_to_pob_text(jw);
                if pob_text.is_empty() {
                    continue;
                }
                let node_slug = jw.get("nodeSlug").and_then(Value::as_str).unwrap_or("");
                let slot_lbl = if node_slug.is_empty() {
                    format!("Jewel {}", ji + 1)
                } else {
                    format!("Jewel {} ({node_slug})", ji + 1)
                };
                let item_id = next_item_id;
                next_item_id += 1;
                xml_items.push(format!(
                    "<Item id=\"{item_id}\">\n{}\n</Item>",
                    xml_escape(&pob_text)
                ));
                set_slots_xml.push(format!(
                    "<Slot name=\"{}\" itemId=\"{item_id}\"/>",
                    xml_escape(&slot_lbl)
                ));
            }
        }

        // Bu varyanta özel Skill & Support Gem grupları (`skillGems.gems`)
        if let Some(Value::Array(gems)) = var.get("skillGems").and_then(|sg| sg.get("gems")) {
            let mut skills_xml = Vec::new();
            for grp in gems {
                let Some(act) = grp.get("activeSkill") else {
                    continue;
                };
                let act_name = act
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| act.get("gemSlug").and_then(Value::as_str).map(slug_to_title))
                    .unwrap_or_default();
                if act_name.is_empty() {
                    continue;
                }
                let lvl = act.get("level").and_then(Value::as_u64).unwrap_or(20);
                let mut gem_xml = vec![format!(
                    "<Gem nameSpec=\"{}\" level=\"{lvl}\" quality=\"0\" enabled=\"true\"/>",
                    xml_escape(&act_name)
                )];
                if let Some(Value::Array(subs)) = grp.get("subSkills") {
                    for sub in subs {
                        let sub_name = sub
                            .get("name")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .or_else(|| sub.get("gemSlug").and_then(Value::as_str).map(slug_to_title))
                            .unwrap_or_default();
                        if !sub_name.is_empty() {
                            gem_xml.push(format!(
                                "<Gem nameSpec=\"{}\" skillId=\"Support\" level=\"20\" quality=\"0\" enabled=\"true\"/>",
                                xml_escape(&sub_name)
                            ));
                        }
                    }
                }
                skills_xml.push(format!(
                    "<Skill slot=\"Skill\" label=\"{}\" enabled=\"true\">\n{}\n</Skill>",
                    xml_escape(&act_name),
                    gem_xml.join("\n")
                ));
            }
            xml_skill_sets.push(format!(
                "<SkillSet id=\"{set_idx}\" title=\"{}\">\n{}\n</SkillSet>",
                xml_escape(&var_title),
                skills_xml.join("\n")
            ));
        }

        xml_sets.push(format!(
            "<ItemSet id=\"{set_idx}\" title=\"{}\">\n{}\n</ItemSet>",
            xml_escape(&var_title),
            set_slots_xml.join("\n")
        ));
    }

    let skills_block = if xml_skill_sets.is_empty() {
        String::new()
    } else {
        format!("<Skills>\n{}\n</Skills>\n", xml_skill_sets.join("\n"))
    };

    Ok(format!(
        "<PathOfBuilding2>\n<Build level=\"90\" className=\"Mercenary\" ascendClassName=\"\"/>\n<Tree><Spec nodes=\"\"/></Tree>\n{skills_block}<Items>\n{}\n{}\n</Items>\n</PathOfBuilding2>",
        xml_items.join("\n"),
        xml_sets.join("\n")
    ))
}

fn extract_next_data_json(html: &str) -> Option<Value> {
    for marker in ["__NEXT_DATA__", "window.__remixContext", "window.__PRELOADED_STATE__"] {
        if let Some(idx) = html.find(marker) {
            if marker == "__NEXT_DATA__" {
                if let (Some(gt_rel), Some(end_rel)) = (html[idx..].find('>'), html[idx..].find("</script>")) {
                    let gt = idx + gt_rel + 1;
                    let end = idx + end_rel;
                    if gt < end {
                        if let Ok(v) = serde_json::from_str::<Value>(&html[gt..end]) {
                            return Some(v);
                        }
                    }
                }
            } else if let Some(eq_rel) = html[idx..].find('=') {
                let eq_idx = idx + eq_rel;
                if let Some(b_rel) = html[eq_idx..].find('{') {
                    let b_idx = eq_idx + b_rel;
                    let mut stream = serde_json::Deserializer::from_str(&html[b_idx..]).into_iter::<Value>();
                    if let Some(Ok(v)) = stream.next() {
                        return Some(v);
                    }
                }
            }
        }
    }
    None
}

fn normalize_generic_slot(raw: &str) -> String {
    let low = raw.trim().to_lowercase();
    match low.as_str() {
        "weapon" | "weapon1" | "mainhand" => "Weapon 1".to_string(),
        "offhand" | "weapon2" => "Weapon 2".to_string(),
        "helm" | "helmet" => "Helmet".to_string(),
        "body" | "bodyarmour" | "chest" => "Body Armour".to_string(),
        "gloves" => "Gloves".to_string(),
        "boots" => "Boots".to_string(),
        "amulet" => "Amulet".to_string(),
        "ring" | "ring1" => "Ring 1".to_string(),
        "ring2" => "Ring 2".to_string(),
        "belt" => "Belt".to_string(),
        _ => normalize_mobalytics_slot(raw),
    }
}

fn collect_generic_item_sets(val: &Value, sets: &mut Vec<(String, Vec<(String, Value)>)>, fallback_title: &str) {
    match val {
        Value::Object(map) => {
            // Maxroll / poe.ninja: item dizileri veya slot haritaları
            if let Some(Value::Array(items_arr)) = map.get("items").or_else(|| map.get("equipment")) {
                let title = first_present(val, &["name", "title", "label"])
                    .and_then(Value::as_str)
                    .unwrap_or(fallback_title)
                    .to_string();
                let mut entries = Vec::new();
                for it in items_arr {
                    if let Some(obj) = it.as_object() {
                        let item_obj = obj.get("itemData").or_else(|| obj.get("item")).unwrap_or(it);
                        if item_obj.get("name").is_some() || item_obj.get("typeLine").is_some() || item_obj.get("baseType").is_some() {
                            let slot = first_present(it, &["inventoryId", "slot", "slotName", "type"])
                                .and_then(Value::as_str)
                                .unwrap_or("Unknown");
                            entries.push((slot.to_string(), item_obj.clone()));
                        }
                    }
                }
                if !entries.is_empty() {
                    sets.push((title, entries));
                }
            }
            for (k, v) in map {
                if k != "items" && k != "equipment" {
                    collect_generic_item_sets(v, sets, fallback_title);
                }
            }
        }
        Value::Array(arr) => {
            for v in arr {
                collect_generic_item_sets(v, sets, fallback_title);
            }
        }
        _ => {}
    }
}

/// Maxroll, poe.ninja, poebuild.net / poebuilds.net linki veya yerel `.html` dosyasını çözer.
pub fn fetch_generic_build_as_pob_xml(source: &str, site_name: &str) -> Result<String> {
    let page_html = fetch_html_page(source, site_name)?;

    // 1) Sayfa içinde gömülü Mobalytics __PRELOADED_STATE__ varsa doğrudan onu kullan
    if page_html.contains("window.__PRELOADED_STATE__") && page_html.contains("buildVariants") {
        if let Ok(xml) = parse_mobalytics_html(&page_html) {
            return Ok(xml);
        }
    }

    // 1b) Boş Mobalytics SPA yükleme kabuğu ise kullanıcıya net sebebini bildir
    if page_html.contains("mobalytics")
        && !page_html.contains("buildVariants")
        && (page_html.contains("data-moba-id=\"loader\"")
            || page_html.contains("\"queries\":[]"))
    {
        return Err(anyhow!(
            "{site_name} dosyası boş yükleme kabuğu (yaklaşık 26 KB, eşya/build verisi içermiyor). \
             Tarayıcıda sayfa tamamen yüklenip eşyalar göründükten sonra Ctrl+S -> 'Web Sayfası, Tamamı' \
             ('Yalnızca HTML' değil) olarak kaydetmelisin; varsa pobb.in / PoB kodunu da doğrudan yapıştırabilirsin."
        ));
    }

    // 2) Sayfa içinde pobb.in linki gömülüyse doğrudan PoB XML'e çevir
    if let Ok(re) = regex::Regex::new(r"https?://pobb\.in/[A-Za-z0-9_\-]+") {
        if let Some(m) = re.find(&page_html) {
            if let Ok(xml) = decode_pob_to_xml(m.as_str()) {
                return Ok(xml);
            }
        }
    }

    // 3) __NEXT_DATA__ veya JSON içinden varyantları / eşyaları ayıkla
    if let Some(json) = extract_next_data_json(&page_html) {
        if let Some(Value::String(pob_code)) = find_key_recursive(&json, "pob").or_else(|| find_key_recursive(&json, "pobCode")) {
            if let Ok(xml) = decode_pob_to_xml(pob_code) {
                return Ok(xml);
            }
        }
        let mut raw_sets: Vec<(String, Vec<(String, Value)>)> = Vec::new();
        collect_generic_item_sets(&json, &mut raw_sets, site_name);
        if !raw_sets.is_empty() {
            let mut xml_items = Vec::new();
            let mut xml_sets = Vec::new();
            let mut next_id = 1u32;
            for (idx, (title, entries)) in raw_sets.into_iter().take(12).enumerate() {
                let mut slots_xml = Vec::new();
                let mut seen_slots = HashSet::new();
                for (raw_slot, item_val) in entries {
                    let txt = mobalytics_item_to_pob_text(&item_val);
                    if txt.is_empty() {
                        continue;
                    }
                    let slot = normalize_generic_slot(&raw_slot);
                    if slot != "Unknown" && !seen_slots.insert(slot.clone()) {
                        continue;
                    }
                    let iid = next_id;
                    next_id += 1;
                    xml_items.push(format!("<Item id=\"{iid}\">\n{}\n</Item>", xml_escape(&txt)));
                    slots_xml.push(format!("<Slot name=\"{}\" itemId=\"{iid}\"/>", xml_escape(&slot)));
                }
                if !slots_xml.is_empty() {
                    xml_sets.push(format!(
                        "<ItemSet id=\"{}\" title=\"{}\">\n{}\n</ItemSet>",
                        idx + 1,
                        xml_escape(&title),
                        slots_xml.join("\n")
                    ));
                }
            }
            if !xml_sets.is_empty() {
                return Ok(format!(
                    "<PathOfBuilding2>\n<Build level=\"90\" className=\"Mercenary\" ascendClassName=\"\"/>\n<Tree><Spec nodes=\"\"/></Tree>\n<Items>\n{}\n{}\n</Items>\n</PathOfBuilding2>",
                    xml_items.join("\n"),
                    xml_sets.join("\n")
                ));
            }
        }
    }

    Err(anyhow!(
        "{site_name} sayfasından PoB / eşya verisi çıkarılamadı. \
         Not: Kaydedilen HTML boş SPA kabuğu veya build liste sayfası olabilir; \
         tarayıcıda doğrudan karakter/build eşyalarının göründüğü sayfayı 'Web Sayfası, Tamamı' olarak kaydedip build_html/ klasörüne koyabilir veya varsa pobb.in/PoB kodunu yapıştırabilirsin."
    ))
}

// ---------------------------------------------------------------------------
// XML analizi
// ---------------------------------------------------------------------------

fn node_all_text(node: roxmltree::Node) -> String {
    let mut out = String::new();
    for n in node.descendants() {
        if n.is_text() {
            out.push_str(n.text().unwrap_or(""));
        }
    }
    out
}

fn child<'a>(node: roxmltree::Node<'a, 'a>, tag: &str) -> Option<roxmltree::Node<'a, 'a>> {
    node.children().find(|c| c.tag_name().name() == tag)
}

fn parse_skill_nodes_to_groups(skill_nodes: &[roxmltree::Node]) -> Vec<SkillGroup> {
    let mut groups = Vec::new();
    for &sk in skill_nodes {
        if sk.attribute("enabled") == Some("false") {
            continue;
        }
        let slot = sk.attribute("slot").unwrap_or("Genel").to_string();
        let label = sk.attribute("label").unwrap_or("").to_string();
        let mut gems = Vec::new();
        for g in sk.children().filter(|c| c.tag_name().name() == "Gem") {
            if g.attribute("enabled") == Some("false") {
                continue;
            }
            let name = g
                .attribute("nameSpec")
                .or_else(|| g.attribute("skillId"))
                .unwrap_or("")
                .trim()
                .to_string();
            if name.is_empty() {
                continue;
            }
            let level = g.attribute("level").unwrap_or("1").to_string();
            let quality = g.attribute("quality").unwrap_or("0").to_string();
            let skill_id = g.attribute("skillId").unwrap_or("");
            let is_support = skill_id.to_lowercase().contains("support")
                || name.to_lowercase().contains("support");
            gems.push(GemEntry {
                name,
                level,
                quality,
                is_support,
            });
        }
        if !gems.is_empty() {
            groups.push(SkillGroup { slot, label, gems });
        }
    }
    groups
}

fn parse_skill_sets(root: roxmltree::Node) -> Vec<(String, Vec<SkillGroup>)> {
    let Some(skills_el) = child(root, "Skills") else {
        return Vec::new();
    };
    let mut sets = Vec::new();
    let mut loose = Vec::new();
    for ch in skills_el.children() {
        match ch.tag_name().name() {
            "SkillSet" => {
                let title = ch.attribute("title").unwrap_or("").to_string();
                let nodes: Vec<_> = ch.children().filter(|s| s.tag_name().name() == "Skill").collect();
                sets.push((title, parse_skill_nodes_to_groups(&nodes)));
            }
            "Skill" => loose.push(ch),
            _ => {}
        }
    }
    if !loose.is_empty() {
        sets.push((String::new(), parse_skill_nodes_to_groups(&loose)));
    }
    sets
}

fn parse_skills_section(root: roxmltree::Node) -> Vec<SkillGroup> {
    let mut all = Vec::new();
    for (_, groups) in parse_skill_sets(root) {
        all.extend(groups);
    }
    all
}

/// PoE 2 pasif ağaç düğüm sözlüğünü (ID -> Keystone/Notable) yükler veya indirip önbelleğe alır.
pub fn load_poe2_tree_nodes(version_hint: Option<&str>) -> HashMap<String, TreeNodeInfo> {
    use std::sync::OnceLock;
    static CACHE: OnceLock<HashMap<String, TreeNodeInfo>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            // 1. Yerel tree_nodes.json önbelleği
            if let Some(path) = trade::find_resource("tree_nodes.json") {
                if let Ok(txt) = std::fs::read_to_string(&path) {
                    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&txt) {
                        let mut out = HashMap::with_capacity(map.len());
                        for (id, v) in map {
                            if let Some(name) = v.get("n").and_then(Value::as_str) {
                                let is_keystone = v.get("k").and_then(Value::as_bool).unwrap_or(false);
                                out.insert(id, TreeNodeInfo { name: name.to_string(), is_keystone });
                            }
                        }
                        if !out.is_empty() {
                            return out;
                        }
                    }
                }
            }

            // 2. PoB2 GitHub deposundan tree.json çekip kompakt tree_nodes.json olarak kaydet
            let mut versions: Vec<&str> = Vec::new();
            if let Some(vh) = version_hint {
                if !vh.is_empty() {
                    versions.push(vh);
                }
            }
            for v in ["0_4", "0_3", "0_2", "0_1"] {
                if !versions.contains(&v) {
                    versions.push(v);
                }
            }

            for ver in versions {
                let url = format!(
                    "https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/dev/src/TreeData/{ver}/tree.json"
                );
                let Ok(raw) = http_get_text(&url) else {
                    continue;
                };
                let Ok(root) = serde_json::from_str::<Value>(&raw) else {
                    continue;
                };
                let Some(nodes_obj) = root.get("nodes").and_then(Value::as_object) else {
                    continue;
                };
                let mut out = HashMap::new();
                let mut compact = serde_json::Map::new();
                for (id, node_val) in nodes_obj {
                    let is_ks = node_val.get("isKeystone").and_then(Value::as_bool).unwrap_or(false);
                    let is_not = node_val.get("isNotable").and_then(Value::as_bool).unwrap_or(false);
                    if !is_ks && !is_not {
                        continue;
                    }
                    let Some(name) = node_val.get("name").and_then(Value::as_str) else {
                        continue;
                    };
                    if name.is_empty() {
                        continue;
                    }
                    out.insert(
                        id.clone(),
                        TreeNodeInfo {
                            name: name.to_string(),
                            is_keystone: is_ks,
                        },
                    );
                    compact.insert(
                        id.clone(),
                        serde_json::json!({ "n": name, "k": is_ks }),
                    );
                }
                if !out.is_empty() {
                    if let Ok(cwd) = std::env::current_dir() {
                        let _ = std::fs::write(
                            cwd.join("tree_nodes.json"),
                            serde_json::to_string(&compact).unwrap_or_default(),
                        );
                    }
                    return out;
                }
            }
            HashMap::new()
        })
        .clone()
}

/// XML metnini analiz eder (ağ erişimi yok; test edilebilir çekirdek).
#[allow(dead_code)]
pub fn analyze_pob_xml(
    xml_text: &str,
    league: &str,
    stat_groups: &StatGroups,
) -> Result<AnalysisResult> {
    analyze_pob_xml_with_tree(xml_text, league, stat_groups, &HashMap::new())
}

pub fn analyze_pob_xml_with_tree(
    xml_text: &str,
    league: &str,
    stat_groups: &StatGroups,
    tree_nodes: &HashMap<String, TreeNodeInfo>,
) -> Result<AnalysisResult> {
    let doc = roxmltree::Document::parse(xml_text).context("PoB XML'i parse edilemedi")?;
    let root = doc.root_element();

    let build_el = child(root, "Build");
    let level = build_el
        .and_then(|b| b.attribute("level"))
        .unwrap_or("?")
        .to_string();
    let class_name = build_el
        .and_then(|b| b.attribute("className"))
        .unwrap_or("Unknown")
        .to_string();
    let ascendancy = build_el
        .and_then(|b| b.attribute("ascendClassName"))
        .unwrap_or("")
        .to_string();

    // Pasif ağaç puanları, Keystone/Notable listesi ve ağaçtaki jewel'lar
    let mut tree_phases: Vec<String> = Vec::new();
    let mut tree_jewel_ids: Vec<(String, String)> = Vec::new();
    let mut tree_keystones: Vec<String> = Vec::new();
    let mut tree_notables: Vec<String> = Vec::new();
    let mut seen_nodes: HashSet<String> = HashSet::new();

    if let Some(tree_el) = child(root, "Tree") {
        let specs: Vec<_> = tree_el
            .children()
            .filter(|c| c.tag_name().name() == "Spec")
            .collect();
        for (i, spec) in specs.iter().enumerate() {
            let nodes_str = spec.attribute("nodes").unwrap_or("");
            let node_ids: Vec<&str> = nodes_str
                .split(',')
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .collect();
            let node_count = node_ids.len();
            for nid in &node_ids {
                if let Some(info) = tree_nodes.get(*nid) {
                    if seen_nodes.insert(info.name.clone()) {
                        if info.is_keystone {
                            tree_keystones.push(info.name.clone());
                        } else {
                            tree_notables.push(info.name.clone());
                        }
                    }
                }
            }
            let title = spec
                .attribute("title")
                .map(str::to_string)
                .unwrap_or_else(|| {
                    if i == 0 {
                        "Ana Ağaç".to_string()
                    } else {
                        format!("Ağaç {}", i + 1)
                    }
                });
            tree_phases.push(format!("{title}: {node_count} pasif puanı"));
            if let Some(sockets_el) = child(*spec, "Sockets") {
                for sock in sockets_el
                    .children()
                    .filter(|c| c.tag_name().name() == "Socket")
                {
                    if let Some(iid) = sock.attribute("itemId") {
                        if iid != "0" {
                            let nid = sock.attribute("nodeId").unwrap_or("");
                            tree_jewel_ids.push((format!("Pasif Ağaç Jewel ({nid})"), iid.to_string()));
                        }
                    }
                }
            }
        }
    }

    // Tüm eşyaları id -> parsed olarak yükle
    let mut items_by_id: HashMap<String, ParsedItem> = HashMap::new();
    let mut item_set_nodes: Vec<roxmltree::Node> = Vec::new();
    if let Some(items_el) = child(root, "Items") {
        for it in items_el.children().filter(|c| c.tag_name().name() == "Item") {
            if let Some(iid) = it.attribute("id") {
                items_by_id.insert(iid.to_string(), parse_pob_item_block(&node_all_text(it)));
            }
        }
        item_set_nodes = items_el
            .children()
            .filter(|c| c.tag_name().name() == "ItemSet")
            .collect();
    }

    let build_entry = |slot_name: &str, parsed: &ParsedItem| -> ItemEntry {
        let mods: Vec<(String, String)> = parsed
            .mods_grouped
            .iter()
            .map(|m| (m.group.as_str().to_string(), m.text.clone()))
            .collect();
        let filters = trade::match_stat_filters_with_values(&mods, stat_groups);
        ItemEntry {
            slot: slot_name.to_string(),
            name: parsed.name.clone(),
            base: parsed.base.clone(),
            rarity: parsed.rarity.clone(),
            is_unique: parsed.is_unique,
            mods_grouped: parsed.mods_grouped.clone(),
            trade_url: trade::build_trade_url_with_mins(
                league,
                &parsed.name,
                parsed.is_unique,
                &filters,
                None,
            ),
            trade_url_min80: trade::build_trade_url_with_mins(
                league,
                &parsed.name,
                parsed.is_unique,
                &filters,
                Some(0.80),
            ),
            priority: slot_priority(slot_name, parsed.is_unique),
        }
    };

    let skill_sets = parse_skill_sets(root);
    let skills = parse_skills_section(root);

    let mut variants: Vec<ItemSetResult> = Vec::new();
    let mut jewels: Vec<ItemEntry> = Vec::new();
    let mut flasks: Vec<ItemEntry> = Vec::new();
    let mut charms: Vec<ItemEntry> = Vec::new();
    let mut seen_extra_ids: HashSet<String> = HashSet::new();

    if item_set_nodes.is_empty() {
        variants.push(ItemSetResult {
            name: "Default".to_string(),
            items: Vec::new(),
            jewels: Vec::new(),
            flasks: Vec::new(),
            charms: Vec::new(),
            skills: skills.clone(),
        });
    } else {
        for (idx, iset) in item_set_nodes.iter().enumerate() {
            let var_name = iset
                .attribute("title")
                .map(str::to_string)
                .unwrap_or_else(|| format!("Varyant {}", idx + 1));
            let mut gear: Vec<ItemEntry> = Vec::new();
            let mut v_jewels: Vec<ItemEntry> = Vec::new();
            let mut v_flasks: Vec<ItemEntry> = Vec::new();
            let mut v_charms: Vec<ItemEntry> = Vec::new();

            for slot_el in iset.children().filter(|c| c.tag_name().name() == "Slot") {
                let slot_name = slot_el.attribute("name").unwrap_or("Unknown");
                if slot_name.contains("Swap") || slot_name.contains("Abyssal") {
                    continue;
                }
                let Some(iid) = slot_el.attribute("itemId") else {
                    continue;
                };
                let Some(parsed) = items_by_id.get(iid) else {
                    continue;
                };
                let sl = slot_name.to_lowercase();
                let is_extra =
                    sl.contains("jewel") || sl.contains("flask") || sl.contains("charm");
                let entry = build_entry(slot_name, parsed);
                if sl.contains("jewel") {
                    v_jewels.push(entry.clone());
                } else if sl.contains("flask") {
                    v_flasks.push(entry.clone());
                } else if sl.contains("charm") {
                    v_charms.push(entry.clone());
                } else {
                    gear.push(entry.clone());
                }
                if is_extra && seen_extra_ids.insert(iid.to_string()) {
                    if sl.contains("jewel") {
                        jewels.push(entry);
                    } else if sl.contains("flask") {
                        flasks.push(entry);
                    } else if sl.contains("charm") {
                        charms.push(entry);
                    }
                }
            }

            gear.sort_by_key(|e| e.priority);
            let v_skills = skill_sets
                .iter()
                .find(|(t, _)| !t.is_empty() && t == &var_name)
                .or_else(|| skill_sets.get(idx))
                .map(|(_, g)| g.clone())
                .unwrap_or_else(|| skills.clone());

            variants.push(ItemSetResult {
                name: var_name,
                items: gear,
                jewels: v_jewels,
                flasks: v_flasks,
                charms: v_charms,
                skills: v_skills,
            });
        }
    }

    for (j_slot, j_id) in &tree_jewel_ids {
        if seen_extra_ids.insert(j_id.to_string()) {
            if let Some(parsed) = items_by_id.get(j_id) {
                let e = build_entry(j_slot, parsed);
                jewels.push(e.clone());
                for v in &mut variants {
                    if v.jewels.is_empty() {
                        v.jewels.push(e.clone());
                    }
                }
            }
        }
    }

    Ok(AnalysisResult {
        level,
        class_name,
        ascendancy,
        tree_phases,
        tree_keystones,
        tree_notables,
        variants,
        jewels,
        flasks,
        charms,
        skills,
    })
}

/// PoB kodu, pobb.in, Mobalytics, Maxroll, poe.ninja, poebuild.net linki veya
/// `build_html/` içindeki kaydedilmiş HTML dosyasını analiz eder.
pub fn analyze_pob(raw_input: &str, league: &str) -> Result<AnalysisResult> {
    let raw_clean = raw_input.trim();
    let lower = raw_clean.to_lowercase();
    let xml_text = if raw_clean.contains("mobalytics.gg") {
        fetch_mobalytics_as_pob_xml(raw_clean)?
    } else if raw_clean.contains("maxroll.gg") {
        fetch_generic_build_as_pob_xml(raw_clean, "Maxroll")?
    } else if raw_clean.contains("poe.ninja") {
        fetch_generic_build_as_pob_xml(raw_clean, "poe.ninja")?
    } else if raw_clean.contains("poebuild.net") || raw_clean.contains("poebuilds.net") {
        fetch_generic_build_as_pob_xml(raw_clean, "poebuild.net")?
    } else if lower.ends_with(".html") || lower.ends_with(".htm") || resolve_html_source(raw_clean).is_some() {
        fetch_generic_build_as_pob_xml(raw_clean, "Kayıtlı HTML")?
    } else {
        decode_pob_to_xml(raw_clean)?
    };
    let tree_version = roxmltree::Document::parse(&xml_text)
        .ok()
        .and_then(|d| {
            child(d.root_element(), "Tree")
                .and_then(|t| child(t, "Spec"))
                .and_then(|s| s.attribute("treeVersion").map(str::to_string))
        });
    let stat_groups = trade::load_stats_by_group();
    let tree_nodes = load_poe2_tree_nodes(tree_version.as_deref());
    analyze_pob_xml_with_tree(&xml_text, league, &stat_groups, &tree_nodes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_XML: &str = r#"<PathOfBuilding2>
<Build level="92" className="Mercenary" ascendClassName="Witchhunter"/>
<Tree><Spec title="Campaign" nodes="1,2,3"><Sockets><Socket nodeId="123" itemId="7"/></Sockets></Spec></Tree>
<Items>
<Item id="1">Rarity: UNIQUE
Headhunter
Leather Belt
Requires Level 40, 40 Str
LevelReq: 40
Implicits: 1
{enchant}+40 to maximum Life
+55 to Strength
</Item>
<Item id="2">Rarity: RARE
Boots of the Owl
Fencing Boots
Armour: 300
Energy Shield: 50
Requires Level 65, 30 Str, 30 Dex
Implicits: 1
20% increased Movement Speed
{crafted}+45 to maximum Life
8% increased Attack Speed
</Item>
<Item id="3">Rarity: RARE
Jewel of Power
Time-Lost Emerald
LevelReq: 42
Implicits: 0
12% increased Damage
</Item>
<Item id="7">Rarity: RARE
Tree Jewel
Sapphire Jewel
LevelReq: 20
+20 to maximum Mana
</Item>
<ItemSet id="1" title="Ana Set">
<Slot name="Belt" itemId="1"/>
<Slot name="Boots" itemId="2"/>
<Slot name="Jewel 1" itemId="3"/>
<Slot name="Weapon 1 Swap" itemId="2"/>
</ItemSet>
</Items>
</PathOfBuilding2>"#;

    #[test]
    fn parse_item_block_groups_mods() {
        let parsed = parse_pob_item_block(
            "Rarity: RARE\nGreat Boots\nFencing Boots\nArmour: 10\nImplicits: 2\n{enchant}+10 to maximum Life\n20% increased Movement Speed\n+45 to maximum Life\n{rune}Bonded: Rune of X",
        );
        assert_eq!(parsed.name, "Great Boots");
        assert_eq!(parsed.base, "Fencing Boots");
        // Implicits: 2 -> enchant (1) + movement speed (2) implicit sayılır,
        // sonraki satırlar explicit olur (Python davranışıyla aynı).
        assert_eq!(parsed.mods_grouped.len(), 4);
        assert_eq!(parsed.mods_grouped[0].group, ModGroup::Enchant);
        assert_eq!(parsed.mods_grouped[1].group, ModGroup::Implicit);
        assert_eq!(parsed.mods_grouped[2].group, ModGroup::Explicit);
        assert_eq!(parsed.mods_grouped[3].group, ModGroup::Rune);
    }

    #[test]
    fn enchant_rune_line_consumes_implicit_quota() {
        // Gerçek PoB2 örneği (id37): {enchant}{rune} satırı kotayı tüketmeli;
        // tüketmezse ilk explicit mod [Implicit] etiketi alır (eski hata).
        let parsed = parse_pob_item_block(
            "Rarity: RARE\nNew Item\nExpert Plumed Focus\nEnergy Shield: 312\nCrafted: true\nPrefix: LocalIncreasedEnergyShield7\nQuality: 20\nSockets: S S\nRune: Iron Rune\nRune: None\nLevelReq: 75\nImplicits: 1\n{enchant}{rune}20% increased Armour, Evasion and Energy Shield\n+59 to maximum Energy Shield\n93% increased Energy Shield",
        );
        let groups: Vec<ModGroup> = parsed.mods_grouped.iter().map(|m| m.group).collect();
        assert_eq!(groups, vec![ModGroup::Rune, ModGroup::Explicit, ModGroup::Explicit]);
        assert!(parsed.mods_grouped.iter().all(|m| !m.text.starts_with("Rune:")));
    }

    #[test]
    fn selected_variant_filters_other_variant_lines() {
        let parsed = parse_pob_item_block(
            "Rarity: UNIQUE\nPrism of Belief\nDiamond\nVariant: Alpha\nVariant: Beta\nSelected Variant: 2\nImplicits: 0\n{variant:1}+(1-3) to Level of all Alpha Skills\n{variant:2}+(1-3) to Level of all Beta Skills",
        );
        assert_eq!(parsed.mods_grouped.len(), 1);
        assert_eq!(parsed.mods_grouped[0].text, "+(1-3) to Level of all Beta Skills");
        assert_eq!(parsed.mods_grouped[0].group, ModGroup::Explicit);
    }

    #[test]
    fn multi_variant_sets_separate_and_extras_deduped() {
        let xml = r#"<PathOfBuilding2>
<Build level="90" className="Mercenary" ascendClassName=""/>
<Tree><Spec nodes="1"/></Tree>
<Items>
<Item id="1">Rarity: RARE
Flame Staff
Moon Staff
Implicits: 0
10% increased Damage
</Item>
<Item id="2">Rarity: RARE
Uber Staff
Moon Staff
Implicits: 0
20% increased Damage
</Item>
<Item id="3">Rarity: RARE
Shared Jewel
Sapphire
Implicits: 0
5% increased Damage
</Item>
<ItemSet id="1" title="Flame Wall Version">
<Slot name="Weapon 1" itemId="1"/>
<Slot name="Jewel 1" itemId="3"/>
</ItemSet>
<ItemSet id="2" title="Uber Damage Version">
<Slot name="Weapon 1" itemId="2"/>
<Slot name="Jewel 1" itemId="3"/>
</ItemSet>
</Items>
</PathOfBuilding2>"#;
        let result = analyze_pob_xml(xml, "Standard", &StatGroups::new()).unwrap();
        assert_eq!(result.variants.len(), 2);
        assert_eq!(result.variants[0].name, "Flame Wall Version");
        assert_eq!(result.variants[0].items[0].name, "Flame Staff");
        assert_eq!(result.variants[1].name, "Uber Damage Version");
        assert_eq!(result.variants[1].items[0].name, "Uber Staff");
        // Ortak jewel global listede tek kez
        assert_eq!(result.jewels.len(), 1);
    }

    #[test]
    fn slot_priorities_match_python() {
        assert_eq!(slot_priority("Belt", true), 1);
        assert_eq!(slot_priority("Weapon 1", false), 2);
        assert_eq!(slot_priority("Boots", false), 3);
        assert_eq!(slot_priority("Body Armour", false), 4);
        assert_eq!(slot_priority("Helmet", false), 5);
        assert_eq!(slot_priority("Gloves", false), 6);
        assert_eq!(slot_priority("Belt", false), 7);
        assert_eq!(slot_priority("Amulet", false), 8);
        assert_eq!(slot_priority("Ring 1", false), 9);
        assert_eq!(slot_priority("Jewel 1", false), 10);
    }

    #[test]
    fn analyze_xml_end_to_end() {
        let groups: StatGroups = trade::build_stat_index(&serde_json::json!({
            "result": [{"id": "explicit", "entries": [
                {"id": "explicit.stat_life", "text": "+# to maximum Life"}
            ]}, {"id": "enchant", "entries": [
                {"id": "enchant.stat_life", "text": "+# to maximum Life"}
            ]}]
        }));
        let result = analyze_pob_xml(SAMPLE_XML, "Standard", &groups).unwrap();
        assert_eq!(result.level, "92");
        assert_eq!(result.class_name, "Mercenary");
        assert_eq!(result.tree_phases, vec!["Campaign: 3 pasif puanı"]);
        assert_eq!(result.variants.len(), 1);
        let v = &result.variants[0];
        assert_eq!(v.name, "Ana Set");
        // Unique (belt) priority 1, boots 3 -> sıralama [Headhunter, Boots]
        assert_eq!(v.items.len(), 2);
        assert_eq!(v.items[0].name, "Headhunter");
        assert!(v.items[0].is_unique);
        assert_eq!(v.items[1].name, "Boots of the Owl");
        // Swap slot elenmiş olmalı (2. boots item'ı yok)
        assert_eq!(v.items.iter().filter(|i| i.slot.contains("Swap")).count(), 0);
        // Jewel slot + ağaç jewel'ı (id=7) jewels içinde
        assert_eq!(result.jewels.len(), 2);
        assert!(result.jewels.iter().any(|j| j.name == "Tree Jewel"));
        // display_mods: group etiketli gösterim
        assert!(v.items[0].display_mods().iter().any(|m| m.starts_with("[Enchant] ")));
        // Boots'taki +45 life explicit filtreye girmiş olmalı -> URL payload'ında stat_life
        let payload = v.items[1].trade_url.rsplit('/').next().unwrap();
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
        let gz = URL_SAFE_NO_PAD.decode(payload).unwrap();
        let mut decoder = flate2::read::GzDecoder::new(&gz[..]);
        let mut s = String::new();
        decoder.read_to_string(&mut s).unwrap();
        assert!(s.contains("explicit.stat_life"), "payload: {s}");
    }

    #[test]
    fn real_stats_matches_python_fixture() {
        // Gerçek stats.json (proje kökü / poe2_asistan) bulunamazsa testi atla.
        if trade::find_resource("stats.json").is_none() {
            return;
        }
        let groups = trade::load_stats_by_group();
        let result = analyze_pob_xml(SAMPLE_XML, "Standard", &groups).unwrap();
        let boots = &result.variants[0].items[1];
        assert_eq!(boots.name, "Boots of the Owl");
        let payload = boots.trade_url.rsplit('/').next().unwrap();
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
        let gz = URL_SAFE_NO_PAD.decode(payload).unwrap();
        let mut decoder = flate2::read::GzDecoder::new(&gz[..]);
        let mut s = String::new();
        decoder.read_to_string(&mut s).unwrap();
        // Python pob_analyzer aynı girdi için şu filtreleri üretmişti:
        let expected = [
            "implicit.stat_2250533757",
            "explicit.stat_3299347043",
            "explicit.stat_681332047",
        ];
        for id in expected {
            assert!(s.contains(id), "payload içinde {id} yok: {s}");
        }
    }

    #[test]
    #[ignore = "canlı ağ + tarayıcı açar; elle koşulur"]
    fn open_url_smoke() {
        crate::trade::open_url("https://www.pathofexile.com/trade2/search/poe2/Standard").unwrap();
    }

    #[test]
    fn pobb_slug_variants() {
        assert_eq!(pobb_slug("https://pobb.in/dsD5B-Shtuxh"), "dsD5B-Shtuxh");
        assert_eq!(pobb_slug("https://pobb.in/dsD5B-Shtuxh/"), "dsD5B-Shtuxh");
        assert_eq!(pobb_slug("pobb.in/dsD5B-Shtuxh"), "dsD5B-Shtuxh");
        assert_eq!(pobb_slug("https://pobb.in/abc123?x=1#y"), "abc123");
    }

    #[test]
    #[ignore = "canlı ağ testi: cargo test -- --ignored pobb_live"]
    fn pobb_live_link_end_to_end() {
        for input in [
            "https://pobb.in/dsD5B-Shtuxh",
            "pobb.in/dsD5B-Shtuxh",
        ] {
            let xml = decode_pob_to_xml(input).unwrap();
            let result =
                analyze_pob_xml(&xml, "Standard", &trade::load_stats_by_group()).unwrap();
            assert!(
                result.variants.iter().any(|v| !v.items.is_empty()),
                "link analizinde item bulunamadı: {input}"
            );
        }
    }

    #[test]
    fn decode_pob_code_roundtrip() {
        use std::io::Write as _;
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(SAMPLE_XML.as_bytes()).unwrap();
        let comp = enc.finish().unwrap();
        let code = STANDARD.encode(&comp);
        let xml = decode_pob_to_xml(&code).unwrap();
        assert_eq!(xml, SAMPLE_XML);
        // Ham XML aynen geçmeli
        assert_eq!(decode_pob_to_xml(SAMPLE_XML).unwrap(), SAMPLE_XML);
    }

    #[test]
    fn mobalytics_slot_normalization() {
        assert_eq!(normalize_mobalytics_slot("weapon1"), "Weapon 1");
        assert_eq!(normalize_mobalytics_slot("helmet"), "Helmet");
        assert_eq!(normalize_mobalytics_slot("chest"), "Body Armour");
        assert_eq!(normalize_mobalytics_slot("ring2"), "Ring 2");
        assert_eq!(normalize_mobalytics_slot("flask2"), "Flask 2");
        assert_eq!(normalize_mobalytics_slot("charm3"), "Charm 3");
        assert_eq!(normalize_mobalytics_slot("charm4"), "Charm 4");
        assert_eq!(normalize_mobalytics_slot("charm_6"), "Charm 6");
        assert_eq!(normalize_mobalytics_slot("Jewel 2"), "Jewel 2");
        assert_eq!(normalize_mobalytics_slot(""), "Unknown");
    }

    #[test]
    fn mobalytics_item_text_conversion() {
        let item = serde_json::json!({
            "rarity": "RARE",
            "name": "Great Helm",
            "baseName": "Iron Circlet",
            "implicitMods": ["+20 to maximum Life"],
            "explicitMods": [{"text": "8% increased Attack Speed"}]
        });
        let txt = mobalytics_item_to_pob_text(&item);
        let parsed = parse_pob_item_block(&txt);
        assert_eq!(parsed.name, "Great Helm");
        assert_eq!(parsed.mods_grouped[0].group, ModGroup::Implicit);
        assert_eq!(parsed.mods_grouped[1].group, ModGroup::Explicit);
    }

    #[test]
    fn mobalytics_variants_stay_isolated() {
        let html = r#"<html><script>window.__PRELOADED_STATE__ = {"buildVariants":{"values":[
            {"title":"Flame Wall Version","equipment":{"slots":{"weapon1":{"rarity":"UNIQUE","name":"Flame Staff","baseName":"Pyre Staff"},"helmet":{"rarity":"RARE","name":"Flame Helm","baseName":"Iron Circlet"}}}},
            {"title":"Uber Damage Version","equipment":{"slots":{"weapon1":{"rarity":"UNIQUE","name":"Uber Bow","baseName":"Expert Bow"},"helmet":{"rarity":"RARE","name":"Uber Crown","baseName":"Gold Circlet"}}}}
        ]}};</script></html>"#;
        let xml = parse_mobalytics_html(html).unwrap();
        let res = analyze_pob_xml(&xml, "Standard", &HashMap::new()).unwrap();
        assert_eq!(res.variants.len(), 2);
        assert_eq!(res.variants[0].name, "Flame Wall Version");
        assert_eq!(res.variants[1].name, "Uber Damage Version");
        assert!(res.variants[0].items.iter().any(|i| i.name == "Flame Staff"));
        assert!(!res.variants[0].items.iter().any(|i| i.name == "Uber Bow"));
        assert!(res.variants[1].items.iter().any(|i| i.name == "Uber Bow"));
        assert!(!res.variants[1].items.iter().any(|i| i.name == "Flame Staff"));
    }

    #[test]
    fn extract_next_data_supports_remix_context() {
        let html = r#"<html><script>window.__remixContext = {"state":{"loaderData":{"items":[{"slot":"helmet","name":"Remix Helm","baseName":"Iron Circlet","rarity":"RARE"}]}}};</script></html>"#;
        let val = extract_next_data_json(html).unwrap();
        let mut sets = Vec::new();
        collect_generic_item_sets(&val, &mut sets, "Maxroll");
        assert_eq!(sets.len(), 1);
        assert_eq!(sets[0].1[0].0, "helmet");
    }

    #[test]
    fn mobalytics_common_item_and_explicit_descriptions_parse() {
        let html = r#"<html><script>window.__PRELOADED_STATE__ = {"buildVariants":{"values":[
            {"title":"Endgame Monk","equipment":{
                "amulet":{"commonItem":{"name":"Absent Amulet","isUnique":false,"explicitDescriptions":[{"description":"+47 to Spirit"},{"description":"+4 to Level of all Melee Skills"}]}},
                "rightRing":{"commonItem":{"name":"Kalandra's Touch","isUnique":true,"explicitDescriptions":[]}}
            }}
        ]}};</script></html>"#;
        let xml = parse_mobalytics_html(html).unwrap();
        let res = analyze_pob_xml(&xml, "Standard", &HashMap::new()).unwrap();
        assert_eq!(res.variants.len(), 1);
        let items = &res.variants[0].items;
        let ammy = items.iter().find(|i| i.slot == "Amulet").unwrap();
        assert_eq!(ammy.name, "Absent Amulet");
        assert!(ammy.mods_grouped.iter().any(|m| m.text.contains("+47 to Spirit")));
        let ring = items.iter().find(|i| i.slot == "Ring 2").unwrap();
        assert_eq!(ring.name, "Kalandra's Touch");
        assert!(ring.is_unique);
    }

    #[test]
    fn mobalytics_resolves_id_titles_jewels_and_skills_per_variant() {
        let html = r#"<html><script>window.__PRELOADED_STATE__ = {
            "variantMeta":[{"id":"15","title":"Mirror Tier Investment"}],
            "buildVariants":{"values":[{
                "id":"15",
                "equipment":{"belt":{"commonItem":{"name":"Mageblood","isUnique":true,"explicitDescriptions":[]}}},
                "passiveTree":{"jewels":[{"jewelSlug":"voices","isUnique":true,"nodeSlug":"node-60735","prefixSlugs":[],"suffixSlugs":[]}]},
                "skillGems":{"gems":[{"activeSkill":{"name":"Falling Thunder","level":20},"subSkills":[{"gemSlug":"nova-projectiles-i"}]}]}
            }]}
        };</script></html>"#;
        let xml = parse_mobalytics_html(html).unwrap();
        let res = analyze_pob_xml(&xml, "Standard", &HashMap::new()).unwrap();
        assert_eq!(res.variants[0].name, "Mirror Tier Investment");
        assert_eq!(res.variants[0].jewels.len(), 1);
        assert_eq!(res.variants[0].jewels[0].name, "Voices");
        assert_eq!(res.variants[0].skills.len(), 1);
        assert_eq!(res.variants[0].skills[0].gems[0].name, "Falling Thunder");
    }

    #[test]
    fn mobalytics_populates_known_poe2_unique_stats_and_runes() {
        let html = r#"<html><script>window.__PRELOADED_STATE__ = {
            "buildVariants": {
                "values": [{
                    "id": "1",
                    "title": "Endgame",
                    "equipment": {
                        "slots": {
                            "belt": { "commonItem": { "name": "Mageblood", "isUnique": true, "explicitDescriptions": [] } },
                            "body": { "commonItem": { "name": "Forgotten Warden", "isUnique": true, "explicitDescriptions": [] }, "runes": [{"slug": "idol-of-eramir"}] },
                            "rightRing": { "commonItem": { "name": "Kalandra's Touch", "isUnique": true, "explicitDescriptions": [] } }
                        }
                    }
                }]
            }
        };</script></html>"#;
        let xml = parse_mobalytics_html(html).unwrap();
        let res = analyze_pob_xml(&xml, "Standard", &HashMap::new()).unwrap();
        let items = &res.variants[0].items;
        let mb = items.iter().find(|i| i.name == "Mageblood").unwrap();
        assert!(mb.mods_grouped.iter().any(|m| m.text.contains("Mage's Legacy")));
        let fw = items.iter().find(|i| i.name == "Forgotten Warden").unwrap();
        assert!(fw.mods_grouped.iter().any(|m| m.text.contains("Spirit Vessel")));
        assert!(fw.mods_grouped.iter().any(|m| m.text.contains("Idol Of Eramir")));
        let kt = items.iter().find(|i| i.name == "Kalandra's Touch").unwrap();
        assert!(kt.mods_grouped.iter().any(|m| m.text.contains("Reflects your other Ring")));
    }
}
