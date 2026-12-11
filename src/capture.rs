//! Ekran yakalama (Win32 GDI BitBlt/GetDIBits).
//! Python `pot.py` içindeki `screen.grabWindow` bölgeleriyle birebir:
//! Life/ES kutusu: (x=%2, y=%72.5, w=%13, h=%9), Mana kutusu: (x=%84, y=%74.5, w=%13, h=%6).

use anyhow::{anyhow, Result};
use image::{ImageBuffer, Rgb, RgbImage};

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::UI::HiDpi::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    /// Süreci DPI-farkında yap (koordinatların fiziksel piksel olması için).
    /// winit zaten ayarlamış olabilir; sonuç yoksayılır.
    pub fn ensure_dpi_awareness() {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
    }

    pub fn virtual_screen_rect() -> (i32, i32, i32, i32) {
        unsafe {
            (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            )
        }
    }

    /// Birincil monitörün dikdörtgeni (Python `primaryScreen` karşılığı).
    pub fn primary_screen_rect() -> (i32, i32, i32, i32) {
        unsafe {
            let hmonitor = MonitorFromPoint(POINT { x: 0, y: 0 }, 1);
            if !hmonitor.is_null() {
                let mut info = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    rcMonitor: RECT {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    },
                    rcWork: RECT {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    },
                    dwFlags: 0,
                };
                if GetMonitorInfoW(hmonitor, &mut info) != 0 {
                    let r = info.rcMonitor;
                    if r.right > r.left && r.bottom > r.top {
                        return (r.left, r.top, r.right - r.left, r.bottom - r.top);
                    }
                }
            }
            virtual_screen_rect()
        }
    }

    pub fn capture_rect(x: i32, y: i32, w: i32, h: i32) -> Option<Vec<u8>> {
        if w <= 0 || h <= 0 {
            return None;
        }
        unsafe {
            let screen_dc = GetDC(std::ptr::null_mut());
            if screen_dc.is_null() {
                return None;
            }
            let mem_dc = CreateCompatibleDC(screen_dc);
            let bmp = CreateCompatibleBitmap(screen_dc, w, h);
            let old = SelectObject(mem_dc, bmp as HGDIOBJ);
            let ok = BitBlt(mem_dc, 0, 0, w, h, screen_dc, x, y, SRCCOPY);
            let mut buffer = vec![0u8; (w as usize) * (h as usize) * 4];
            let mut result: Option<Vec<u8>> = None;
            if ok != 0 {
                let mut bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w,
                        biHeight: -h, // negatif = üstten alta satırlar
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: 0, // BI_RGB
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
                let lines = GetDIBits(
                    screen_dc,
                    bmp,
                    0,
                    h as u32,
                    buffer.as_mut_ptr() as *mut c_void,
                    &mut bmi,
                    DIB_RGB_COLORS,
                );
                if lines == h {
                    result = Some(buffer);
                }
            }
            SelectObject(mem_dc, old);
            DeleteObject(bmp as HGDIOBJ);
            DeleteDC(mem_dc);
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            result
        }
    }
}

/// Python'ın `grabWindow` oranları: (x, y, w, h) kesirleri.
/// Mana kutusu sağ kenara genişletildi (eski %97 kesimi son rakamı kırpıyordu).
pub const LIFE_REGION: (f64, f64, f64, f64) = (0.015, 0.72, 0.145, 0.11);
pub const MANA_REGION: (f64, f64, f64, f64) = (0.87, 0.745, 0.125, 0.055);
/// Sağ taraftaki aktif görev takip kutusu (Campaign OCR takibi için).
pub const QUEST_REGION: (f64, f64, f64, f64) = (0.75, 0.22, 0.245, 0.32);
/// Sağ üstteki oyun içi köşe minimap bölgesi (otomatik layout tespiti için).
pub const MINIMAP_REGION: (f64, f64, f64, f64) = (0.84, 0.02, 0.15, 0.18);

/// Kesirli bölgeyi piksel dikdörtgenine çevirir.
pub fn region_rect(
    screen: (i32, i32, i32, i32),
    frac: (f64, f64, f64, f64),
) -> (i32, i32, i32, i32) {
    let (sx, sy, sw, sh) = screen;
    let (fx, fy, fw, fh) = frac;
    (
        sx + (sw as f64 * fx).round() as i32,
        sy + (sh as f64 * fy).round() as i32,
        (sw as f64 * fw).round() as i32,
        (sh as f64 * fh).round() as i32,
    )
}

fn bgra_to_rgb(buf: &[u8], w: u32, h: u32) -> RgbImage {
    let mut img: RgbImage = ImageBuffer::new(w, h);
    for (x, y, px) in img.enumerate_pixels_mut() {
        let i = (((y * w + x) * 4) as usize) + 2;
        // GetDIBits çıktısı BGRA (üstten alta)
        *px = Rgb([buf[i], buf[i - 1], buf[i - 2]]);
    }
    img
}

/// Life/ES ve Mana bölgelerini yakalar (BGRA -> RGB çevrimi dahil).
pub fn capture_life_and_mana() -> Result<(RgbImage, RgbImage)> {
    #[cfg(not(windows))]
    {
        Err(anyhow!("Ekran yakalama yalnızca Windows'ta desteklenir"))
    }
    #[cfg(windows)]
    {
        let screen = screen_rect();
        let grab = |frac: (f64, f64, f64, f64)| -> Result<RgbImage> {
            let (x, y, w, h) = region_rect(screen, frac);
            let buf = imp::capture_rect(x, y, w, h)
                .ok_or_else(|| anyhow!("Ekran bölgesi yakalanamadı"))?;
            Ok(bgra_to_rgb(&buf, w as u32, h as u32))
        };
        Ok((grab(LIFE_REGION)?, grab(MANA_REGION)?))
    }
}

/// Sağdaki görev listesi bölgesini yakalar.
pub fn capture_quest_region() -> Result<RgbImage> {
    #[cfg(not(windows))]
    {
        Err(anyhow!("Ekran yakalama yalnızca Windows'ta desteklenir"))
    }
    #[cfg(windows)]
    {
        let screen = screen_rect();
        let (x, y, w, h) = region_rect(screen, QUEST_REGION);
        let buf = imp::capture_rect(x, y, w, h)
            .ok_or_else(|| anyhow!("Görev bölgesi yakalanamadı"))?;
        Ok(bgra_to_rgb(&buf, w as u32, h as u32))
    }
}

/// Sağ üstteki oyun içi köşe minimap bölgesini yakalar (0=Dar, 1=Normal, 2=Geniş).
pub fn minimap_region_for_mode(mode: u8) -> (f64, f64, f64, f64) {
    match mode {
        0 => (0.86, 0.02, 0.13, 0.16),
        2 => (0.79, 0.015, 0.20, 0.24),
        _ => MINIMAP_REGION,
    }
}

/// Sağ üstteki oyun içi köşe minimap bölgesini seçili yakalama moduna göre yakalar.
pub fn capture_corner_minimap_mode(mode: u8) -> Result<RgbImage> {
    #[cfg(not(windows))]
    {
        let _ = mode;
        Err(anyhow!("Ekran yakalama yalnızca Windows'ta desteklenir"))
    }
    #[cfg(windows)]
    {
        let screen = screen_rect();
        let (x, y, w, h) = region_rect(screen, minimap_region_for_mode(mode));
        let buf = imp::capture_rect(x, y, w, h)
            .ok_or_else(|| anyhow!("Minimap bölgesi yakalanamadı"))?;
        Ok(bgra_to_rgb(&buf, w as u32, h as u32))
    }
}

/// Sağ üstteki oyun içi köşe minimap bölgesini yakalar.
#[allow(dead_code)]
pub fn capture_corner_minimap() -> Result<RgbImage> {
    capture_corner_minimap_mode(1)
}

/// Ekranın ortasındaki tam harita (`Tab` haritası) bölgesini yakalar (Öğrenme modu için).
pub fn capture_center_map_region() -> Result<RgbImage> {
    #[cfg(not(windows))]
    {
        Err(anyhow!("Ekran yakalama yalnızca Windows'ta desteklenir"))
    }
    #[cfg(windows)]
    {
        let screen = screen_rect();
        let (x, y, w, h) = region_rect(screen, (0.22, 0.16, 0.56, 0.66));
        let buf = imp::capture_rect(x, y, w, h)
            .ok_or_else(|| anyhow!("Orta harita bölgesi yakalanamadı"))?;
        Ok(bgra_to_rgb(&buf, w as u32, h as u32))
    }
}

#[cfg(windows)]
pub fn ensure_dpi_awareness() {
    imp::ensure_dpi_awareness();
}

/// (x, y, w, h) **birincil** ekran dikdörtgeni — yakalama bölgeleri ve
/// overlay penceresi yalnızca ana ekranda çalışır (Python `primaryScreen` ile aynı).
#[cfg(windows)]
pub fn screen_rect() -> (i32, i32, i32, i32) {
    imp::primary_screen_rect()
}

#[cfg(not(windows))]
pub fn screen_rect() -> (i32, i32, i32, i32) {
    (0, 0, 1920, 1080)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_math_matches_python_fractions() {
        // 1920x1080 sanal ekran varsayımı
        let (x, y, w, h) = region_rect((0, 0, 1920, 1080), LIFE_REGION);
        assert_eq!((x, w), (29, 278));
        assert_eq!((y, h), (778, 119));
        let (x, y, w, h) = region_rect((0, 0, 1920, 1080), MANA_REGION);
        assert_eq!((x, w), (1670, 240)); // round(1920*.87)=1670, round(1920*.125)=240
        assert_eq!((y, h), (805, 59));
    }

    #[cfg(windows)]
    #[test]
    fn capture_smoke_on_live_desktop() {
        ensure_dpi_awareness();
        let (life, mana) = capture_life_and_mana().expect("ekran yakalama başarısız");
        assert!(life.width() > 0 && life.height() > 0);
        assert!(mana.width() > 0 && mana.height() > 0);
        // Oranlar: mana kutusu life kutusundan daha kısa
        assert!(mana.height() < life.height());
    }
}
