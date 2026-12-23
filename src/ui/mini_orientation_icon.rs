use std::cell::RefCell;
use std::mem::size_of;

use windows_sys::Win32::Foundation::{COLORREF, RECT};
use windows_sys::Win32::Graphics::Gdi::*;

// 以 18 单位画板绘制后方竖窗和前方横窗，线宽 1.5，中心线圆角半径 1.4
fn inside_stroke(x: f32, y: f32) -> bool {
    let outline = |left: f32, top: f32, right: f32, bottom: f32| {
        let dx = (left + 1.4 - x).max(x - (right - 1.4)).max(0.0);
        let dy = (top + 1.4 - y).max(y - (bottom - 1.4)).max(0.0);
        (0.65 * 0.65..=2.15 * 2.15).contains(&(dx * dx + dy * dy))
    };
    let cap = |cx: f32, cy: f32| (x - cx) * (x - cx) + (y - cy) * (y - cy) <= 0.75 * 0.75;
    outline(5.7, 8.8, 16.5, 16.2)
        || ((x <= 4.7 || y <= 6.2) && outline(2.2, 1.8, 9.5, 13.6))
        || cap(4.7, 13.6)
        || cap(9.5, 6.2)
}

const SAMPLES: u32 = 8;
const AREA: u32 = SAMPLES * SAMPLES;

fn rasterize(side: i32, ink: COLORREF, face: COLORREF) -> Vec<u32> {
    // 先按覆盖率合成按钮当前配色，再以自顶向下的 BGR 像素直接输出
    let palette: [u32; AREA as usize + 1] = std::array::from_fn(|i| {
        let a = i as u32;
        let channel = |shift: u32| {
            (((ink >> shift) & 255) * a + ((face >> shift) & 255) * (AREA - a) + AREA / 2) / AREA
        };
        (channel(0) << 16) | (channel(8) << 8) | channel(16)
    });
    let step = 18.0 / (side as f32 * SAMPLES as f32);
    let mut bitmap = Vec::with_capacity((side * side) as usize);
    for y in 0..side as u32 {
        for x in 0..side as u32 {
            let mut hits = 0;
            for sy in 0..SAMPLES {
                let v = ((y * SAMPLES + sy) as f32 + 0.5) * step;
                for sx in 0..SAMPLES {
                    let u = ((x * SAMPLES + sx) as f32 + 0.5) * step;
                    hits += usize::from(inside_stroke(u, v));
                }
            }
            bitmap.push(palette[hits]);
        }
    }
    bitmap
}

pub(crate) unsafe fn draw(dc: HDC, rect: RECT, dpi: u32, ink: COLORREF, face: COLORREF) {
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    let side = crate::ui::theme::pixels(16, dpi).min(width).min(height);
    if side <= 0 {
        return;
    }
    // 每个 UI 线程只保留最近一张图，尺寸与配色不变时直接复用
    type CachedBitmap = ((i32, COLORREF, COLORREF), Vec<u32>);
    thread_local! { static LAST: RefCell<CachedBitmap> = const { RefCell::new(((0, 0, 0), Vec::new())) }; }
    LAST.with_borrow_mut(|(key, bitmap)| {
        if *key != (side, ink, face) {
            *bitmap = rasterize(side, ink, face);
            *key = (side, ink, face);
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: side,
                biHeight: -side,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        SetDIBitsToDevice(
            dc,
            rect.left + (width - side) / 2,
            rect.top + (height - side) / 2,
            side as u32,
            side as u32,
            0,
            0,
            0,
            side as u32,
            bitmap.as_ptr().cast(),
            &info,
            DIB_RGB_COLORS,
        );
    });
}
