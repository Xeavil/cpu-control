use std::ffi::c_void;
use std::mem::size_of;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, CreateCompatibleDC,
    CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DT_CENTER, DT_NOCLIP, DT_SINGLELINE, DeleteDC,
    DeleteObject, DIB_RGB_COLORS, DRAW_TEXT_FORMAT, DrawTextW, GdiFlush, HBITMAP, HDC, HFONT,
    HGDIOBJ, OUT_DEFAULT_PRECIS, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};

const TEXT_WEIGHT: i32 = 400;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

#[derive(Clone, Copy)]
struct Ink {
    top: i32,
    left: i32,
    h: i32,
    w: i32,
}

unsafe fn make_font(em: i32, weight: i32) -> HFONT {
    let face = wide("Segoe UI");
    unsafe {
        CreateFontW(
            -em,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            0,
            PCWSTR(face.as_ptr()),
        )
    }
}

unsafe fn scan_ink(bits: *const c_void, size: i32) -> Option<Ink> {
    let s = size as usize;
    let data = unsafe { std::slice::from_raw_parts(bits as *const u8, s * s * 4) };
    let mut min_x = s;
    let mut max_x = 0usize;
    let mut min_y = s;
    let mut max_y = 0usize;
    let mut any = false;
    for y in 0..s {
        for x in 0..s {
            let i = (y * s + x) * 4;
            let a = data[i].max(data[i + 1]).max(data[i + 2]);
            if a > 8 {
                any = true;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    if any {
        Some(Ink {
            top: min_y as i32,
            left: min_x as i32,
            h: (max_y - min_y + 1) as i32,
            w: (max_x - min_x + 1) as i32,
        })
    } else {
        None
    }
}

unsafe fn measure_line(
    hdc: HDC,
    bits: *mut c_void,
    size: i32,
    text: &str,
    pixel_count: usize,
) -> Option<Ink> {
    unsafe {
        std::ptr::write_bytes(bits as *mut u8, 0, pixel_count * 4);
        let mut buf = wide(text);
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: size,
            bottom: size,
        };
        let format = DRAW_TEXT_FORMAT(DT_CENTER.0 | DT_SINGLELINE.0 | DT_NOCLIP.0);
        DrawTextW(hdc, &mut buf, &mut rc, format);
        let _ = GdiFlush();
        scan_ink(bits, size)
    }
}

unsafe fn draw_ink(
    hdc: HDC,
    size: i32,
    text: &str,
    ink: Ink,
    target_y: i32,
) {
    let mut buf = wide(text);
    let delta_x = (size - ink.w) / 2 - ink.left;
    let rect_top = target_y - ink.top;
    let mut rc = RECT {
        left: delta_x,
        top: rect_top,
        right: delta_x + size,
        bottom: rect_top + size,
    };
    let format = DRAW_TEXT_FORMAT(DT_CENTER.0 | DT_SINGLELINE.0 | DT_NOCLIP.0);
    unsafe {
        DrawTextW(hdc, &mut buf, &mut rc, format);
    }
}

fn render_gdi(
    size: u32,
    top: &str,
    bottom: &str,
    dark_text: bool,
    weight: i32,
) -> Option<Vec<u8>> {
    let size_i = size as i32;
    let pixel_count = (size as usize) * (size as usize);
    unsafe {
        let hdc: HDC = CreateCompatibleDC(None);
        if hdc.is_invalid() {
            return None;
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size_i,
                biHeight: -size_i,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let hbmp: HBITMAP = match CreateDIBSection(
            Some(hdc),
            &bmi,
            DIB_RGB_COLORS,
            &mut bits,
            None,
            0,
        ) {
            Ok(b) => b,
            Err(_) => {
                let _ = DeleteDC(hdc);
                return None;
            }
        };
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(hbmp.0));
            let _ = DeleteDC(hdc);
            return None;
        }
        std::ptr::write_bytes(bits as *mut u8, 0, pixel_count * 4);
        let old_bmp = SelectObject(hdc, HGDIOBJ(hbmp.0));
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, COLORREF(0x00FF_FFFF));

        let mut chosen: Option<(i32, Ink, Ink)> = None;
        for em in (6..=size_i).rev() {
            let hfont = make_font(em, weight);
            if hfont.0.is_null() {
                continue;
            }
            let old_font = SelectObject(hdc, HGDIOBJ(hfont.0));
            let m1 = measure_line(hdc, bits, size_i, top, pixel_count);
            let m2 = measure_line(hdc, bits, size_i, bottom, pixel_count);
            let _ = SelectObject(hdc, old_font);
            let _ = DeleteObject(HGDIOBJ(hfont.0));
            if let (Some(a), Some(b)) = (m1, m2) {
                let max_w = a.w.max(b.w);
                let total_h = a.h + b.h;
                if max_w <= size_i - 1 && total_h + 1 <= size_i {
                    chosen = Some((em, a, b));
                    break;
                }
            }
        }

        let (em, ink_top, ink_bottom) = match chosen {
            Some(v) => v,
            None => {
                let em = 6;
                let hfont = make_font(em, weight);
                if hfont.0.is_null() {
                    let _ = SelectObject(hdc, old_bmp);
                    let _ = DeleteObject(HGDIOBJ(hbmp.0));
                    let _ = DeleteDC(hdc);
                    return None;
                }
                let old_font = SelectObject(hdc, HGDIOBJ(hfont.0));
                let m1 = measure_line(hdc, bits, size_i, top, pixel_count);
                let m2 = measure_line(hdc, bits, size_i, bottom, pixel_count);
                let _ = SelectObject(hdc, old_font);
                let _ = DeleteObject(HGDIOBJ(hfont.0));
                match (m1, m2) {
                    (Some(a), Some(b)) => (em, a, b),
                    _ => {
                        let _ = SelectObject(hdc, old_bmp);
                        let _ = DeleteObject(HGDIOBJ(hbmp.0));
                        let _ = DeleteDC(hdc);
                        return None;
                    }
                }
            }
        };

        let hfont = make_font(em, weight);
        if hfont.0.is_null() {
            let _ = SelectObject(hdc, old_bmp);
            let _ = DeleteObject(HGDIOBJ(hbmp.0));
            let _ = DeleteDC(hdc);
            return None;
        }
        let old_font = SelectObject(hdc, HGDIOBJ(hfont.0));

        std::ptr::write_bytes(bits as *mut u8, 0, pixel_count * 4);
        let remaining = (size_i - (ink_top.h + ink_bottom.h)).max(0);
        let gap = (remaining / 2).min(2);
        let margin = ((remaining - gap) / 2).max(0);
        let target_top = margin;
        let target_bottom = margin + ink_top.h + gap;
        draw_ink(hdc, size_i, top, ink_top, target_top);
        draw_ink(hdc, size_i, bottom, ink_bottom, target_bottom);
        let _ = GdiFlush();

        let src = std::slice::from_raw_parts(bits as *const u8, pixel_count * 4);
        let mut rgba = vec![0u8; pixel_count * 4];
        for i in 0..pixel_count {
            let b = src[i * 4];
            let g = src[i * 4 + 1];
            let r = src[i * 4 + 2];
            let a = r.max(g).max(b);
            if a == 0 {
                continue;
            }
            let dst = i * 4;
            if !dark_text {
                rgba[dst] = 255;
                rgba[dst + 1] = 255;
                rgba[dst + 2] = 255;
            }
            rgba[dst + 3] = a;
        }

        let _ = SelectObject(hdc, old_font);
        let _ = DeleteObject(HGDIOBJ(hfont.0));
        let _ = SelectObject(hdc, old_bmp);
        let _ = DeleteObject(HGDIOBJ(hbmp.0));
        let _ = DeleteDC(hdc);

        Some(rgba)
    }
}

pub fn render_tray_icon(
    size: u32,
    top: &str,
    bottom: &str,
    dark_text: bool,
) -> (Vec<u8>, u32, u32) {
    let size = size.max(16);
    let rgba = render_gdi(size, top, bottom, dark_text, TEXT_WEIGHT)
        .unwrap_or_else(|| vec![0u8; (size as usize) * (size as usize) * 4]);
    (rgba, size, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_icon_sizes() {
        for size in [16u32, 20, 24, 32] {
            let (rgba, w, h) = render_tray_icon(size, "66", "96", true);
            assert_eq!(w, size);
            assert_eq!(h, size);
            assert_eq!(rgba.len(), (size * size * 4) as usize);
            assert!(rgba.iter().any(|&c| c != 0), "icon {size}px rendered empty");
            let opaque = rgba.chunks(4).filter(|p| p[3] > 0).count();
            assert!(opaque > 10, "icon {size}px has too few opaque pixels");
            assert!(rgba.chunks(4).all(|p| p[3] == 0 || p[0] <= p[3]));
        }
    }

    #[test]
    fn render_icon_placeholder() {
        let (rgba, _, _) = render_tray_icon(16, "--", "--", true);
        assert_eq!(rgba.len(), 16 * 16 * 4);
    }

    #[test]
    fn render_icon_three_digits() {
        for size in [16u32, 20, 24, 32] {
            let (rgba, _, _) = render_tray_icon(size, "100", "100", true);
            assert!(rgba.iter().any(|&c| c != 0), "icon {size}px 100 rendered empty");
        }
    }
}
