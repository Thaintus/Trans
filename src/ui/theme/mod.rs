use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::marker::PhantomData;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus as gdip;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetFocus, IsWindowEnabled, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN,
    VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::Shell::{
    DefSubclassProc, GetWindowSubclass, RemoveWindowSubclass, SetWindowSubclass, SUBCLASSPROC,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

mod buttons;
mod checkbox;
mod inputs;
mod list;
#[cfg(test)]
mod rendering_tests;
mod settings_title;
mod slider;

pub(crate) use buttons::{
    draw_button, draw_caption_button_icon, draw_window_action_icon, WindowActionIcon,
};
use checkbox::compact_checkbox_proc;
pub(crate) use checkbox::{checkbox_width, install_checkbox_theme};
pub(crate) use inputs::{
    draw_combo_item, install_combo_theme, install_dropdown_theme, install_hotkey_theme,
    install_input_theme, install_percent_input_theme, update_combo_metrics, update_input_metrics,
    wheel_scroll,
};
pub(crate) use list::{draw_header, draw_list, draw_scrollbar};
pub(crate) use settings_title::draw_settings_title;
pub(crate) use slider::{align_horizontal_trackbar, install_trackbar_theme};

const fn rgb(red: u32, green: u32, blue: u32) -> COLORREF {
    red | (green << 8) | (blue << 16)
}

pub const BACKGROUND: COLORREF = rgb(255, 255, 255);
pub const SURFACE: COLORREF = rgb(255, 255, 255);
pub const TEXT: COLORREF = rgb(36, 46, 63);
pub const MUTED: COLORREF = rgb(115, 127, 146);
pub const SETTINGS_LABEL: COLORREF = rgb(83, 100, 125);
pub const ACCENT: COLORREF = rgb(38, 108, 217);
pub const ACCENT_SOFT: COLORREF = rgb(233, 241, 255);
pub const BORDER: COLORREF = rgb(219, 226, 236);

pub const DISABLED_TEXT: COLORREF = rgb(166, 175, 190);
const HOVER: COLORREF = rgb(239, 244, 252);
const PRESSED: COLORREF = rgb(224, 234, 249);
const ACCENT_HOVER: COLORREF = rgb(30, 94, 198);
const ACCENT_PRESSED: COLORREF = rgb(24, 78, 170);
const PICKER_BORDER: COLORREF = rgb(189, 211, 245);
const PICKER_HOVER: COLORREF = rgb(219, 233, 255);
const TRACK: COLORREF = rgb(224, 231, 241);
const SUBTLE: COLORREF = rgb(248, 250, 253);
const BUTTON_HOVER_SUBCLASS: usize = 0x5452_5342;
const COMBO_THEME_SUBCLASS: usize = 0x5452_5343;
const COMBO_EDIT_THEME_SUBCLASS: usize = 0x5452_5345;
const INPUT_THEME_SUBCLASS: usize = 0x5452_5348;
const HOTKEY_TEXT_SUBCLASS: usize = 0x5452_534b;
const COMPACT_CHECKBOX_SUBCLASS: usize = 0x5452_5354;
const TRACKBAR_THEME_SUBCLASS: usize = 0x5452_5352;
const TRACKBAR_COMPACT: usize = 1;
const TRACKBAR_THUMB_HOT: usize = 2;
const TRACKBAR_THUMB_COLD: usize = 4;
const TBM_GETPOS: u32 = WM_USER;
const TRACKBAR_FIRST_CENTER: *const u16 = windows_sys::core::w!("Trans.Ui.Trackbar.FirstCenter");
const TRACKBAR_LAST_CENTER: *const u16 = windows_sys::core::w!("Trans.Ui.Trackbar.LastCenter");

thread_local! {
    static WINDOW_BADGES: RefCell<HashMap<usize, WindowBadges>> = RefCell::new(HashMap::new());
    static GDIPLUS_READY: Cell<bool> = const { Cell::new(false) };
    static BUTTON_FOCUS_CUES: Cell<bool> = const { Cell::new(true) };
    static TRACKBAR_PROBE: Cell<usize> = const { Cell::new(0) };
}

// 在窗口与消息循环外持有会话，避免在线程局部存储析构时关闭 GDI+
pub struct GdiPlusSession {
    token: usize,
    _thread: PhantomData<*mut ()>,
}

impl GdiPlusSession {
    pub fn new() -> Option<Self> {
        let input = gdip::GdiplusStartupInput {
            GdiplusVersion: 1,
            SuppressExternalCodecs: 1,
            ..Default::default()
        };
        let mut token = 0;
        let status = unsafe { gdip::GdiplusStartup(&mut token, &input, null_mut()) };
        if status != gdip::Ok || token == 0 {
            return None;
        }
        GDIPLUS_READY.with(|ready| ready.set(true));
        Some(Self {
            token,
            _thread: PhantomData,
        })
    }
}

impl Drop for GdiPlusSession {
    fn drop(&mut self) {
        GDIPLUS_READY.with(|ready| ready.set(false));
        unsafe { gdip::GdiplusShutdown(self.token) };
    }
}

struct GdiPlusGraphics(*mut gdip::GpGraphics);

impl GdiPlusGraphics {
    unsafe fn new(hdc: HDC) -> Option<Self> {
        if !GDIPLUS_READY.get() {
            return None;
        }
        let mut graphics = Self(null_mut());
        if gdip::GdipCreateFromHDC(hdc, &mut graphics.0) != gdip::Ok
            || graphics.0.is_null()
            || gdip::GdipSetPageUnit(graphics.0, gdip::UnitPixel) != gdip::Ok
            || gdip::GdipSetSmoothingMode(graphics.0, gdip::SmoothingModeAntiAlias8x8) != gdip::Ok
            || gdip::GdipSetPixelOffsetMode(graphics.0, gdip::PixelOffsetModeHighQuality)
                != gdip::Ok
        {
            return None;
        }
        Some(graphics)
    }
}

impl Drop for GdiPlusGraphics {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { gdip::GdipDeleteGraphics(self.0) };
        }
    }
}

struct GdiPlusPath(*mut gdip::GpPath);

impl GdiPlusPath {
    unsafe fn new() -> Option<Self> {
        let mut path = Self(null_mut());
        let status = gdip::GdipCreatePath(gdip::FillModeAlternate, &mut path.0);
        (status == gdip::Ok && !path.0.is_null()).then_some(path)
    }
}

impl Drop for GdiPlusPath {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { gdip::GdipDeletePath(self.0) };
        }
    }
}

struct GdiPlusPen(*mut gdip::GpPen);

impl GdiPlusPen {
    unsafe fn new(color: COLORREF, width: f32) -> Option<Self> {
        let mut pen = Self(null_mut());
        let status = gdip::GdipCreatePen1(argb(color), width, gdip::UnitPixel, &mut pen.0);
        (status == gdip::Ok && !pen.0.is_null()).then_some(pen)
    }
}

impl Drop for GdiPlusPen {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { gdip::GdipDeletePen(self.0) };
        }
    }
}

fn argb(color: COLORREF) -> u32 {
    0xff00_0000 | ((color & 0xff) << 16) | (color & 0xff00) | ((color >> 16) & 0xff)
}

struct GdiPlusBrush(*mut gdip::GpSolidFill);

impl GdiPlusBrush {
    unsafe fn new(color: COLORREF) -> Option<Self> {
        let mut brush = Self(null_mut());
        let status = gdip::GdipCreateSolidFill(argb(color), &mut brush.0);
        (status == gdip::Ok && !brush.0.is_null()).then_some(brush)
    }
}

impl Drop for GdiPlusBrush {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { gdip::GdipDeleteBrush(self.0.cast()) };
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct WindowBadges {
    pub hidden: bool,
    pub topmost: bool,
    pub container: Option<WindowActionIcon>,
}

impl WindowBadges {
    fn any(self) -> bool {
        self.hidden || self.topmost || self.container.is_some()
    }
}

pub fn set_window_badges(windows: impl IntoIterator<Item = (usize, WindowBadges)>) {
    WINDOW_BADGES.with_borrow_mut(|badges| {
        badges.clear();
        badges.extend(windows.into_iter().filter(|(_, value)| value.any()));
        if badges.is_empty() {
            badges.shrink_to_fit();
        }
    });
}

fn window_badges(window: usize) -> WindowBadges {
    WINDOW_BADGES.with(|badges| badges.borrow().get(&window).copied().unwrap_or_default())
}

#[derive(Clone, Copy)]
pub enum ButtonStyle {
    Picker,
    Refresh,
    NameVisibility,
    Info,
    Save,
    Topmost,
    MiniMode,
    MiniOrientation,
    Back,
    OpenWindow,
    Primary,
    Secondary,
    Icon,
}

pub struct PaintBuffer {
    dc: HDC,
    bitmap: HBITMAP,
    previous_bitmap: HGDIOBJ,
    rect: RECT,
}

impl PaintBuffer {
    pub unsafe fn new(target: HDC, rect: RECT) -> Option<Self> {
        let width = rect.right.checked_sub(rect.left)?;
        let height = rect.bottom.checked_sub(rect.top)?;
        if target.is_null() || width <= 0 || height <= 0 {
            return None;
        }
        let dc = CreateCompatibleDC(target);
        if dc.is_null() {
            return None;
        }
        let bitmap = CreateCompatibleBitmap(target, width, height);
        if bitmap.is_null() {
            DeleteDC(dc);
            return None;
        }
        let previous_bitmap = SelectObject(dc, bitmap);
        if previous_bitmap.is_null() {
            DeleteObject(bitmap);
            DeleteDC(dc);
            return None;
        }
        let buffer = Self {
            dc,
            bitmap,
            previous_bitmap,
            rect,
        };
        // 保留调用方的逻辑坐标，支持左上角不为零的绘制区域
        if SetWindowOrgEx(dc, rect.left, rect.top, null_mut()) == 0 {
            return None;
        }
        Some(buffer)
    }

    pub fn dc(&self) -> HDC {
        self.dc
    }

    pub unsafe fn present(&self, target: HDC) -> bool {
        BitBlt(
            target,
            self.rect.left,
            self.rect.top,
            self.rect.right - self.rect.left,
            self.rect.bottom - self.rect.top,
            self.dc,
            self.rect.left,
            self.rect.top,
            SRCCOPY,
        ) != 0
    }
}

impl Drop for PaintBuffer {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous_bitmap);
            DeleteDC(self.dc);
            DeleteObject(self.bitmap);
        }
    }
}

pub(crate) struct SavedDc {
    hdc: HDC,
    level: i32,
}

impl SavedDc {
    pub(crate) unsafe fn new(hdc: HDC) -> Option<Self> {
        let level = SaveDC(hdc);
        (level != 0).then(|| Self { hdc, level })
    }
}

impl Drop for SavedDc {
    fn drop(&mut self) {
        unsafe { RestoreDC(self.hdc, self.level) };
    }
}

pub(crate) fn pixels(dip: i32, dpi: u32) -> i32 {
    ((dip as i64 * dpi.max(96) as i64 + 48) / 96) as i32
}

unsafe fn fill(hdc: HDC, rect: &RECT, color: COLORREF) {
    SetDCBrushColor(hdc, color);
    FillRect(hdc, rect, GetStockObject(DC_BRUSH));
}

unsafe fn rounded(hdc: HDC, rect: &RECT, radius: i32, color: COLORREF) {
    draw_rounded_surface(hdc, rect, radius, color, None);
}

// 矩形使用客户区逻辑坐标，半径和边框宽度使用物理像素
pub unsafe fn draw_rounded_surface(
    dc: HDC,
    rect: &RECT,
    radius: i32,
    color: COLORREF,
    border: Option<(COLORREF, i32)>,
) -> bool {
    if dc.is_null() || rect.right <= rect.left || rect.bottom <= rect.top {
        return false;
    }
    draw_surfaces(
        dc,
        [RoundedSurface {
            rect: *rect,
            radius,
            color,
            border,
        }],
    )
}

#[derive(Clone, Copy, Default)]
struct RoundedSurface {
    rect: RECT,
    radius: i32,
    color: COLORREF,
    border: Option<(COLORREF, i32)>,
}

impl RoundedSurface {
    fn visible(&self) -> bool {
        self.rect.right > self.rect.left && self.rect.bottom > self.rect.top
    }
}

// 按原顺序绘制一帧中的各层，空矩形表示此层不显示
unsafe fn draw_surfaces<const N: usize>(dc: HDC, mut layers: [RoundedSurface; N]) -> bool {
    for layer in &mut layers {
        let rect = layer.rect;
        let side = rect
            .right
            .saturating_sub(rect.left)
            .min(rect.bottom.saturating_sub(rect.top))
            .max(0);
        layer.radius = layer.radius.clamp(0, side / 2 + side % 2);
        layer.border = layer
            .border
            .filter(|(_, width)| *width > 0)
            .map(|(color, width)| (color, width.min(side)));
    }
    if GDIPLUS_READY.get() && draw_surfaces_antialiased(dc, layers) {
        return true;
    }
    let Some(_saved) = SavedDc::new(dc) else {
        return false;
    };
    layers
        .into_iter()
        .filter(RoundedSurface::visible)
        .all(|layer| {
            let RoundedSurface {
                rect,
                radius,
                color,
                border,
            } = layer;
            if let Some((border_color, width)) = border {
                if !rounded_gdi(dc, &rect, radius, border_color) {
                    return false;
                }
                let inner = inset(rect, width);
                if inner.right > inner.left && inner.bottom > inner.top {
                    return rounded_gdi(dc, &inner, (radius - width).max(0), color);
                }
                true
            } else {
                rounded_gdi(dc, &rect, radius, color)
            }
        })
}

unsafe fn draw_surfaces_antialiased<const N: usize>(
    dc: HDC,
    mut layers: [RoundedSurface; N],
) -> bool {
    // 先换算全部逻辑坐标，再将绘制原点归零，支持非零原点的局部重绘
    for layer in layers.iter_mut().filter(|layer| layer.visible()) {
        // RECT 的左上和右下角在内存中为两个连续的 POINT
        if LPtoDP(dc, (&mut layer.rect as *mut RECT).cast(), 2) == 0 || !layer.visible() {
            return false;
        }
    }
    let Some(_saved) = SavedDc::new(dc) else {
        return false;
    };
    if SetWindowOrgEx(dc, 0, 0, null_mut()) == 0 || SetViewportOrgEx(dc, 0, 0, null_mut()) == 0 {
        return false;
    }
    let Some(graphics) = GdiPlusGraphics::new(dc) else {
        return false;
    };
    let Some(path) = GdiPlusPath::new() else {
        return false;
    };
    for (index, layer) in layers
        .into_iter()
        .filter(RoundedSurface::visible)
        .enumerate()
    {
        if (index != 0 && gdip::GdipResetPath(path.0) != gdip::Ok)
            || !draw_surface_layer(&graphics, &path, layer)
        {
            return false;
        }
    }
    gdip::GdipFlush(graphics.0, gdip::FlushIntentionSync) == gdip::Ok
}

unsafe fn draw_surface_layer(
    graphics: &GdiPlusGraphics,
    path: &GdiPlusPath,
    layer: RoundedSurface,
) -> bool {
    let RoundedSurface {
        rect,
        radius,
        color,
        border,
    } = layer;
    let short_side = (rect.right - rect.left).min(rect.bottom - rect.top) as f32;
    let (color, border) = match border {
        Some((border_color, width)) if width as f32 >= short_side => (border_color, None),
        _ => (color, border),
    };
    let stroke = border.map_or(0.0, |(_, width)| width as f32);
    let half_stroke = stroke / 2.0;
    // 路径按半笔宽内缩，让笔画外边缘落在整数像素边界
    let left = rect.left as f32 + half_stroke;
    let top = rect.top as f32 + half_stroke;
    let right = rect.right as f32 - half_stroke;
    let bottom = rect.bottom as f32 - half_stroke;
    let diameter = (2.0 * radius as f32 - stroke)
        .max(0.0)
        .min(right - left)
        .min(bottom - top);
    let Some(brush) = GdiPlusBrush::new(color) else {
        return false;
    };
    let pen = match border {
        Some((color, _)) => match GdiPlusPen::new(color, stroke) {
            Some(pen) => Some(pen),
            None => return false,
        },
        None => None,
    };
    if !rounded_path(path, left, top, right, bottom, diameter)
        || gdip::GdipFillPath(graphics.0, brush.0.cast(), path.0) != gdip::Ok
    {
        return false;
    }
    if let Some(pen) = pen {
        if gdip::GdipDrawPath(graphics.0, pen.0, path.0) != gdip::Ok {
            return false;
        }
    }
    true
}

unsafe fn rounded_gdi(hdc: HDC, rect: &RECT, radius: i32, color: COLORREF) -> bool {
    if rect.right <= rect.left || rect.bottom <= rect.top {
        return false;
    }
    SetDCBrushColor(hdc, color);
    SelectObject(hdc, GetStockObject(DC_BRUSH));
    SelectObject(hdc, GetStockObject(NULL_PEN));
    if radius <= 0 {
        return FillRect(hdc, rect, GetStockObject(DC_BRUSH)) != 0;
    }
    RoundRect(
        hdc,
        rect.left,
        rect.top,
        rect.right,
        rect.bottom,
        radius * 2,
        radius * 2,
    ) != 0
}

fn inset(rect: RECT, amount: i32) -> RECT {
    RECT {
        left: rect.left + amount,
        top: rect.top + amount,
        right: rect.right - amount,
        bottom: rect.bottom - amount,
    }
}

unsafe fn font_for(hdc: HDC, hwnd: HWND) {
    let font = SendMessageW(hwnd, WM_GETFONT, 0, 0) as HFONT;
    if !font.is_null() {
        SelectObject(hdc, font);
    }
}

// 只调整自绘按钮和复选框的焦点提示，保留实际焦点及系统的键盘提示设置
pub unsafe fn update_button_focus_cues(root: HWND, msg: &MSG) {
    let show = match (msg.message, msg.wParam as u16) {
        (
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_NCLBUTTONDOWN
            | WM_POINTERDOWN,
            _,
        ) => false,
        (
            WM_KEYDOWN,
            VK_TAB | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_SPACE | VK_RETURN | VK_ESCAPE,
        ) => true,
        _ => return,
    };
    if BUTTON_FOCUS_CUES.get() == show || (msg.hwnd != root && IsChild(root, msg.hwnd) == 0) {
        return;
    }
    BUTTON_FOCUS_CUES.set(show);

    // 再次点击已聚焦按钮或原地按空格时，系统不会重新发送焦点消息
    let focus = GetFocus();
    if focus.is_null() {
        return;
    }
    if button_hover_state(focus).is_some()
        || subclass_data(
            focus,
            Some(compact_checkbox_proc),
            COMPACT_CHECKBOX_SUBCLASS,
        )
        .is_some()
    {
        InvalidateRect(focus, null(), 0);
    }
}

unsafe fn subclass_data(hwnd: HWND, proc: SUBCLASSPROC, id: usize) -> Option<usize> {
    let mut data = 0;
    (GetWindowSubclass(hwnd, proc, id, &mut data) != 0).then_some(data)
}

unsafe fn button_hover_state(hwnd: HWND) -> Option<bool> {
    subclass_data(hwnd, Some(button_hover_proc), BUTTON_HOVER_SUBCLASS).map(|data| data != 0)
}

pub unsafe fn install_button_hover(hwnd: HWND) -> bool {
    SetWindowSubclass(hwnd, Some(button_hover_proc), BUTTON_HOVER_SUBCLASS, 0) != 0
}

unsafe extern "system" fn button_hover_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass: usize,
    data: usize,
) -> LRESULT {
    match message {
        WM_ERASEBKGND
            if GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & BS_TYPEMASK as u32
                == BS_OWNERDRAW as u32 =>
        {
            // 自绘按钮会完整填充矩形，避免默认擦底先显示灰块
            return 1;
        }
        WM_MOUSEMOVE if data == 0 && track_mouse_leave(hwnd) => {
            SetWindowSubclass(hwnd, Some(button_hover_proc), subclass, 1);
            InvalidateRect(hwnd, null(), 0);
        }
        WM_MOUSELEAVE => {
            SetWindowSubclass(hwnd, Some(button_hover_proc), subclass, 0);
            InvalidateRect(hwnd, null(), 0);
        }
        WM_NCDESTROY => {
            RemoveWindowSubclass(hwnd, Some(button_hover_proc), subclass);
        }
        _ => {}
    }
    let result = DefSubclassProc(hwnd, message, wparam, lparam);
    if matches!(
        message,
        WM_ENABLE | WM_SETFOCUS | WM_KILLFOCUS | WM_UPDATEUISTATE
    ) {
        InvalidateRect(hwnd, null(), 0);
    }
    result
}

unsafe fn track_mouse_leave(hwnd: HWND) -> bool {
    let mut tracking = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    TrackMouseEvent(&mut tracking) != 0
}

unsafe fn rounded_path(
    path: &GdiPlusPath,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    diameter: f32,
) -> bool {
    let width = right - left;
    let height = bottom - top;
    if ![left, top, right, bottom, diameter, width, height]
        .into_iter()
        .all(f32::is_finite)
        || width <= 0.0
        || height <= 0.0
    {
        return false;
    }
    let diameter = diameter.max(0.0).min(width).min(height);
    if diameter == 0.0 {
        return gdip::GdipAddPathRectangle(path.0, left, top, width, height) == gdip::Ok;
    }
    gdip::GdipAddPathArc(path.0, left, top, diameter, diameter, 180.0, 90.0) == gdip::Ok
        && gdip::GdipAddPathArc(
            path.0,
            right - diameter,
            top,
            diameter,
            diameter,
            270.0,
            90.0,
        ) == gdip::Ok
        && gdip::GdipAddPathArc(
            path.0,
            right - diameter,
            bottom - diameter,
            diameter,
            diameter,
            0.0,
            90.0,
        ) == gdip::Ok
        && gdip::GdipAddPathArc(
            path.0,
            left,
            bottom - diameter,
            diameter,
            diameter,
            90.0,
            90.0,
        ) == gdip::Ok
        && gdip::GdipClosePathFigure(path.0) == gdip::Ok
}
