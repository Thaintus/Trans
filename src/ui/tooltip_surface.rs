use std::f32::consts::FRAC_1_SQRT_2;
use std::mem::size_of;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

use crate::ui::theme::{pixels, SavedDc, TEXT};

pub const SHADOW: i32 = 6;
pub const TAIL: i32 = 6;
pub const PAD_X: i32 = 10;
pub const PAD_Y: i32 = 5;

struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.dc);
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
        }
    }
}

// 轮廓内为负，外为正，按像素覆盖率生成预乘透明度的 BGRA
fn shade(distance: f32, stroke: f32, shadow: f32, opacity: f32) -> u32 {
    if distance <= -stroke - 0.5 {
        return 0xfffa_fcff;
    }
    let outer = (0.5 - distance).clamp(0.0, 1.0);
    let fill = (0.5 - distance - stroke).clamp(0.0, 1.0);
    let line = outer - fill;
    let fade = (1.0 - distance.max(0.0) / shadow).max(0.0);
    let alpha = outer + (1.0 - outer) * opacity * fade * fade;
    let channel = |bg: f32, edge: f32| (bg * fill + edge * line + 0.5) as u32;
    (((255.0 * alpha + 0.5) as u32) << 24)
        | (channel(250.0, 177.0) << 16)
        | (channel(252.0, 191.0) << 8)
        | channel(255.0, 208.0)
}

fn background(image: &mut [u32], width: usize, body: RECT, dpi: u32, point_left: bool) {
    let radius = pixels(5, dpi);
    let stroke = dpi.max(96) as f32 / 96.0;
    let shadow = pixels(SHADOW, dpi) as f32;
    let tail = pixels(TAIL, dpi) as f32;
    let half = (body.bottom - body.top) as f32 * 0.5;
    let start = (body.left + radius) as usize;
    let end = (body.right - radius) as usize;
    let radius = radius as f32;
    for (row, line) in image.chunks_exact_mut(width).enumerate() {
        let y = row as f32 + 0.5 - body.top as f32 - half;
        let opacity = 0.15 + 0.05 * (y / half).clamp(-1.0, 1.0);
        let vertical = y.abs() - half;
        // 中段同一行颜色相同，只在左右两端计算圆角和箭头
        line[start..end].fill(shade(vertical, stroke, shadow, opacity));
        for column in (0..start).chain(end..width) {
            let x = column as f32 + 0.5;
            let left = x - body.left as f32;
            let right = body.right as f32 - x;
            let dx = radius - left.min(right);
            let dy = radius + vertical;
            let corner = if dx > 0.0 && dy > 0.0 {
                (dx * dx + dy * dy).sqrt()
            } else {
                dx.max(dy)
            } - radius;
            // 将三角底边延伸到正文内部再合并轮廓，交界处不画竖线
            let inward = if point_left { left } else { right };
            let arrow =
                ((y.abs() - inward - tail) * FRAC_1_SQRT_2).max(inward - 2.0 * stroke - 1.0);
            line[column] = shade(corner.min(arrow), stroke, shadow, opacity);
        }
    }
}

pub unsafe fn render(
    hwnd: HWND,
    screen: RECT,
    dpi: u32,
    font: HFONT,
    text: &[u16],
    flags: u32,
    point_left: bool,
) -> bool {
    let width = screen.right.saturating_sub(screen.left);
    let height = screen.bottom.saturating_sub(screen.top);
    let px = |dip| pixels(dip, dpi);
    let shadow = px(SHADOW);
    let tail = px(TAIL);
    if width <= 2 * (shadow + px(PAD_X)) + tail
        || height <= 2 * (shadow + px(PAD_Y))
        || width as i64 * height as i64 > i64::from(i32::MAX / 4)
        || text.is_empty()
        || text.len() > i32::MAX as usize
    {
        return false;
    }
    let body = RECT {
        left: shadow + if point_left { tail } else { 0 },
        top: shadow,
        right: width - shadow - if point_left { 0 } else { tail },
        bottom: height - shadow,
    };
    let mut label = RECT {
        left: body.left + px(PAD_X),
        top: body.top + px(PAD_Y),
        right: body.right - px(PAD_X),
        bottom: body.bottom - px(PAD_Y),
    };

    let dc = CreateCompatibleDC(null_mut());
    if dc.is_null() {
        return false;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = null_mut();
    let surface = Surface {
        dc,
        bitmap: CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0),
    };
    let Some(_saved) = SavedDc::new(dc) else {
        return false;
    };
    if surface.bitmap.is_null()
        || bits.is_null()
        || SelectObject(dc, surface.bitmap).is_null()
        || (!font.is_null() && SelectObject(dc, font).is_null())
    {
        return false;
    }
    let count = (width * height) as usize;
    let image = std::slice::from_raw_parts_mut(bits.cast::<u32>(), count);
    background(image, width as usize, body, dpi, point_left);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, TEXT);
    let drawn = DrawTextW(
        dc,
        text.as_ptr(),
        text.len() as i32,
        &mut label,
        flags & !(DT_MODIFYSTRING | DT_CALCRECT),
    );
    if GdiFlush() == 0 || drawn == 0 {
        return false;
    }
    // GDI 写字时可能清零高字节，恢复文字区域的不透明度并保留边缘透明度
    let image = std::slice::from_raw_parts_mut(bits.cast::<u32>(), count);
    for row in label.top..label.bottom {
        let offset = row * width;
        for pixel in &mut image[(offset + label.left) as usize..(offset + label.right) as usize] {
            *pixel |= 0xff00_0000;
        }
    }
    let target = POINT {
        x: screen.left,
        y: screen.top,
    };
    let size = SIZE {
        cx: width,
        cy: height,
    };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    UpdateLayeredWindow(
        hwnd,
        null_mut(),
        &target,
        &size,
        dc,
        &POINT::default(),
        0,
        &blend,
        ULW_ALPHA,
    ) != 0
}
