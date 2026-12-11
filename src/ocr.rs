//! OCR tarafı (saf mantık): sayı çifti çıkarma, Life/Shield/Mana kutu parse,
//! kaynak takipçisi, uyarı kararı ve Tesseract öncesi görüntü işleme.
//! Python `pot.py` içindeki `extract_number_pair`, `parse_left_box`,
//! `parse_right_box`, `PoeOverlay.update_stat`/`qpixmap_to_ocr_image` portudur.

use image::{GrayImage, ImageBuffer, Luma, RgbImage};

pub type NumPair = (i64, i64);

/// "1.234 / 5.678" benzeri çifti çeker. Python `extract_number_pair` ile aynı:
/// cur <= mx * 2.5 koşulu OCR hatalarını eler.
pub fn extract_number_pair(line: &str) -> Option<NumPair> {
    use std::sync::OnceLock;
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"(\d[\d\.,]*)\s*/\s*(\d[\d\.,]*)").unwrap()
    });
    let cap = re.captures(line)?;
    let parse = |s: &str| -> i64 {
        let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
        digits.parse().unwrap_or(0)
    };
    let cur = parse(&cap[1]);
    let mx = parse(&cap[2]);
    if mx > 0 && (cur as f64) <= (mx as f64) * 2.5 {
        Some((cur, mx))
    } else {
        None
    }
}

#[inline]
fn is_ignored_resource_label(low: &str) -> bool {
    low.contains("war")
        || low.contains("ard")
        || low.contains("rag")
        || low.contains("spi")
        || low.contains("rit")
        || low.contains("hon")
        || low.contains("res")
}

/// Sol alt kutu (yalnızca Life/Shield). Ward, Rage, Spirit vb. değerler kesinlikle yoksayılır.
pub fn parse_left_box(text: &str) -> (Option<NumPair>, Option<NumPair>) {
    let mut life_val: Option<NumPair> = None;
    let mut shield_val: Option<NumPair> = None;
    let mut unmatched: Vec<NumPair> = Vec::new();

    for line in text.lines() {
        let Some(pair) = extract_number_pair(line) else {
            continue;
        };
        let low = line.to_lowercase();
        if low.contains("lif") || low.contains("1if") || low.contains("ife") {
            life_val = Some(pair);
        } else if low.contains("sh") || low.contains("eld") || low.contains("hie") {
            shield_val = Some(pair);
        } else if is_ignored_resource_label(&low) || low.contains("man") || low.contains("ana") {
            continue; // Ward, Rage, Spirit, Honour vb. yoksay
        } else if !low.chars().any(|c| c.is_ascii_alphabetic()) {
            // Yalnızca etiket okunamayan saf sayı satırları fallback'e alınır
            unmatched.push(pair);
        }
    }

    if life_val.is_none() {
        life_val = unmatched.first().copied();
    }
    if shield_val.is_none() {
        shield_val = unmatched.get(1).copied();
    }
    (life_val, shield_val)
}

/// Sağ alt kutu (yalnızca Mana). Spirit, Rage, Ward vb. satırlar kesinlikle yoksayılır.
pub fn parse_right_box(text: &str) -> Option<NumPair> {
    let mut fallback: Option<NumPair> = None;
    for line in text.lines() {
        let Some(pair) = extract_number_pair(line) else {
            continue;
        };
        let low = line.to_lowercase();
        if low.contains("man") || low.contains("ana") {
            return Some(pair);
        }
        if is_ignored_resource_label(&low)
            || low.contains("lif")
            || low.contains("sh")
            || low.contains("eld")
        {
            continue;
        }
        if !low.chars().any(|c| c.is_ascii_alphabetic()) && fallback.is_none() {
            fallback = Some(pair);
        }
    }
    fallback
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resource {
    Life,
    Shield,
    Mana,
}

impl Resource {
    fn idx(self) -> usize {
        match self {
            Resource::Life => 0,
            Resource::Shield => 1,
            Resource::Mana => 2,
        }
    }
}

/// `update_stat` mantığı: tek seferlik ani OCR sıçramasını reddet, son geçerli değeri
/// 0.9 sn tut; ancak ardışık 2 okumada aynı yeni `max` gelirse (karakter değişimi)
/// anında yeni karaktere geç.
#[derive(Debug, Default)]
pub struct ResourceTracker {
    known_max: [Option<i64>; 3],
    last_valid: [Option<NumPair>; 3],
    last_seen: [f64; 3],
    pending_max: [Option<i64>; 3],
    pending_count: [u8; 3],
}

impl ResourceTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update(&mut self, kind: Resource, val: Option<NumPair>, now: f64) -> Option<NumPair> {
        let i = kind.idx();
        if let Some((cur, mx)) = val {
            let expired = self.last_valid[i].is_some() && (now - self.last_seen[i] > 0.9);
            let accepted = match self.known_max[i] {
                None => true,
                _ if expired => true,
                Some(prev) => ((mx - prev).abs() as f64) <= (10f64).max(prev as f64 * 0.35),
            };
            if accepted {
                self.known_max[i] = Some(mx);
                self.last_valid[i] = Some((cur, mx));
                self.last_seen[i] = now;
                self.pending_max[i] = None;
                self.pending_count[i] = 0;
                return Some((cur, mx));
            }
            // Karakter değişimi: ardışık 2 okuma yeni max üzerinde uzlaşırsa kabul et
            let matches_pending = self.pending_max[i]
                .map(|pm| ((mx - pm).abs() as f64) <= (5f64).max(pm as f64 * 0.15))
                .unwrap_or(false);
            if matches_pending {
                self.pending_count[i] = self.pending_count[i].saturating_add(1);
                if self.pending_count[i] >= 2 {
                    self.known_max[i] = Some(mx);
                    self.last_valid[i] = Some((cur, mx));
                    self.last_seen[i] = now;
                    self.pending_max[i] = None;
                    self.pending_count[i] = 0;
                    return Some((cur, mx));
                }
            } else {
                self.pending_max[i] = Some(mx);
                self.pending_count[i] = 1;
            }
        }
        if let Some(pair) = self.last_valid[i] {
            if now - self.last_seen[i] <= 0.9 {
                return Some(pair);
            }
        }
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertMode {
    Red,
    Blue,
    Both,
}

/// Can + Shield toplamı üzerinden (varsayılan %40) uyarı kararı.
/// `(life_cur + shield_cur) <= (life_max + shield_max) * threshold_ratio` ise `Red`/`Both` döner.
pub fn decide_alert_with_threshold(
    life: Option<NumPair>,
    shield: Option<NumPair>,
    mana: Option<NumPair>,
    threshold_ratio: f64,
) -> Option<AlertMode> {
    let (l_cur, l_max) = match life {
        Some((c, m)) if m > 1 => (c, m),
        _ => (0, 0),
    };
    let (s_cur, s_max) = match shield {
        Some((c, m)) if m > 0 => (c, m),
        _ => (0, 0),
    };
    let total_cur = l_cur + s_cur;
    let total_max = l_max + s_max;
    let low_hp = total_max > 0 && (total_cur as f64) <= (total_max as f64) * threshold_ratio;

    let low_mana = mana
        .map(|(cur, mx)| mx > 0 && (cur as f64) <= mx as f64 * threshold_ratio)
        .unwrap_or(false);
    match (low_hp, low_mana) {
        (true, true) => Some(AlertMode::Both),
        (true, false) => Some(AlertMode::Red),
        (false, true) => Some(AlertMode::Blue),
        (false, false) => None,
    }
}

/// Varsayılan %40 altı uyarı kararı.
#[allow(dead_code)]
pub fn decide_alert(
    life: Option<NumPair>,
    shield: Option<NumPair>,
    mana: Option<NumPair>,
) -> Option<AlertMode> {
    decide_alert_with_threshold(life, shield, mana, 0.40)
}

/// Overlay bilgi satırı: "Can: x/y | ES: x/y | Mana: x/y"
pub fn format_status_text(
    life: Option<NumPair>,
    shield: Option<NumPair>,
    mana: Option<NumPair>,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some((cur, mx)) = life {
        parts.push(format!("Can: {cur}/{mx}"));
    }
    if let Some((cur, mx)) = shield {
        parts.push(format!("ES: {cur}/{mx}"));
    }
    if let Some((cur, mx)) = mana {
        parts.push(format!("Mana: {cur}/{mx}"));
    }
    parts.join(" | ")
}

/// Parlak + nötr (beyazımsı) piksel mi?
/// Anti-aliased Life/Shield rakamlarını da yakalamak için min >= 115, diff <= 65.
pub fn is_white_text_pixel(r: u8, g: u8, b: u8) -> bool {
    let mn = r.min(g).min(b);
    let mx = r.max(g).max(b);
    let diff = mx - mn;
    mn >= 115 && diff <= 65
}

/// Tesseract öncesi işleme (Python `qpixmap_to_ocr_image` portu):
/// 3x büyüt -> beyaz metni bul -> ters çevir (siyah metin/beyaz zemin) -> 16px beyaz çerçeve.
pub fn preprocess_for_ocr(src: &RgbImage) -> GrayImage {
    let (w, h) = (src.width(), src.height());
    let resized = image::imageops::resize(src, w * 3, h * 3, image::imageops::FilterType::CatmullRom);
    let border = 16u32;
    let mut out: GrayImage = ImageBuffer::from_pixel(
        resized.width() + border * 2,
        resized.height() + border * 2,
        Luma([255u8]),
    );
    for (x, y, px) in resized.enumerate_pixels() {
        let [r, g, b] = px.0;
        let v = if is_white_text_pixel(r, g, b) { 0 } else { 255 };
        out.put_pixel(x + border, y + border, Luma([v]));
    }
    out
}

/// Sağdaki görev listesi için ön işleme: hem beyaz metni hem de PoE 2'nin
/// altın/krem görev başlıklarını izole eder.
pub fn preprocess_quest_for_ocr(src: &RgbImage) -> GrayImage {
    let (w, h) = (src.width(), src.height());
    let resized = image::imageops::resize(src, w * 2, h * 2, image::imageops::FilterType::CatmullRom);
    let border = 12u32;
    let mut out: GrayImage = ImageBuffer::from_pixel(
        resized.width() + border * 2,
        resized.height() + border * 2,
        Luma([255u8]),
    );
    for (x, y, px) in resized.enumerate_pixels() {
        let [r, g, b] = px.0;
        let is_quest_px = r >= 135 && g >= 115 && b <= r && (r as i16 - b as i16) <= 135;
        let v = if is_quest_px { 0 } else { 255 };
        out.put_pixel(x + border, y + border, Luma([v]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_pair_handles_separators() {
        assert_eq!(extract_number_pair("Life 1,234 / 5,678"), Some((1234, 5678)));
        assert_eq!(extract_number_pair("500/1000"), Some((500, 1000)));
        // cur > mx*2.5 reddedilir
        assert_eq!(extract_number_pair("9999 / 10"), None);
        assert_eq!(extract_number_pair("sayı yok"), None);
    }

    #[test]
    fn left_box_classifies_and_ignores_ward() {
        let text = "1,000 / 2,000 Life\n300 / 900 Shield\n999 / 999 Ward";
        let (life, shield) = parse_left_box(text);
        assert_eq!(life, Some((1000, 2000)));
        assert_eq!(shield, Some((300, 900)));
    }

    #[test]
    fn left_box_falls_back_to_unmatched_order() {
        let text = "100 / 200\n50 / 80";
        let (life, shield) = parse_left_box(text);
        assert_eq!(life, Some((100, 200)));
        assert_eq!(shield, Some((50, 80)));
    }

    #[test]
    fn right_box_prefers_mana_and_skips_spirit() {
        assert_eq!(
            parse_right_box("Spirit 10 / 100\nMana 250 / 500"),
            Some((250, 500))
        );
        assert_eq!(parse_right_box("123 / 456"), Some((123, 456)));
        assert_eq!(parse_right_box("Spirit 10 / 100"), None);
        assert_eq!(parse_right_box("Rage 0/30"), None);
        assert_eq!(
            parse_right_box("Mana 1.044/1.044\nSpirit 5/100\nRage 0/30"),
            Some((1044, 1044))
        );
        let (life, shield) = parse_left_box("Life 1/1\nShield 5.017/5.017\nWard 108/108");
        assert_eq!(life, Some((1, 1)));
        assert_eq!(shield, Some((5017, 5017)));
    }

    #[test]
    fn tracker_rejects_max_jump_and_expires() {
        let mut t = ResourceTracker::new();
        assert_eq!(t.update(Resource::Life, Some((900, 1000)), 0.0), Some((900, 1000)));
        // max 1000 -> 2000 sıçraması reddedilir, 0.9s içinde eski değer döner
        assert_eq!(t.update(Resource::Life, Some((1900, 2000)), 0.5), Some((900, 1000)));
        // 0.9s sonrasında eski değer de düşer
        assert_eq!(t.update(Resource::Life, None, 1.5), None);
        // küçük sapma kabul edilir
        assert_eq!(t.update(Resource::Life, Some((950, 1050)), 2.0), Some((950, 1050)));
    }

    #[test]
    fn tracker_adapts_on_character_switch() {
        let mut t = ResourceTracker::new();
        assert_eq!(t.update(Resource::Life, Some((2400, 2500)), 0.0), Some((2400, 2500)));
        // 1. farklı max (yeni karakter) tek seferlik sıçrama olabilir -> henüz eski döner
        assert_eq!(t.update(Resource::Life, Some((54, 54)), 0.2), Some((2400, 2500)));
        // 2. ardışık okuma aynı yeni max'ı doğrularsa anında yeni karaktere geçer
        assert_eq!(t.update(Resource::Life, Some((54, 54)), 0.4), Some((54, 54)));
    }

    #[test]
    fn alert_thresholds() {
        // %40 eşiği: 400/1000 = %40 -> Red
        assert_eq!(decide_alert(Some((400, 1000)), None, Some((800, 1000))), Some(AlertMode::Red));
        // Can+ES toplamı: 900/1000 + 100/1000 = 1000/2000 (%50 > %40) -> uyarı yok!
        assert_eq!(decide_alert(Some((900, 1000)), Some((100, 1000)), None), None);
        // Can+ES toplamı: 500/1000 + 100/1000 = 600/2000 (%30 <= %40) -> Red
        assert_eq!(decide_alert(Some((500, 1000)), Some((100, 1000)), None), Some(AlertMode::Red));
        assert_eq!(decide_alert(None, None, Some((100, 1000))), Some(AlertMode::Blue));
        assert_eq!(
            decide_alert(Some((1, 1000)), None, Some((1, 1000))),
            Some(AlertMode::Both)
        );
        assert_eq!(decide_alert(Some((900, 1000)), None, Some((900, 1000))), None);
        // Life mx>1 koşulu: (0,1) düşük sayılmaz
        assert_eq!(decide_alert(Some((0, 1)), None, None), None);
    }

    #[test]
    fn white_text_pixel_classification() {
        assert!(is_white_text_pixel(255, 255, 255));
        assert!(is_white_text_pixel(150, 140, 140));
        assert!(!is_white_text_pixel(200, 30, 30)); // doygun kırmızı zemin
        assert!(!is_white_text_pixel(100, 100, 100)); // koyu gri
    }

    #[test]
    fn preprocess_dimensions_and_inversion() {
        let mut img: RgbImage = ImageBuffer::from_pixel(10, 5, image::Rgb([255, 255, 255]));
        img.put_pixel(0, 0, image::Rgb([0, 0, 0]));
        let out = preprocess_for_ocr(&img);
        assert_eq!(out.width(), 10 * 3 + 32);
        assert_eq!(out.height(), 5 * 3 + 32);
        // çerçeve beyaz
        assert_eq!(out.get_pixel(0, 0).0[0], 255);
        // beyaz iç alan -> siyah metin
        assert_eq!(out.get_pixel(16 + 15, 16 + 7).0[0], 0);
    }

    #[test]
    fn status_text_format() {
        assert_eq!(
            format_status_text(Some((900, 1000)), Some((50, 100)), None),
            "Can: 900/1000 | ES: 50/100"
        );
        assert_eq!(format_status_text(None, None, None), "");
    }
}
