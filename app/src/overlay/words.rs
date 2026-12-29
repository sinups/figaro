//! A few words in a pill, drawn with the system's own font: what is said at the pointer on Windows.

use windows_sys::Win32::Foundation::SIZE;
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, GdiFlush, GetTextExtentPoint32W, SelectObject, SetBkMode, SetTextColor, TextOutW, ANTIALIASED_QUALITY,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DIB_RGB_COLORS, FW_SEMIBOLD, OUT_DEFAULT_PRECIS, TRANSPARENT,
};

/// So many characters at most: the rest is in the window of the program.
const MOST: usize = 48;

/// How much of `text` covers each pixel, white on black, with `pad` pixels free around it.
fn letters(text: &str, scale: f32, pad: (usize, usize)) -> Option<(usize, usize, Vec<u8>)> {
    let text: Vec<u16> = text.encode_utf16().collect();
    let face: Vec<u16> = "Segoe UI".encode_utf16().chain([0]).collect();
    // SAFETY: the strings live through the calls; the section is w×h at 32 bits, so `bits` points at
    // the w*h*4 bytes read; every GDI object made here is released before the block ends.
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let font = CreateFontW(-(13.0 * scale).round() as i32, 0, 0, 0, FW_SEMIBOLD as i32, 0, 0, 0, DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32, ANTIALIASED_QUALITY as u32, 0, face.as_ptr());
        let old_font = SelectObject(dc, font);
        let mut size = SIZE { cx: 0, cy: 0 };
        GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut size);
        let (w, h) = (size.cx.max(1) as usize + 2 * pad.0, size.cy.max(1) as usize + 2 * pad.1);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: -(h as i32), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        let out = (!bmp.is_null() && !bits.is_null()).then(|| {
            let old = SelectObject(dc, bmp);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0x00FF_FFFF);
            TextOutW(dc, pad.0 as i32, pad.1 as i32, text.as_ptr(), text.len() as i32);
            GdiFlush();
            let cover = std::slice::from_raw_parts(bits as *const u8, w * h * 4).chunks_exact(4).map(|p| p[1]).collect();
            SelectObject(dc, old);
            (w, h, cover)
        });
        if !bmp.is_null() {
            DeleteObject(bmp);
        }
        SelectObject(dc, old_font);
        DeleteObject(font);
        DeleteDC(dc);
        out
    }
}

/// The pill, premultiplied RGBA: dark with a dot of the look's colour, or light, as the octopus
/// speaks, without one.
pub fn pill(text: &str, dot: Option<u32>, scale: f32) -> Option<(usize, usize, Vec<u8>)> {
    let text = if text.chars().count() > MOST { text.chars().take(MOST - 1).chain(['…']).collect() } else { text.to_string() };
    let px = |v: f32| (v * scale).round();
    let side = if dot.is_some() { 24.0 } else { 13.0 };
    let (w, h, cover) = letters(&text, scale, (px(side) as usize, px(5.0) as usize))?;
    // the dot is on the left only
    let less = if dot.is_some() { px(12.0) as usize } else { 0 };
    let (full, w) = (w, w - less);
    let (paper, ink, edge) = if dot.is_some() { ([28.0, 28.0, 30.0], [255.0; 3], [255.0; 3]) } else { ([255.0; 3], [18.0; 3], [0.0; 3]) };
    let mut out = Vec::with_capacity(w * h * 4);
    let r = h as f32 / 2.0;
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let far = (fx - fx.clamp(r, w as f32 - r)).hypot(fy - r);
            let inside = (r - far + 0.5).clamp(0.0, 1.0);
            let rim = (1.5 - (r - far)).clamp(0.0, 1.0) * 0.14;
            let t = f32::from(cover[y * full + x]) / 255.0;
            let mut c: [f32; 3] = std::array::from_fn(|k| {
                let base = paper[k] * (1.0 - rim) + edge[k] * rim;
                base * (1.0 - t) + ink[k] * t
            });
            if let Some(dot) = dot {
                let d = (px(3.5) - (fx - px(13.0)).hypot(fy - r) + 0.5).clamp(0.0, 1.0);
                let [_, red, green, blue] = dot.to_be_bytes();
                c = std::array::from_fn(|k| c[k] * (1.0 - d) + f32::from([red, green, blue][k]) * d);
            }
            let a = inside * 0.95;
            out.extend(c.map(|v| (v * a) as u8));
            out.push((255.0 * a) as u8);
        }
    }
    Some((w, h, out))
}
