//! Native Win32 layered overlay penceresi.
//!
//! egui'nin şeffaf viewport'u bu kurulumda opak siyah bastığı için overlay
//! buradaki ayrı bir pencerede çizilir: `WS_EX_LAYERED | WS_EX_TRANSPARENT`
//! + `UpdateLayeredWindow` ile piksel başına alfa. Kenar ışıması (Python
//! `paintEvent` gradyanı) premultiplied BGRA arabelleğe yazılıp basılır;
//! bilgi etiketi GDI ile aynı arabelleğin üzerine çizilir.

use crate::ocr::AlertMode;
use crate::overlay::Shared;

#[cfg(windows)]
pub struct NativeOverlay {
    hwnd_slot: std::sync::Arc<std::sync::Mutex<isize>>,
    join: Option<std::thread::JoinHandle<()>>,
}

#[cfg(not(windows))]
pub struct NativeOverlay;

impl NativeOverlay {
    pub fn start(shared: Shared) -> Self {
        #[cfg(windows)]
        {
            let slot = std::sync::Arc::new(std::sync::Mutex::new(0isize));
            let slot_clone = slot.clone();
            let join = std::thread::spawn(move || {
                imp::thread_main(slot_clone, shared);
            });
            Self {
                hwnd_slot: slot,
                join: Some(join),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = shared;
            Self
        }
    }

    pub fn stop(&mut self) {
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::WindowsAndMessaging::*;
            let hwnd = self.hwnd_slot.lock().map(|v| *v).unwrap_or(0);
            if hwnd > 0 {
                unsafe {
                    PostMessageW(
                        hwnd as *mut std::ffi::c_void,
                        WM_CLOSE,
                        0,
                        0,
                    );
                }
            }
            if let Some(j) = self.join.take() {
                let _ = j.join();
            }
        }
    }
}

#[cfg(windows)]
impl Drop for NativeOverlay {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    use super::{AlertMode, Shared};

    const WM_TIMER_NATIVE: u32 = 0x0113;

    struct NativeState {
        shared: Shared,
        last_sig: String,
    }

    fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
        (r as COLORREF) | ((g as COLORREF) << 8) | ((b as COLORREF) << 16)
    }

    pub(super) fn thread_main(hwnd_slot: std::sync::Arc<std::sync::Mutex<isize>>, shared: Shared) {
        unsafe {
            let class_name: Vec<u16> = "PoE2AsistanOverlay"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let hinstance = GetModuleHandleW(std::ptr::null());
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
            };
            if RegisterClassW(&wc) == 0 {
                return;
            }
            let (sx, sy, sw, sh) = crate::capture::screen_rect();
            let title: Vec<u16> = "PoE 2 Asistan Overlay"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                sx,
                sy,
                sw.max(1),
                sh.max(1),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return;
            }
            let state = Box::new(NativeState {
                shared,
                last_sig: String::new(),
            });
            let state_ptr = Box::into_raw(state);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
            if let Ok(mut s) = hwnd_slot.lock() {
                *s = hwnd as isize;
            }
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SetTimer(hwnd, 1, 50, None);

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = Box::from_raw(state_ptr);
            if let Ok(mut s) = hwnd_slot.lock() {
                *s = 0;
            }
        }
    }

    unsafe extern "system" fn wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_TIMER_NATIVE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut NativeState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    on_timer(hwnd, state);
                }
                0
            }
            WM_PAINT => 0, // çizim UpdateLayeredWindow ile yapılır
            WM_ERASEBKGND => 1,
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

    fn on_timer(hwnd: HWND, state: &mut NativeState) {
        let (status_text, mode, pulse_step, guide_arrow, edit_mode) = {
            let mut s = state.shared.lock().unwrap();
            let m = s.effective_mode();
            let ga = s.guide_arrow.clone();
            if m.is_some() || ga.is_some() {
                s.pulse_step = (s.pulse_step + 1) % 20;
            }
            (s.status_text.clone(), m, s.pulse_step, ga, s.edit_mode)
        };
        let sig = format!(
            "{status_text}|{mode:?}|{pulse_step}|{:?}|{edit_mode}",
            guide_arrow.as_ref().map(|(_, _, l)| l.as_str())
        );
        if sig == state.last_sig {
            return;
        }
        state.last_sig = sig;
        paint_overlay(hwnd, &status_text, mode, pulse_step, guide_arrow.as_ref(), edit_mode);
    }

    fn paint_overlay(
        hwnd: HWND,
        status_text: &str,
        mode: Option<AlertMode>,
        pulse_step: u32,
        guide_arrow: Option<&(f32, f32, String)>,
        edit_mode: bool,
    ) {
        unsafe {
            let (sx, sy, sw, sh) = crate::capture::screen_rect();
            let (w, h) = (sw.max(1) as i32, sh.max(1) as i32);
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
            let bmp = CreateDIBSection(
                mem_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if bmp.is_null() || bits.is_null() {
                DeleteDC(mem_dc);
                ReleaseDC(std::ptr::null_mut(), screen_dc);
                return;
            }
            let old_bmp = SelectObject(mem_dc, bmp as HGDIOBJ);
            let buf = std::slice::from_raw_parts_mut(bits as *mut u8, (w as usize) * (h as usize) * 4);
            buf.fill(0);

            draw_info_label(mem_dc, status_text);
            if edit_mode {
                draw_edit_ocr_frames(mem_dc, w, h);
            }
            if let Some((dx, dy, label)) = guide_arrow {
                draw_guide_arrow(mem_dc, w, h, *dx, *dy, label, pulse_step);
            }
            apply_border_and_premultiply(buf, w, h, mode, pulse_step);

            let mut dst_pos = POINT { x: sx, y: sy };
            let mut src_pos = POINT { x: 0, y: 0 };
            let size = SIZE {
                cx: w,
                cy: h,
            };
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
    }

    unsafe fn draw_info_label(mem_dc: HDC, status_text: &str) {
        let text = format!(
            "PoE 2 Asistan | F9: Test | F10: PoB & Trade | F12: Kapat\n{status_text}"
        );
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        // Segoe UI ~12pt (negatif yükseklik = karakter yüksekliği)
        let font = CreateFontW(
            -16,
            0,
            0,
            0,
            400, // FW_NORMAL
            0,
            0,
            0,
            1, // DEFAULT_CHARSET
            0,
            0,
            0,
            0,
            "Segoe UI".encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>().as_ptr(),
        );
        let old_font = if font.is_null() {
            std::ptr::null_mut()
        } else {
            SelectObject(mem_dc, font as HGDIOBJ)
        };

        // Metin boyutunu ölç
        let mut rect = RECT {
            left: 30,
            top: 30,
            right: 3000,
            bottom: 1000,
        };
        DrawTextW(
            mem_dc,
            wide.as_ptr(),
            -1,
            &mut rect,
            DT_LEFT | DT_TOP | DT_WORDBREAK | DT_CALCRECT,
        );
        let pad = 10;
        let box_rect = RECT {
            left: rect.left - pad,
            top: rect.top - pad,
            right: rect.right + pad,
            bottom: rect.bottom + pad,
        };
        // Arka plan kutusu + altın kenarlık
        let brush = CreateSolidBrush(rgb(20, 20, 25));
        let pen = CreatePen(0, 1, rgb(226, 192, 125)); // PS_SOLID
        let old_brush = SelectObject(mem_dc, brush as HGDIOBJ);
        let old_pen = SelectObject(mem_dc, pen as HGDIOBJ);
        RoundRect(
            mem_dc,
            box_rect.left,
            box_rect.top,
            box_rect.right,
            box_rect.bottom,
            16,
            16,
        );
        SelectObject(mem_dc, old_brush);
        SelectObject(mem_dc, old_pen);

        // Metin
        SetBkMode(mem_dc, 1); // TRANSPARENT
        SetTextColor(mem_dc, rgb(226, 192, 125));
        let mut text_rect = rect;
        DrawTextW(
            mem_dc,
            wide.as_ptr(),
            -1,
            &mut text_rect,
            DT_LEFT | DT_TOP | DT_WORDBREAK,
        );

        if !font.is_null() {
            SelectObject(mem_dc, old_font);
            DeleteObject(font as HGDIOBJ);
        }
        DeleteObject(brush as HGDIOBJ);
        DeleteObject(pen as HGDIOBJ);
    }

    unsafe fn draw_edit_ocr_frames(dc: HDC, w: i32, h: i32) {
        let regions = [
            (crate::capture::LIFE_REGION, "Life/Shield OCR"),
            (crate::capture::MANA_REGION, "Mana OCR"),
            (crate::capture::QUEST_REGION, "Görev OCR"),
            (crate::capture::MINIMAP_REGION, "Köşe Minimap"),
        ];
        let pn = CreatePen(0, 2, (240u32) | (195u32 << 8) | (90u32 << 16));
        let br = GetStockObject(NULL_BRUSH as i32);
        let op = SelectObject(dc, pn as HGDIOBJ);
        let ob = SelectObject(dc, br);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, (240u32) | (195u32 << 8) | (90u32 << 16));
        for (frac, lbl) in regions {
            let (rx, ry, rw, rh) = crate::capture::region_rect((0, 0, w, h), frac);
            Rectangle(dc, rx, ry, rx + rw, ry + rh);
            let wide: Vec<u16> = lbl.encode_utf16().chain(std::iter::once(0)).collect();
            let mut tr = RECT {
                left: rx + 4,
                top: (ry - 18).max(2),
                right: rx + rw.max(140),
                bottom: (ry - 18).max(2) + 18,
            };
            DrawTextW(dc, wide.as_ptr(), -1, &mut tr, DT_LEFT | DT_SINGLELINE);
        }
        SelectObject(dc, op);
        SelectObject(dc, ob);
        DeleteObject(pn as HGDIOBJ);
    }

    unsafe fn draw_guide_arrow(
        mem_dc: HDC,
        w: i32,
        h: i32,
        dx: f32,
        dy: f32,
        label: &str,
        pulse_step: u32,
    ) {
        let cx = w as f32 * 0.5;
        let cy = h as f32 * 0.5;
        let phase = (pulse_step as f32) / 20.0; // 0..1 sürekli ileri kayan animasyon
        let px = -dy;
        let py = dx;

        // 3 adet kayan yön işareti / nokta + ana ok başı
        let dot_br = CreateSolidBrush(rgb(75, 240, 125));
        let dot_pn = CreatePen(0, 1, rgb(15, 40, 20));
        let ob = SelectObject(mem_dc, dot_br as HGDIOBJ);
        let op = SelectObject(mem_dc, dot_pn as HGDIOBJ);
        for k in 0..3 {
            let r = 85.0 + ((k as f32 + phase) * 20.0);
            let x = (cx + dx * r).round() as i32;
            let y = (cy + dy * r).round() as i32;
            let sz = 4 + k;
            Ellipse(mem_dc, x - sz, y - sz, x + sz, y + sz);
        }

        // Ana yön oku üçgeni
        let tip_r = 155.0 + phase * 16.0;
        let base_r = tip_r - 22.0;
        let tip = POINT {
            x: (cx + dx * tip_r).round() as i32,
            y: (cy + dy * tip_r).round() as i32,
        };
        let left = POINT {
            x: (cx + dx * base_r + px * 13.0).round() as i32,
            y: (cy + dy * base_r + py * 13.0).round() as i32,
        };
        let right = POINT {
            x: (cx + dx * base_r - px * 13.0).round() as i32,
            y: (cy + dy * base_r - py * 13.0).round() as i32,
        };
        let pts = [tip, left, right];
        Polygon(mem_dc, pts.as_ptr(), 3);
        SelectObject(mem_dc, ob);
        SelectObject(mem_dc, op);
        DeleteObject(dot_br as HGDIOBJ);
        DeleteObject(dot_pn as HGDIOBJ);

        // Hedef etiketi + Pusula yönü
        let (_, arrow_ch, abbr) = crate::campaign::compass_bearing(dx, dy);
        let txt = format!("{arrow_ch} {abbr} · {label}");
        let wide: Vec<u16> = txt.encode_utf16().chain(std::iter::once(0)).collect();
        let font = CreateFontW(
            -15,
            0,
            0,
            0,
            700,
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
        );
        let old_f = if font.is_null() {
            std::ptr::null_mut()
        } else {
            SelectObject(mem_dc, font as HGDIOBJ)
        };
        SetBkMode(mem_dc, 1);
        let lx = (cx + dx * (tip_r + 22.0)).round() as i32 - 70;
        let ly = (cy + dy * (tip_r + 22.0)).round() as i32 - 10;
        SetTextColor(mem_dc, rgb(10, 12, 14));
        let mut sr = RECT { left: lx + 1, top: ly + 1, right: lx + 141, bottom: ly + 23 };
        DrawTextW(mem_dc, wide.as_ptr(), -1, &mut sr, DT_CENTER | DT_SINGLELINE);
        SetTextColor(mem_dc, rgb(110, 245, 150));
        let mut mr = RECT { left: lx, top: ly, right: lx + 140, bottom: ly + 22 };
        DrawTextW(mem_dc, wide.as_ptr(), -1, &mut mr, DT_CENTER | DT_SINGLELINE);
        if !font.is_null() {
            SelectObject(mem_dc, old_f);
            DeleteObject(font as HGDIOBJ);
        }
    }

    fn apply_border_and_premultiply(
        buf: &mut [u8],
        w: i32,
        h: i32,
        mode: Option<AlertMode>,
        pulse_step: u32,
    ) {
        let wave = ((10i32 - pulse_step as i32).abs() as f32) / 10.0;
        let base_alpha = 115.0 + 75.0 * wave;
        let (cr, cg, cb): (f32, f32, f32) = match mode {
            Some(AlertMode::Blue) => (30.0, 144.0, 255.0),
            Some(_) => (255.0, 25.0, 25.0), // Red ve Both kırmızı (Python ile aynı)
            None => (0.0, 0.0, 0.0),
        };
        let wu = w as usize;
        for y in 0..h as usize {
            for x in 0..wu {
                let i = (y * wu + x) * 4;
                let (b, g, r) = (buf[i], buf[i + 1], buf[i + 2]);
                if r > 0 || g > 0 || b > 0 {
                    buf[i + 3] = 255;
                    continue;
                }
                if mode.is_none() {
                    continue;
                }
                let d = x.min(y).min(wu - 1 - x).min(h as usize - 1 - y) as f32;
                if d < 90.0 {
                    let alpha = base_alpha * (90.0 - d) / 90.0;
                    let af = alpha / 255.0;
                    buf[i] = (cb * af) as u8; // BGRA
                    buf[i + 1] = (cg * af) as u8;
                    buf[i + 2] = (cr * af) as u8;
                    buf[i + 3] = alpha as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn native_window_start_stop() {
        let shared = crate::overlay::new_shared();
        let mut overlay = NativeOverlay::start(shared);
        // Pencere thread'i HWND'yi slot'a yazana kadar bekle
        let mut hwnd = 0isize;
        for _ in 0..100 {
            if let Ok(s) = overlay.hwnd_slot.lock() {
                hwnd = *s;
            }
            if hwnd != 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_ne!(hwnd, 0, "native overlay penceresi oluşturulamadı");
        overlay.stop();
        let after = overlay.hwnd_slot.lock().map(|s| *s).unwrap_or(-1);
        assert_eq!(after, 0, "pencere kapanmadı / thread bitmedi");
    }
}
