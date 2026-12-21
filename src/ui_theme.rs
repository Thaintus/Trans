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

mod settings_title;
pub(crate) use settings_title::draw_settings_title;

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
        let mut graphics = Self(null_mut());
        let status = gdip::GdipCreateFromHDC(hdc, &mut graphics.0);
        (status == gdip::Ok && !graphics.0.is_null()).then_some(graphics)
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
        let argb = 0xff00_0000 | ((color & 0xff) << 16) | (color & 0xff00) | ((color >> 16) & 0xff);
        let mut pen = Self(null_mut());
        let status = gdip::GdipCreatePen1(argb, width, gdip::UnitPixel, &mut pen.0);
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

struct GdiPlusBrush(*mut gdip::GpSolidFill);

impl GdiPlusBrush {
    unsafe fn new(color: COLORREF) -> Option<Self> {
        let argb = 0xff00_0000 | ((color & 0xff) << 16) | (color & 0xff00) | ((color >> 16) & 0xff);
        let mut brush = Self(null_mut());
        let status = gdip::GdipCreateSolidFill(argb, &mut brush.0);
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
    pub container: bool,
}

impl WindowBadges {
    fn any(self) -> bool {
        self.hidden || self.topmost || self.container
    }
}

pub fn set_window_badges(windows: impl IntoIterator<Item = (usize, WindowBadges)>) {
    let windows = windows
        .into_iter()
        .filter(|(_, badges)| badges.any())
        .collect();
    WINDOW_BADGES.with(|badges| *badges.borrow_mut() = windows);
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
    let short_side = (rect.right - rect.left).min(rect.bottom - rect.top);
    let radius = radius.max(0).min((short_side + 1) / 2);
    let border = border
        .filter(|(_, width)| *width > 0)
        .map(|(color, width)| (color, width.min(short_side)));
    if rounded_surface_antialiased(dc, rect, radius, color, border) {
        return true;
    }
    // GDI+ 不可用时保留原生绘制，不重复尝试已经失败的抗锯齿路径
    let Some(_saved) = SavedDc::new(dc) else {
        return false;
    };
    if let Some((border_color, width)) = border {
        if !rounded_gdi(dc, rect, radius, border_color) {
            return false;
        }
        let inner = inset(*rect, width);
        if inner.right > inner.left && inner.bottom > inner.top {
            return rounded_gdi(dc, &inner, (radius - width).max(0), color);
        }
        true
    } else {
        rounded_gdi(dc, rect, radius, color)
    }
}

unsafe fn rounded_surface_antialiased(
    dc: HDC,
    rect: &RECT,
    radius: i32,
    color: COLORREF,
    border: Option<(COLORREF, i32)>,
) -> bool {
    if !GDIPLUS_READY.with(Cell::get) {
        return false;
    }
    let mut corners = [
        POINT {
            x: rect.left,
            y: rect.top,
        },
        POINT {
            x: rect.right,
            y: rect.bottom,
        },
    ];
    if LPtoDP(dc, corners.as_mut_ptr(), corners.len() as i32) == 0 {
        return false;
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
    let short_side = (corners[1].x - corners[0].x).min(corners[1].y - corners[0].y) as f32;
    if short_side <= 0.0 {
        return false;
    }
    let (color, border) = match border {
        Some((border_color, width)) if width as f32 >= short_side => (border_color, None),
        _ => (color, border),
    };
    let stroke = border.map_or(0.0, |(_, width)| width as f32);
    let half_stroke = stroke / 2.0;
    // 路径按半笔宽内缩，让笔画外边缘落在整数像素边界
    let left = corners[0].x as f32 + half_stroke;
    let top = corners[0].y as f32 + half_stroke;
    let right = corners[1].x as f32 - half_stroke;
    let bottom = corners[1].y as f32 - half_stroke;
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
    if gdip::GdipSetPageUnit(graphics.0, gdip::UnitPixel) != gdip::Ok
        || gdip::GdipSetSmoothingMode(graphics.0, gdip::SmoothingModeAntiAlias8x8) != gdip::Ok
        || gdip::GdipSetPixelOffsetMode(graphics.0, gdip::PixelOffsetModeHighQuality) != gdip::Ok
    {
        return false;
    }
    if !rounded_path(&path, left, top, right, bottom, diameter)
        || gdip::GdipFillPath(graphics.0, brush.0.cast(), path.0) != gdip::Ok
    {
        return false;
    }
    if let Some(pen) = pen {
        if gdip::GdipDrawPath(graphics.0, pen.0, path.0) != gdip::Ok {
            return false;
        }
    }
    gdip::GdipFlush(graphics.0, gdip::FlushIntentionSync) == gdip::Ok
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

pub unsafe fn install_checkbox_theme(hwnd: HWND) -> bool {
    if SetWindowSubclass(
        hwnd,
        Some(compact_checkbox_proc),
        COMPACT_CHECKBOX_SUBCLASS,
        0,
    ) == 0
    {
        return false;
    }
    SendMessageW(
        hwnd,
        WM_UPDATEUISTATE,
        (UIS_SET | (UISF_HIDEFOCUS << 16)) as usize,
        0,
    );
    true
}

unsafe fn checkbox_parent_ui_state(hwnd: HWND) -> u32 {
    SendMessageW(GetParent(hwnd), WM_QUERYUISTATE, 0, 0) as u32
}

unsafe extern "system" fn compact_checkbox_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass: usize,
    data: usize,
) -> LRESULT {
    match message {
        WM_UPDATEUISTATE => {
            // 只隐藏本控件的原生焦点框，自绘焦点仍遵循父窗口的键盘提示状态
            let desired = checkbox_parent_ui_state(hwnd) | UISF_HIDEFOCUS;
            let flags = UISF_HIDEFOCUS | UISF_HIDEACCEL | UISF_ACTIVE;
            for (action, mask) in [(UIS_SET, desired & flags), (UIS_CLEAR, !desired & flags)] {
                if mask != 0 {
                    DefSubclassProc(hwnd, message, (action | (mask << 16)) as usize, 0);
                }
            }
            InvalidateRect(hwnd, null(), 0);
            return 0;
        }
        WM_PAINT => {
            let mut paint: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            paint_compact_checkbox(hwnd, dc, data != 0);
            EndPaint(hwnd, &paint);
            return 0;
        }
        WM_PRINTCLIENT => {
            paint_compact_checkbox(hwnd, wparam as HDC, data != 0);
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_MOUSEMOVE if data == 0 => {
            track_mouse_leave(hwnd);
            SetWindowSubclass(hwnd, Some(compact_checkbox_proc), subclass, 1);
            InvalidateRect(hwnd, null(), 0);
        }
        WM_MOUSELEAVE => {
            SetWindowSubclass(hwnd, Some(compact_checkbox_proc), subclass, 0);
            InvalidateRect(hwnd, null(), 0);
        }
        WM_NCDESTROY => {
            RemoveWindowSubclass(hwnd, Some(compact_checkbox_proc), subclass);
        }
        _ => {}
    }
    let result = DefSubclassProc(hwnd, message, wparam, lparam);
    if matches!(
        message,
        WM_ENABLE
            | WM_SETFOCUS
            | WM_KILLFOCUS
            | WM_SETTEXT
            | WM_SETFONT
            | BM_SETCHECK
            | BM_SETSTATE
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_KEYDOWN
            | WM_KEYUP
    ) {
        InvalidateRect(hwnd, null(), 0);
    }
    result
}

unsafe fn paint_compact_checkbox(hwnd: HWND, dc: HDC, hovered: bool) {
    let mut rect: RECT = zeroed();
    if dc.is_null() || GetClientRect(hwnd, &mut rect) == 0 {
        return;
    }
    if let Some(buffer) = PaintBuffer::new(dc, rect) {
        if draw_compact_checkbox(hwnd, buffer.dc(), rect, hovered) && buffer.present(dc) {
            return;
        }
    }
    draw_compact_checkbox(hwnd, dc, rect, hovered);
}

fn checkbox_metrics(dpi: u32, right_aligned: bool) -> (i32, i32) {
    if right_aligned {
        (pixels(12, dpi), pixels(5, dpi))
    } else {
        (pixels(13, dpi), pixels(6, dpi))
    }
}

pub(crate) fn checkbox_text_offset(dpi: u32) -> i32 {
    let (side, gap) = checkbox_metrics(dpi, false);
    side + gap
}

// 复选框和提示图标共用单行文字的垂直居中方式，避免缩放后分别取整产生错位
fn row_glyph(row: RECT, left: i32, side: i32) -> RECT {
    let top = row.top + (row.bottom - row.top - side) / 2;
    RECT {
        left,
        top,
        right: left + side,
        bottom: top + side,
    }
}

// 使用和复选框绘制相同的字体和间距，提示按钮紧跟当前语言的实际文字
pub(crate) unsafe fn checkbox_width(hwnd: HWND, dpi: u32) -> Option<i32> {
    let dc = GetDC(hwnd);
    if dc.is_null() {
        return None;
    }
    let width = SavedDc::new(dc).and_then(|_saved| {
        font_for(dc, hwnd);
        let mut text = [0_u16; 128];
        let copied = GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32);
        let mut size: SIZE = zeroed();
        let (side, gap) = checkbox_metrics(dpi, false);
        (copied > 0 && GetTextExtentPoint32W(dc, text.as_ptr(), copied, &mut size) != 0)
            .then_some(side + gap + size.cx + pixels(2, dpi))
    });
    ReleaseDC(hwnd, dc);
    width
}

unsafe fn draw_compact_checkbox(hwnd: HWND, dc: HDC, rect: RECT, hovered: bool) -> bool {
    let Some(_saved) = SavedDc::new(dc) else {
        return false;
    };
    let dpi = GetDpiForWindow(hwnd).max(96);
    let enabled = IsWindowEnabled(hwnd) != 0;
    let checked = SendMessageW(hwnd, BM_GETCHECK, 0, 0) != BST_UNCHECKED as isize;
    let pressed = SendMessageW(hwnd, BM_GETSTATE, 0, 0) as u32 & BST_PUSHED != 0;
    let focused = enabled
        && BUTTON_FOCUS_CUES.get()
        && GetFocus() == hwnd
        && checkbox_parent_ui_state(hwnd) & UISF_HIDEFOCUS == 0;
    let right_aligned = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & BS_RIGHT as u32 != 0;
    // 复选框和按钮使用程序内置的短标签，不包含外部窗口标题
    let mut text = [0_u16; 128];
    let copied = GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32);
    font_for(dc, hwnd);
    let (side, gap) = checkbox_metrics(dpi, right_aligned);
    let text_left = if right_aligned {
        let mut size: SIZE = zeroed();
        GetTextExtentPoint32W(dc, text.as_ptr(), copied, &mut size);
        (rect.right - size.cx).max(rect.left + side + gap)
    } else {
        rect.left + side + gap
    };
    let mut label = RECT {
        left: text_left,
        ..rect
    };
    let glyph = row_glyph(rect, text_left - gap - side, side);
    let border = if !enabled {
        BORDER
    } else if checked || pressed || focused {
        ACCENT
    } else if hovered {
        PICKER_BORDER
    } else {
        MUTED
    };
    let face = if !enabled {
        SUBTLE
    } else if pressed {
        PRESSED
    } else if focused {
        if checked {
            PICKER_HOVER
        } else {
            ACCENT_SOFT
        }
    } else if checked {
        ACCENT_SOFT
    } else if hovered {
        HOVER
    } else {
        SURFACE
    };
    let foreground = if enabled { ACCENT } else { DISABLED_TEXT };
    fill(dc, &rect, BACKGROUND);
    if !checkbox_glyph_antialiased(dc, glyph, dpi, border, face, foreground, checked) {
        rounded_gdi(dc, &glyph, pixels(3, dpi), border);
        rounded_gdi(dc, &inset(glyph, pixels(1, dpi)), pixels(2, dpi), face);
        if checked {
            let pen = CreatePen(PS_SOLID, pixels(1, dpi), foreground);
            if !pen.is_null() {
                let previous = SelectObject(dc, pen);
                let points = [
                    POINT {
                        x: glyph.left + pixels(3, dpi),
                        y: glyph.top + pixels(6, dpi),
                    },
                    POINT {
                        x: glyph.left + pixels(5, dpi),
                        y: glyph.top + pixels(8, dpi),
                    },
                    POINT {
                        x: glyph.left + pixels(9, dpi),
                        y: glyph.top + pixels(4, dpi),
                    },
                ];
                Polyline(dc, points.as_ptr(), points.len() as i32);
                SelectObject(dc, previous);
                DeleteObject(pen);
            }
        }
    }
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(
        dc,
        if !enabled {
            DISABLED_TEXT
        } else if focused {
            ACCENT
        } else {
            TEXT
        },
    );
    let alignment = if right_aligned { DT_RIGHT } else { DT_LEFT };
    DrawTextW(
        dc,
        text.as_ptr(),
        copied,
        &mut label,
        alignment | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
    true
}

unsafe fn checkbox_glyph_antialiased(
    dc: HDC,
    rect: RECT,
    dpi: u32,
    border: COLORREF,
    background: COLORREF,
    foreground: COLORREF,
    checked: bool,
) -> bool {
    if !GDIPLUS_READY.with(Cell::get) {
        return false;
    }
    let Some(graphics) = GdiPlusGraphics::new(dc) else {
        return false;
    };
    let Some(path) = GdiPlusPath::new() else {
        return false;
    };
    let scale = dpi.max(96) as f32 / 96.0;
    let Some(pen) = GdiPlusPen::new(border, scale) else {
        return false;
    };
    let Some(brush) = GdiPlusBrush::new(background) else {
        return false;
    };
    if gdip::GdipSetPageUnit(graphics.0, gdip::UnitPixel) != gdip::Ok
        || gdip::GdipSetSmoothingMode(graphics.0, gdip::SmoothingModeAntiAlias8x8) != gdip::Ok
        || gdip::GdipSetPixelOffsetMode(graphics.0, gdip::PixelOffsetModeHighQuality) != gdip::Ok
        || !rounded_path(
            &path,
            rect.left as f32 + 0.5 * scale,
            rect.top as f32 + 0.5 * scale,
            rect.right as f32 - 0.5 * scale,
            rect.bottom as f32 - 0.5 * scale,
            5.0 * scale,
        )
        || gdip::GdipFillPath(graphics.0, brush.0.cast(), path.0) != gdip::Ok
        || gdip::GdipDrawPath(graphics.0, pen.0, path.0) != gdip::Ok
    {
        return false;
    }
    if checked {
        let Some(check_pen) = GdiPlusPen::new(foreground, 1.5 * scale) else {
            return false;
        };
        let points = [
            gdip::PointF {
                X: rect.left as f32 + 3.0 * scale,
                Y: rect.top as f32 + 6.0 * scale,
            },
            gdip::PointF {
                X: rect.left as f32 + 5.0 * scale,
                Y: rect.top as f32 + 8.0 * scale,
            },
            gdip::PointF {
                X: rect.left as f32 + 9.0 * scale,
                Y: rect.top as f32 + 4.0 * scale,
            },
        ];
        if gdip::GdipSetPenStartCap(check_pen.0, gdip::LineCapRound) != gdip::Ok
            || gdip::GdipSetPenEndCap(check_pen.0, gdip::LineCapRound) != gdip::Ok
            || gdip::GdipSetPenLineJoin(check_pen.0, gdip::LineJoinRound) != gdip::Ok
            || gdip::GdipDrawLines(
                graphics.0,
                check_pen.0,
                points.as_ptr(),
                points.len() as i32,
            ) != gdip::Ok
        {
            return false;
        }
    }
    gdip::GdipFlush(graphics.0, gdip::FlushIntentionSync) == gdip::Ok
}

pub unsafe fn install_combo_theme(combo: HWND, edit: HWND) -> bool {
    let empty = [0_u16];
    SetWindowTheme(combo, empty.as_ptr(), empty.as_ptr());
    SetWindowTheme(edit, empty.as_ptr(), empty.as_ptr());
    let style = GetWindowLongPtrW(combo, GWL_STYLE) as u32;
    SetWindowLongPtrW(combo, GWL_STYLE, (style | WS_CLIPCHILDREN) as isize);
    if SetWindowSubclass(combo, Some(combo_theme_proc), COMBO_THEME_SUBCLASS, 0) == 0 {
        return false;
    }
    if SetWindowSubclass(
        edit,
        Some(combo_edit_theme_proc),
        COMBO_EDIT_THEME_SUBCLASS,
        0,
    ) == 0
    {
        RemoveWindowSubclass(combo, Some(combo_theme_proc), COMBO_THEME_SUBCLASS);
        return false;
    }
    true
}

pub unsafe fn install_dropdown_theme(combo: HWND) -> bool {
    let empty = [0_u16];
    SetWindowTheme(combo, empty.as_ptr(), empty.as_ptr());
    SetWindowSubclass(combo, Some(combo_theme_proc), COMBO_THEME_SUBCLASS, 0) != 0
}

pub unsafe fn install_hotkey_theme(hwnd: HWND) -> bool {
    if !install_input_theme(hwnd) {
        return false;
    }
    if SetWindowSubclass(hwnd, Some(hotkey_text_proc), HOTKEY_TEXT_SUBCLASS, 0) == 0 {
        RemoveWindowSubclass(hwnd, Some(input_theme_proc), INPUT_THEME_SUBCLASS);
        return false;
    }
    true
}

pub unsafe fn install_input_theme(hwnd: HWND) -> bool {
    let empty = [0_u16];
    SetWindowTheme(hwnd, empty.as_ptr(), empty.as_ptr());
    SetWindowSubclass(hwnd, Some(input_theme_proc), INPUT_THEME_SUBCLASS, 0) != 0
}

unsafe fn is_edit_control(hwnd: HWND) -> bool {
    let mut class = [0_u16; 16];
    let length = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
    length == 4
        && class[..4]
            .iter()
            .copied()
            .zip(*b"EDIT")
            .all(|(actual, expected)| actual == expected as u16 || actual == (expected + 32) as u16)
}

// 累计高精度滚轮增量，沿用系统的滚动行数
pub(crate) unsafe fn wheel_scroll(remainder: &Cell<i32>, wparam: WPARAM) -> Option<(i32, u32)> {
    let delta = (wparam >> 16) as u16 as i16 as i32;
    let accumulated = remainder.get().saturating_add(delta);
    let steps = accumulated / WHEEL_DELTA as i32;
    remainder.set(accumulated % WHEEL_DELTA as i32);
    if steps == 0 {
        return None;
    }
    let mut lines = 3u32;
    SystemParametersInfoW(
        SPI_GETWHEELSCROLLLINES,
        0,
        (&mut lines as *mut u32).cast(),
        0,
    );
    Some((steps, lines))
}

unsafe fn input_content_rect(hwnd: HWND, mut rect: RECT) -> RECT {
    let dpi = GetDpiForWindow(hwnd).max(96);
    let dc = GetDC(hwnd);
    let mut text_height = pixels(18, dpi);
    if !dc.is_null() {
        if let Some(_saved) = SavedDc::new(dc) {
            font_for(dc, hwnd);
            let mut metrics: TEXTMETRICW = zeroed();
            if GetTextMetricsW(dc, &mut metrics) != 0 {
                text_height = metrics.tmHeight;
            }
        }
        ReleaseDC(hwnd, dc);
    }
    let height = (rect.bottom - rect.top).max(0);
    let edit = is_edit_control(hwnd);
    let line_height = (text_height + if edit { 0 } else { pixels(2, dpi) }).min(height);
    let top = rect.top + (height - line_height) / 2;
    let horizontal =
        pixels(if edit { 6 } else { 9 }, dpi).min(((rect.right - rect.left) / 2).max(0));
    rect.left += horizontal;
    rect.right -= horizontal;
    rect.top = top;
    rect.bottom = top + line_height;
    rect
}

pub unsafe fn update_hotkey_metrics(hwnd: HWND) {
    update_input_metrics(hwnd);
}

pub unsafe fn update_input_metrics(hwnd: HWND) {
    if is_edit_control(hwnd) && SendMessageW(hwnd, EM_GETMARGINS, 0, 0) != 0 {
        // 外侧内边距已计入客户区，清除单行输入框原生的左右边距
        SendMessageW(
            hwnd,
            EM_SETMARGINS,
            (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
            0,
        );
    }
    let mut outer: RECT = zeroed();
    let mut client: RECT = zeroed();
    let mut origin: POINT = zeroed();
    if GetWindowRect(hwnd, &mut outer) == 0
        || GetClientRect(hwnd, &mut client) == 0
        || ClientToScreen(hwnd, &mut origin) == 0
    {
        return;
    }
    let expected = input_content_rect(
        hwnd,
        RECT {
            right: outer.right - outer.left,
            bottom: outer.bottom - outer.top,
            ..zeroed()
        },
    );
    let left = origin.x - outer.left;
    let top = origin.y - outer.top;
    if left == expected.left
        && top == expected.top
        && client.right == expected.right - expected.left
        && client.bottom == expected.bottom - expected.top
    {
        return;
    }
    // 只重新计算客户区，让原生控件同步维护边缘失效区域
    SetWindowPos(
        hwnd,
        null_mut(),
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
    );
}

unsafe extern "system" fn hotkey_text_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass: usize,
    _data: usize,
) -> LRESULT {
    match message {
        WM_GETTEXTLENGTH if SendMessageW(hwnd, HKM_GETHOTKEY, 0, 0) == 0 => {
            return 0;
        }
        WM_GETTEXT if SendMessageW(hwnd, HKM_GETHOTKEY, 0, 0) == 0 => {
            if wparam == 0 || lparam == 0 {
                return 0;
            }
            *(lparam as *mut u16) = 0;
            return 0;
        }
        WM_PAINT if SendMessageW(hwnd, HKM_GETHOTKEY, 0, 0) == 0 => {
            let mut paint: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            paint_empty_hotkey(hwnd, dc, true);
            EndPaint(hwnd, &paint);
            return 0;
        }
        WM_PRINTCLIENT if SendMessageW(hwnd, HKM_GETHOTKEY, 0, 0) == 0 => {
            paint_empty_hotkey(hwnd, wparam as HDC, false);
            return 0;
        }
        WM_ERASEBKGND if SendMessageW(hwnd, HKM_GETHOTKEY, 0, 0) == 0 => {
            let mut rect: RECT = zeroed();
            if GetClientRect(hwnd, &mut rect) != 0 {
                fill(wparam as HDC, &rect, SURFACE);
            }
            return 1;
        }
        WM_NCDESTROY => {
            RemoveWindowSubclass(hwnd, Some(hotkey_text_proc), subclass);
        }
        _ => {}
    }
    let result = DefSubclassProc(hwnd, message, wparam, lparam);
    if matches!(
        message,
        HKM_SETHOTKEY
            | WM_KEYDOWN
            | WM_KEYUP
            | WM_SYSKEYDOWN
            | WM_SYSKEYUP
            | WM_SETFOCUS
            | WM_KILLFOCUS
            | WM_ENABLE
            | WM_SETFONT
            | WM_THEMECHANGED
    ) {
        InvalidateRect(hwnd, null(), 0);
    }
    result
}

#[test]
fn empty_hotkey_writes_only_the_terminator_within_the_callers_buffer() {
    unsafe {
        let controls = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_HOTKEY_CLASS,
        };
        assert_ne!(InitCommonControlsEx(&controls), 0);
        let hwnd = CreateWindowExW(
            0,
            HOTKEY_CLASSW,
            null(),
            WS_CHILD,
            0,
            0,
            1,
            1,
            HWND_MESSAGE,
            null_mut(),
            null_mut(),
            null(),
        );
        assert!(!hwnd.is_null());
        assert!(install_hotkey_theme(hwnd));
        assert_eq!(SendMessageW(hwnd, WM_GETTEXTLENGTH, 0, 0), 0);
        for capacity in 0..=2 {
            let mut buffer = [0x5a5a_u16; 3];
            assert_eq!(
                SendMessageW(hwnd, WM_GETTEXT, capacity, buffer.as_mut_ptr() as LPARAM),
                0
            );
            assert_eq!(
                buffer,
                [if capacity == 0 { 0x5a5a } else { 0 }, 0x5a5a, 0x5a5a]
            );
        }
        DestroyWindow(hwnd);
    }
}

unsafe fn paint_empty_hotkey(hwnd: HWND, dc: HDC, update_caret: bool) {
    let mut rect: RECT = zeroed();
    if dc.is_null() || GetClientRect(hwnd, &mut rect) == 0 {
        return;
    }
    let Some(_saved) = SavedDc::new(dc) else {
        return;
    };
    // 空值只绘制背景，组合键内容与输入行为仍由原生控件管理
    fill(dc, &rect, SURFACE);
    font_for(dc, hwnd);
    if update_caret && GetFocus() == hwnd && IsWindowEnabled(hwnd) != 0 {
        let mut metrics: TEXTMETRICW = zeroed();
        if GetTextMetricsW(dc, &mut metrics) != 0 {
            // 只调整原生光标的位置，保留其创建、闪烁与键盘更新机制
            SetCaretPos(rect.left, ((rect.bottom - metrics.tmHeight) / 2).max(0));
        }
    }
}

unsafe extern "system" fn input_theme_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass: usize,
    data: usize,
) -> LRESULT {
    match message {
        WM_NCCALCSIZE if lparam != 0 => {
            let outer = if wparam != 0 {
                (*(lparam as *mut NCCALCSIZE_PARAMS)).rgrc[0]
            } else {
                *(lparam as *mut RECT)
            };
            DefSubclassProc(hwnd, message, wparam, lparam);
            let rect = if wparam != 0 {
                &mut (*(lparam as *mut NCCALCSIZE_PARAMS)).rgrc[0]
            } else {
                &mut *(lparam as *mut RECT)
            };
            // 每次从完整窗口计算客户区，原生文字和光标保持垂直居中
            *rect = input_content_rect(hwnd, outer);
            return 0;
        }
        WM_NCPAINT => {
            paint_input_frame(hwnd);
            return 0;
        }
        WM_NCHITTEST => return HTCLIENT as isize,
        WM_MOUSEMOVE if data == 0 => {
            track_mouse_leave(hwnd);
            SetWindowSubclass(hwnd, Some(input_theme_proc), subclass, 1);
            RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_FRAME);
        }
        WM_MOUSELEAVE => {
            SetWindowSubclass(hwnd, Some(input_theme_proc), subclass, 0);
            RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_FRAME);
        }
        WM_NCDESTROY => {
            RemoveWindowSubclass(hwnd, Some(input_theme_proc), subclass);
        }
        _ => {}
    }
    let result = DefSubclassProc(hwnd, message, wparam, lparam);
    if message == WM_SETFONT {
        update_input_metrics(hwnd);
    }
    if matches!(
        message,
        WM_SETFOCUS | WM_KILLFOCUS | WM_ENABLE | WM_THEMECHANGED
    ) {
        RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_FRAME);
    }
    result
}

unsafe fn paint_input_frame(hwnd: HWND) {
    let mut outer: RECT = zeroed();
    let mut client: RECT = zeroed();
    let mut origin: POINT = zeroed();
    if GetWindowRect(hwnd, &mut outer) == 0
        || GetClientRect(hwnd, &mut client) == 0
        || ClientToScreen(hwnd, &mut origin) == 0
    {
        return;
    }
    let dc = GetWindowDC(hwnd);
    if dc.is_null() {
        return;
    }
    if let Some(_saved) = SavedDc::new(dc) {
        let rect = RECT {
            right: outer.right - outer.left,
            bottom: outer.bottom - outer.top,
            ..zeroed()
        };
        let left = origin.x - outer.left;
        let top = origin.y - outer.top;
        // 框体重绘不能覆盖原生输入文字或闪烁光标
        ExcludeClipRect(dc, left, top, left + client.right, top + client.bottom);
        let dpi = GetDpiForWindow(hwnd).max(96);
        let enabled = IsWindowEnabled(hwnd) != 0;
        let mut hover = 0;
        GetWindowSubclass(
            hwnd,
            Some(input_theme_proc),
            INPUT_THEME_SUBCLASS,
            &mut hover,
        );
        let border = if enabled && GetFocus() == hwnd {
            ACCENT
        } else if enabled && hover != 0 {
            PICKER_BORDER
        } else {
            BORDER
        };
        fill(dc, &rect, BACKGROUND);
        if !draw_input_outline_antialiased(dc, rect, dpi, border) {
            let outline = inset(rect, pixels(1, dpi));
            rounded_gdi(dc, &outline, pixels(7, dpi), border);
            rounded_gdi(dc, &inset(outline, pixels(1, dpi)), pixels(6, dpi), SURFACE);
        }
    }
    ReleaseDC(hwnd, dc);
}

pub unsafe fn update_combo_metrics(combo: HWND, dpi: u32) {
    SendMessageW(combo, CB_SETITEMHEIGHT, 0, pixels(26, dpi) as isize);
    let target = pixels(32, dpi);
    // 下拉框的总高度还包含候选列表，仅校准闭合后的选择区高度
    for _ in 0..2 {
        let selection = SendMessageW(combo, CB_GETITEMHEIGHT, usize::MAX, 0);
        let mut rect: RECT = zeroed();
        if selection < 0 || GetWindowRect(combo, &mut rect) == 0 {
            break;
        }
        let actual = rect.bottom - rect.top;
        if actual == target {
            break;
        }
        let height = if actual > 0 {
            (selection as i32 + target - actual).max(pixels(18, dpi))
        } else {
            target - pixels(6, dpi)
        };
        if SendMessageW(combo, CB_SETITEMHEIGHT, usize::MAX, height as isize) == CB_ERR as isize {
            break;
        }
    }
    position_combo_edit(combo);
}

unsafe fn combo_info(combo: HWND) -> Option<COMBOBOXINFO> {
    let mut info = COMBOBOXINFO {
        cbSize: size_of::<COMBOBOXINFO>() as u32,
        ..zeroed()
    };
    (GetComboBoxInfo(combo, &mut info) != 0).then_some(info)
}

unsafe fn position_combo_edit(combo: HWND) {
    if GetWindowLongPtrW(combo, GWL_STYLE) as u32 & 0x3 == CBS_DROPDOWNLIST as u32 {
        return;
    }
    let Some(info) = combo_info(combo) else {
        return;
    };
    let mut client: RECT = zeroed();
    if info.hwndItem.is_null() || GetClientRect(combo, &mut client) == 0 {
        return;
    }
    let dpi = GetDpiForWindow(combo).max(96);
    let dc = GetDC(info.hwndItem);
    if dc.is_null() {
        return;
    }
    let font = SendMessageW(info.hwndItem, WM_GETFONT, 0, 0) as HFONT;
    let old_font = if font.is_null() {
        null_mut()
    } else {
        SelectObject(dc, font)
    };
    let mut metrics: TEXTMETRICW = zeroed();
    let measured = GetTextMetricsW(dc, &mut metrics) != 0;
    if !old_font.is_null() {
        SelectObject(dc, old_font);
    }
    ReleaseDC(info.hwndItem, dc);
    if !measured || client.bottom <= pixels(12, dpi) {
        return;
    }
    let height = (metrics.tmHeight + pixels(2, dpi)).min(client.bottom - pixels(8, dpi));
    let bounds = RECT {
        left: pixels(9, dpi),
        top: (client.bottom - height) / 2,
        right: (info.rcButton.left - pixels(6, dpi)).max(pixels(10, dpi)),
        bottom: (client.bottom - height) / 2 + height,
    };
    let mut previous: RECT = zeroed();
    if GetWindowRect(info.hwndItem, &mut previous) != 0 {
        MapWindowPoints(
            null_mut(),
            combo,
            &mut previous as *mut RECT as *mut POINT,
            2,
        );
        if previous.left == bounds.left
            && previous.top == bounds.top
            && previous.right == bounds.right
            && previous.bottom == bounds.bottom
        {
            return;
        }
    }
    SendMessageW(
        info.hwndItem,
        EM_SETMARGINS,
        (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
        0,
    );
    SetWindowPos(
        info.hwndItem,
        null_mut(),
        bounds.left,
        bounds.top,
        bounds.right - bounds.left,
        height,
        SWP_NOZORDER | SWP_NOACTIVATE,
    );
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

unsafe extern "system" fn combo_edit_theme_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass: usize,
    data: usize,
) -> LRESULT {
    match message {
        WM_MOUSEMOVE if data == 0 => {
            track_mouse_leave(hwnd);
            SetWindowSubclass(hwnd, Some(combo_edit_theme_proc), subclass, 1);
            InvalidateRect(GetParent(hwnd), null(), 0);
        }
        WM_MOUSELEAVE => {
            SetWindowSubclass(hwnd, Some(combo_edit_theme_proc), subclass, 0);
            InvalidateRect(GetParent(hwnd), null(), 0);
        }
        WM_NCDESTROY => {
            RemoveWindowSubclass(hwnd, Some(combo_edit_theme_proc), subclass);
        }
        _ => {}
    }
    let result = DefSubclassProc(hwnd, message, wparam, lparam);
    if matches!(message, WM_SETFOCUS | WM_KILLFOCUS | WM_ENABLE) {
        InvalidateRect(GetParent(hwnd), null(), 0);
    }
    result
}

unsafe extern "system" fn combo_theme_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass: usize,
    data: usize,
) -> LRESULT {
    match message {
        WM_PAINT => {
            let mut paint: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            paint_combo(hwnd, dc);
            EndPaint(hwnd, &paint);
            return 0;
        }
        WM_PRINTCLIENT => {
            paint_combo(hwnd, wparam as HDC);
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_NCPAINT => return 0,
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
            SetTextColor(wparam as HDC, TEXT);
            SetBkColor(wparam as HDC, SURFACE);
            return GetStockObject(WHITE_BRUSH) as isize;
        }
        WM_MOUSEMOVE if data == 0 => {
            track_mouse_leave(hwnd);
            SetWindowSubclass(hwnd, Some(combo_theme_proc), subclass, 1);
            InvalidateRect(hwnd, null(), 0);
        }
        WM_MOUSELEAVE => {
            SetWindowSubclass(hwnd, Some(combo_theme_proc), subclass, 0);
            InvalidateRect(hwnd, null(), 0);
        }
        WM_NCDESTROY => {
            RemoveWindowSubclass(hwnd, Some(combo_theme_proc), subclass);
        }
        _ => {}
    }
    let result = DefSubclassProc(hwnd, message, wparam, lparam);
    if matches!(message, WM_SIZE | WM_SETFONT | CB_SETITEMHEIGHT) {
        position_combo_edit(hwnd);
    }
    if matches!(
        message,
        WM_ENABLE
            | WM_SETFOCUS
            | WM_KILLFOCUS
            | WM_THEMECHANGED
            | WM_SETTEXT
            | CB_RESETCONTENT
            | CB_SETCURSEL
            | CB_SELECTSTRING
            | CB_SHOWDROPDOWN
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
    ) {
        InvalidateRect(hwnd, null(), 0);
    }
    result
}

unsafe fn paint_combo(hwnd: HWND, dc: HDC) {
    let mut rect: RECT = zeroed();
    if dc.is_null() || GetClientRect(hwnd, &mut rect) == 0 {
        return;
    }
    if let Some(buffer) = PaintBuffer::new(dc, rect) {
        if draw_combo_frame(hwnd, buffer.dc(), rect) && buffer.present(dc) {
            return;
        }
    }
    draw_combo_frame(hwnd, dc, rect);
}

unsafe fn draw_combo_frame(hwnd: HWND, dc: HDC, rect: RECT) -> bool {
    let Some(_saved) = SavedDc::new(dc) else {
        return false;
    };
    let dpi = GetDpiForWindow(hwnd).max(96);
    let info = combo_info(hwnd);
    let focus = GetFocus();
    let focused = focus == hwnd || info.as_ref().is_some_and(|info| focus == info.hwndItem);
    let dropped = SendMessageW(hwnd, CB_GETDROPPEDSTATE, 0, 0) != 0;
    let mut cursor: POINT = zeroed();
    let hovered = GetCursorPos(&mut cursor) != 0 && {
        ScreenToClient(hwnd, &mut cursor);
        cursor.x >= rect.left
            && cursor.x < rect.right
            && cursor.y >= rect.top
            && cursor.y < rect.bottom
    };
    let disabled = IsWindowEnabled(hwnd) == 0;
    let border = if !disabled && (focused || dropped) {
        ACCENT
    } else if !disabled && hovered {
        PICKER_BORDER
    } else {
        BORDER
    };
    let foreground = if disabled {
        DISABLED_TEXT
    } else if focused || dropped {
        ACCENT
    } else {
        MUTED
    };
    fill(dc, &rect, BACKGROUND);
    let button = info.map(|info| info.rcButton).unwrap_or(RECT {
        left: rect.right - pixels(24, dpi),
        ..rect
    });
    if !draw_combo_antialiased(dc, rect, button, dpi, border, foreground) {
        let outline = inset(rect, pixels(1, dpi));
        rounded_gdi(dc, &outline, pixels(7, dpi), border);
        rounded_gdi(dc, &inset(outline, pixels(1, dpi)), pixels(6, dpi), SURFACE);
        let cx = (button.left + button.right) / 2;
        let cy = (rect.top + rect.bottom) / 2;
        let pen = CreatePen(PS_SOLID, pixels(1, dpi), foreground);
        if !pen.is_null() {
            let previous = SelectObject(dc, pen);
            let half = pixels(3, dpi);
            let points = [
                POINT {
                    x: cx - half,
                    y: cy - half / 2,
                },
                POINT {
                    x: cx,
                    y: cy + half / 2,
                },
                POINT {
                    x: cx + half,
                    y: cy - half / 2,
                },
            ];
            Polyline(dc, points.as_ptr(), points.len() as i32);
            SelectObject(dc, previous);
            DeleteObject(pen);
        }
    }
    if GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & 0x3 == CBS_DROPDOWNLIST as u32 {
        let selection = SendMessageW(hwnd, CB_GETCURSEL, 0, 0);
        if selection == CB_ERR as isize {
            return true;
        }
        let content = RECT {
            left: rect.left + pixels(9, dpi),
            right: button.left - pixels(6, dpi),
            ..rect
        };
        draw_combo_label(
            dc,
            hwnd,
            selection as usize,
            content,
            if disabled { DISABLED_TEXT } else { TEXT },
        );
    }
    true
}

unsafe fn rounded_input_path(path: &GdiPlusPath, rect: RECT, scale: f32) -> bool {
    let left = rect.left as f32 + 1.5 * scale;
    let top = rect.top as f32 + 1.5 * scale;
    let right = rect.right as f32 - 1.5 * scale;
    let bottom = rect.bottom as f32 - 1.5 * scale;
    let diameter = 12.0 * scale;
    rounded_path(path, left, top, right, bottom, diameter)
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

pub unsafe fn draw_scrollbar(
    dc: HDC,
    track: RECT,
    thumb_top: i32,
    thumb_height: i32,
    dpi: u32,
    hovered: bool,
    dragging: bool,
) {
    if track.right <= track.left || track.bottom <= track.top {
        return;
    }
    let Some(_saved) = SavedDc::new(dc) else {
        return;
    };
    fill(dc, &track, BACKGROUND);
    let active = hovered || dragging;
    let center = track.left + (track.right - track.left) / 2;
    if active {
        let width = pixels(2, dpi).max(1).min(track.right - track.left);
        let rail = RECT {
            left: center - width / 2,
            right: center - width / 2 + width,
            ..track
        };
        draw_scrollbar_thumb(dc, &rail, ACCENT_SOFT);
    }
    let width = pixels(if active { 6 } else { 4 }, dpi).min(track.right - track.left);
    let top = thumb_top.clamp(track.top, track.bottom);
    let thumb = RECT {
        left: center - width / 2,
        top,
        right: center - width / 2 + width,
        bottom: top.saturating_add(thumb_height.max(0)).min(track.bottom),
    };
    let color = if dragging {
        ACCENT
    } else if hovered {
        MUTED
    } else {
        DISABLED_TEXT
    };
    draw_scrollbar_thumb(dc, &thumb, color);
}

unsafe fn draw_scrollbar_thumb(dc: HDC, rect: &RECT, color: COLORREF) {
    let diameter = (rect.right - rect.left).min(rect.bottom - rect.top);
    if diameter <= 0 || dc.is_null() {
        return;
    }
    // 半径向上取整后由共用路径限制直径，奇数宽度同样保持完整圆头
    draw_rounded_surface(dc, rect, diameter / 2 + diameter % 2, color, None);
}

unsafe fn draw_input_outline_antialiased(dc: HDC, rect: RECT, dpi: u32, border: COLORREF) -> bool {
    if !GDIPLUS_READY.with(Cell::get) {
        return false;
    }
    let Some(graphics) = GdiPlusGraphics::new(dc) else {
        return false;
    };
    let Some(path) = GdiPlusPath::new() else {
        return false;
    };
    let scale = dpi.max(96) as f32 / 96.0;
    let Some(pen) = GdiPlusPen::new(border, scale) else {
        return false;
    };
    gdip::GdipSetPageUnit(graphics.0, gdip::UnitPixel) == gdip::Ok
        && gdip::GdipSetSmoothingMode(graphics.0, gdip::SmoothingModeAntiAlias8x8) == gdip::Ok
        && gdip::GdipSetPixelOffsetMode(graphics.0, gdip::PixelOffsetModeHighQuality) == gdip::Ok
        && rounded_input_path(&path, rect, scale)
        && gdip::GdipDrawPath(graphics.0, pen.0, path.0) == gdip::Ok
        && gdip::GdipFlush(graphics.0, gdip::FlushIntentionSync) == gdip::Ok
}

unsafe fn draw_combo_antialiased(
    dc: HDC,
    rect: RECT,
    button: RECT,
    dpi: u32,
    border: COLORREF,
    foreground: COLORREF,
) -> bool {
    if !GDIPLUS_READY.with(Cell::get) {
        return false;
    }
    let Some(graphics) = GdiPlusGraphics::new(dc) else {
        return false;
    };
    let Some(path) = GdiPlusPath::new() else {
        return false;
    };
    let scale = dpi.max(96) as f32 / 96.0;
    let Some(border_pen) = GdiPlusPen::new(border, scale) else {
        return false;
    };
    let Some(arrow_pen) = GdiPlusPen::new(foreground, 1.5 * scale) else {
        return false;
    };
    if gdip::GdipSetPageUnit(graphics.0, gdip::UnitPixel) != gdip::Ok
        || gdip::GdipSetSmoothingMode(graphics.0, gdip::SmoothingModeAntiAlias8x8) != gdip::Ok
        || gdip::GdipSetPixelOffsetMode(graphics.0, gdip::PixelOffsetModeHighQuality) != gdip::Ok
        || !rounded_input_path(&path, rect, scale)
        || gdip::GdipDrawPath(graphics.0, border_pen.0, path.0) != gdip::Ok
        || gdip::GdipSetPenStartCap(arrow_pen.0, gdip::LineCapRound) != gdip::Ok
        || gdip::GdipSetPenEndCap(arrow_pen.0, gdip::LineCapRound) != gdip::Ok
        || gdip::GdipSetPenLineJoin(arrow_pen.0, gdip::LineJoinRound) != gdip::Ok
    {
        return false;
    }
    let cx = (button.left + button.right) as f32 / 2.0;
    let cy = (rect.top + rect.bottom) as f32 / 2.0;
    let points = [
        gdip::PointF {
            X: cx - 3.5 * scale,
            Y: cy - 1.75 * scale,
        },
        gdip::PointF {
            X: cx,
            Y: cy + 1.75 * scale,
        },
        gdip::PointF {
            X: cx + 3.5 * scale,
            Y: cy - 1.75 * scale,
        },
    ];
    gdip::GdipDrawLines(
        graphics.0,
        arrow_pen.0,
        points.as_ptr(),
        points.len() as i32,
    ) == gdip::Ok
        && gdip::GdipFlush(graphics.0, gdip::FlushIntentionSync) == gdip::Ok
}

pub unsafe fn draw_combo_item(item: &DRAWITEMSTRUCT) {
    if let Some(buffer) = PaintBuffer::new(item.hDC, item.rcItem) {
        let buffered = DRAWITEMSTRUCT {
            hDC: buffer.dc(),
            ..*item
        };
        if draw_combo_item_content(&buffered) && buffer.present(item.hDC) {
            return;
        }
    }
    draw_combo_item_content(item);
}

unsafe fn draw_combo_item_content(item: &DRAWITEMSTRUCT) -> bool {
    let Some(_saved) = SavedDc::new(item.hDC) else {
        return false;
    };
    let selected = item.itemState & ODS_SELECTED != 0;
    fill(
        item.hDC,
        &item.rcItem,
        if selected { ACCENT_SOFT } else { SURFACE },
    );
    if item.itemID == u32::MAX {
        return true;
    }
    let mut content = item.rcItem;
    let margin = pixels(9, GetDpiForWindow(item.hwndItem).max(96));
    content.left += margin;
    content.right -= margin;
    draw_combo_label(
        item.hDC,
        item.hwndItem,
        item.itemID as usize,
        content,
        if selected { ACCENT } else { TEXT },
    );
    true
}

unsafe fn draw_combo_label(dc: HDC, hwnd: HWND, index: usize, mut content: RECT, color: COLORREF) {
    let length = SendMessageW(hwnd, CB_GETLBTEXTLEN, index, 0);
    if length < 0 {
        return;
    }
    // CB_GETLBTEXT 不接受容量参数，长窗口标题仍按实测长度分配
    let mut short = [0_u16; 256];
    let mut long;
    let text = if (length as usize) < short.len() {
        &mut short[..]
    } else {
        long = vec![0_u16; length as usize + 1];
        &mut long[..]
    };
    let copied = SendMessageW(hwnd, CB_GETLBTEXT, index, text.as_mut_ptr() as isize);
    if copied < 0 {
        return;
    }
    font_for(dc, hwnd);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, color);
    DrawTextW(
        dc,
        text.as_ptr(),
        copied as i32,
        &mut content,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
}

unsafe fn back_icon(hdc: HDC, rect: RECT, dpi: u32, color: COLORREF) {
    if back_icon_antialiased(hdc, rect, dpi, color) {
        return;
    }
    let cx = (rect.left + rect.right) / 2;
    let cy = (rect.top + rect.bottom) / 2;
    let arrow = [
        POINT {
            x: cx,
            y: cy - pixels(5, dpi),
        },
        POINT {
            x: cx - pixels(5, dpi),
            y: cy,
        },
        POINT {
            x: cx,
            y: cy + pixels(5, dpi),
        },
    ];
    let brush = LOGBRUSH {
        lbStyle: BS_SOLID,
        lbColor: color,
        lbHatch: 0,
    };
    let stroke = ((dpi.max(96) as u64 * 3 + 96) / 192) as u32;
    let pen = ExtCreatePen(
        (PS_GEOMETRIC | PS_SOLID | PS_ENDCAP_ROUND | PS_JOIN_ROUND) as u32,
        stroke,
        &brush,
        0,
        null(),
    );
    if pen.is_null() {
        return;
    }
    let previous = SelectObject(hdc, pen);
    Polyline(hdc, arrow.as_ptr(), arrow.len() as i32);
    MoveToEx(hdc, cx - pixels(5, dpi), cy, null_mut());
    LineTo(hdc, cx + pixels(6, dpi), cy);
    SelectObject(hdc, previous);
    DeleteObject(pen);
}

unsafe fn back_icon_antialiased(hdc: HDC, rect: RECT, dpi: u32, color: COLORREF) -> bool {
    let scale = dpi.max(96) as f32 / 96.0;
    scaled_icon_path_antialiased(
        hdc,
        rect,
        color,
        scale,
        1.5 * scale,
        |path, cx, cy, scale| {
            let arrow = [
                gdip::PointF {
                    X: cx,
                    Y: cy - 5.0 * scale,
                },
                gdip::PointF {
                    X: cx - 5.0 * scale,
                    Y: cy,
                },
                gdip::PointF {
                    X: cx,
                    Y: cy + 5.0 * scale,
                },
            ];
            gdip::GdipAddPathLine2(path, arrow.as_ptr(), arrow.len() as i32) == gdip::Ok
                && gdip::GdipStartPathFigure(path) == gdip::Ok
                && gdip::GdipAddPathLine(path, cx - 5.0 * scale, cy, cx + 6.0 * scale, cy)
                    == gdip::Ok
        },
    )
}

unsafe fn icon_path_antialiased(
    hdc: HDC,
    rect: RECT,
    dpi: u32,
    color: COLORREF,
    build: impl FnOnce(*mut gdip::GpPath, f32, f32, f32) -> bool,
) -> bool {
    let scale = 18.0 * dpi.max(96) as f32 / (96.0 * 24.0);
    scaled_icon_path_antialiased(hdc, rect, color, scale, 2.0 * scale, build)
}

unsafe fn scaled_icon_path_antialiased(
    hdc: HDC,
    rect: RECT,
    color: COLORREF,
    scale: f32,
    stroke: f32,
    build: impl FnOnce(*mut gdip::GpPath, f32, f32, f32) -> bool,
) -> bool {
    scaled_icon_path_antialiased_with_fill(hdc, rect, color, scale, stroke, false, build)
}

unsafe fn scaled_icon_path_antialiased_with_fill(
    hdc: HDC,
    rect: RECT,
    color: COLORREF,
    scale: f32,
    stroke: f32,
    filled: bool,
    build: impl FnOnce(*mut gdip::GpPath, f32, f32, f32) -> bool,
) -> bool {
    if !GDIPLUS_READY.with(Cell::get) {
        return false;
    }
    let mut corners = [
        POINT {
            x: rect.left,
            y: rect.top,
        },
        POINT {
            x: rect.right,
            y: rect.bottom,
        },
    ];
    if LPtoDP(hdc, corners.as_mut_ptr(), corners.len() as i32) == 0 {
        return false;
    }
    let Some(_saved) = SavedDc::new(hdc) else {
        return false;
    };
    if SetWindowOrgEx(hdc, 0, 0, null_mut()) == 0 || SetViewportOrgEx(hdc, 0, 0, null_mut()) == 0 {
        return false;
    }
    let Some(graphics) = GdiPlusGraphics::new(hdc) else {
        return false;
    };
    let Some(path) = GdiPlusPath::new() else {
        return false;
    };
    let cx = (corners[0].x as f32 + corners[1].x as f32) / 2.0;
    let cy = (corners[0].y as f32 + corners[1].y as f32) / 2.0;
    let Some(pen) = GdiPlusPen::new(color, stroke) else {
        return false;
    };
    gdip::GdipSetPageUnit(graphics.0, gdip::UnitPixel) == gdip::Ok
        && gdip::GdipSetSmoothingMode(graphics.0, gdip::SmoothingModeAntiAlias8x8) == gdip::Ok
        && gdip::GdipSetPixelOffsetMode(graphics.0, gdip::PixelOffsetModeHighQuality) == gdip::Ok
        && gdip::GdipSetPenStartCap(pen.0, gdip::LineCapRound) == gdip::Ok
        && gdip::GdipSetPenEndCap(pen.0, gdip::LineCapRound) == gdip::Ok
        && gdip::GdipSetPenLineJoin(pen.0, gdip::LineJoinRound) == gdip::Ok
        && build(path.0, cx, cy, scale)
        && (!filled || {
            let Some(brush) = GdiPlusBrush::new(color) else {
                return false;
            };
            gdip::GdipFillPath(graphics.0, brush.0.cast(), path.0) == gdip::Ok
        })
        && gdip::GdipDrawPath(graphics.0, pen.0, path.0) == gdip::Ok
        && gdip::GdipFlush(graphics.0, gdip::FlushIntentionSync) == gdip::Ok
}

pub(crate) unsafe fn draw_caption_button_icon(
    dc: HDC,
    rect: RECT,
    dpi: u32,
    color: COLORREF,
    close: bool,
) -> bool {
    let scale = dpi.max(96) as f32 / 96.0;
    scaled_icon_path_antialiased(dc, rect, color, scale, scale, |path, cx, cy, scale| {
        let half = 4.5 * scale;
        if close {
            gdip::GdipAddPathLine(path, cx - half, cy - half, cx + half, cy + half) == gdip::Ok
                && gdip::GdipStartPathFigure(path) == gdip::Ok
                && gdip::GdipAddPathLine(path, cx + half, cy - half, cx - half, cy + half)
                    == gdip::Ok
        } else {
            gdip::GdipAddPathLine(path, cx - half, cy, cx + half, cy) == gdip::Ok
        }
    })
}

fn gear_points(cx: f32, cy: f32, scale: f32) -> [gdip::PointF; 36] {
    std::array::from_fn(|index| {
        let tooth = index / 6;
        let step = index % 6;
        let angle = (tooth as f32 * 60.0 - 90.0
            + [-30.0_f32, -17.0, -12.0, 12.0, 17.0, 30.0][step])
            .to_radians();
        let radius = if step == 2 || step == 3 { 10.5 } else { 7.8 };
        let (sin, cos) = angle.sin_cos();
        gdip::PointF {
            X: cx + cos * radius * scale,
            Y: cy + sin * radius * scale,
        }
    })
}

unsafe fn settings_icon(hdc: HDC, rect: RECT, dpi: u32, color: COLORREF) {
    if icon_path_antialiased(hdc, rect, dpi, color, |path, cx, cy, scale| {
        let points = gear_points(cx, cy, scale);
        gdip::GdipAddPathLine2(path, points.as_ptr(), points.len() as i32) == gdip::Ok
            && gdip::GdipClosePathFigure(path) == gdip::Ok
            && gdip::GdipStartPathFigure(path) == gdip::Ok
            && gdip::GdipAddPathEllipse(
                path,
                cx - 3.2 * scale,
                cy - 3.2 * scale,
                6.4 * scale,
                6.4 * scale,
            ) == gdip::Ok
    }) {
        return;
    }
    let cx = (rect.left as f32 + rect.right as f32) / 2.0;
    let cy = (rect.top as f32 + rect.bottom as f32) / 2.0;
    let scale = 18.0 * dpi.max(96) as f32 / (96.0 * 24.0);
    let points = gear_points(cx, cy, scale).map(|point| POINT {
        x: point.X.round() as i32,
        y: point.Y.round() as i32,
    });
    let brush = LOGBRUSH {
        lbStyle: BS_SOLID,
        lbColor: color,
        lbHatch: 0,
    };
    let stroke = ((dpi.max(96) as u64 * 3 + 96) / 192) as u32;
    let pen = ExtCreatePen(
        (PS_GEOMETRIC | PS_SOLID | PS_ENDCAP_ROUND | PS_JOIN_ROUND) as u32,
        stroke,
        &brush,
        0,
        null(),
    );
    if pen.is_null() {
        return;
    }
    let previous_pen = SelectObject(hdc, pen);
    let previous_brush = SelectObject(hdc, GetStockObject(NULL_BRUSH));
    Polygon(hdc, points.as_ptr(), points.len() as i32);
    let hole = 3.2 * scale;
    Ellipse(
        hdc,
        (cx - hole).round() as i32,
        (cy - hole).round() as i32,
        (cx + hole).round() as i32,
        (cy + hole).round() as i32,
    );
    SelectObject(hdc, previous_brush);
    SelectObject(hdc, previous_pen);
    DeleteObject(pen);
}

// 图形改编自 Lucide focus，许可见 assets/lucide-focus-LICENSE.txt
unsafe fn picker_icon(hdc: HDC, rect: RECT, dpi: u32, color: COLORREF) {
    if !picker_icon_antialiased(hdc, rect, dpi, color) {
        picker_icon_gdi(hdc, rect, dpi, color);
    }
}

unsafe fn picker_icon_antialiased(hdc: HDC, rect: RECT, dpi: u32, color: COLORREF) -> bool {
    icon_path_antialiased(hdc, rect, dpi, color, |path, cx, cy, scale| {
        let point = |x: f32, y: f32, quarter: usize| {
            let (x, y) = match quarter {
                1 => (24.0 - y, x),
                2 => (24.0 - x, 24.0 - y),
                3 => (y, 24.0 - x),
                _ => (x, y),
            };
            gdip::PointF {
                X: cx + (x - 12.0) * scale,
                Y: cy + (y - 12.0) * scale,
            }
        };
        for quarter in 0..4 {
            let start = point(3.0, 7.0, quarter);
            let corner = point(3.0, 5.0, quarter);
            let control1 = point(3.0, 5.0 - 2.0 * 0.552_284_8, quarter);
            let control2 = point(5.0 - 2.0 * 0.552_284_8, 3.0, quarter);
            let curve_end = point(5.0, 3.0, quarter);
            let end = point(7.0, 3.0, quarter);
            if gdip::GdipStartPathFigure(path) != gdip::Ok
                || gdip::GdipAddPathLine(path, start.X, start.Y, corner.X, corner.Y) != gdip::Ok
                || gdip::GdipAddPathBezier(
                    path,
                    corner.X,
                    corner.Y,
                    control1.X,
                    control1.Y,
                    control2.X,
                    control2.Y,
                    curve_end.X,
                    curve_end.Y,
                ) != gdip::Ok
                || gdip::GdipAddPathLine(path, curve_end.X, curve_end.Y, end.X, end.Y) != gdip::Ok
            {
                return false;
            }
        }
        gdip::GdipStartPathFigure(path) == gdip::Ok
            && gdip::GdipAddPathEllipse(
                path,
                cx - 3.0 * scale,
                cy - 3.0 * scale,
                6.0 * scale,
                6.0 * scale,
            ) == gdip::Ok
    })
}

unsafe fn picker_icon_gdi(hdc: HDC, rect: RECT, dpi: u32, color: COLORREF) {
    let cx = (rect.left as f64 + rect.right as f64) / 2.0;
    let cy = (rect.top as f64 + rect.bottom as f64) / 2.0;
    let scale = 18.0 * dpi.max(96) as f64 / (96.0 * 24.0);
    let point = |x: f64, y: f64, quarter: usize| {
        let (x, y) = match quarter {
            1 => (24.0 - y, x),
            2 => (24.0 - x, 24.0 - y),
            3 => (y, 24.0 - x),
            _ => (x, y),
        };
        POINT {
            x: (cx + (x - 12.0) * scale).round() as i32,
            y: (cy + (y - 12.0) * scale).round() as i32,
        }
    };
    let brush = LOGBRUSH {
        lbStyle: BS_SOLID,
        lbColor: color,
        lbHatch: 0,
    };
    let stroke = ((dpi.max(96) as u64 * 3 + 96) / 192) as u32;
    let pen = ExtCreatePen(
        (PS_GEOMETRIC | PS_SOLID | PS_ENDCAP_ROUND | PS_JOIN_ROUND) as u32,
        stroke,
        &brush,
        0,
        null(),
    );
    if pen.is_null() {
        return;
    }
    let previous_pen = SelectObject(hdc, pen);
    let previous_brush = SelectObject(hdc, GetStockObject(NULL_BRUSH));
    if BeginPath(hdc) != 0 {
        let tangent = 0.552_284_749_830_793_6;
        let mut complete = true;
        for quarter in 0..4 {
            let start = point(3.0, 7.0, quarter);
            let corner = point(3.0, 5.0, quarter);
            let end = point(7.0, 3.0, quarter);
            let curve = [
                point(3.0, 5.0 - 2.0 * tangent, quarter),
                point(5.0 - 2.0 * tangent, 3.0, quarter),
                point(5.0, 3.0, quarter),
            ];
            complete &= MoveToEx(hdc, start.x, start.y, null_mut()) != 0;
            complete &= LineTo(hdc, corner.x, corner.y) != 0;
            complete &= PolyBezierTo(hdc, curve.as_ptr(), curve.len() as u32) != 0;
            complete &= LineTo(hdc, end.x, end.y) != 0;
        }
        let start = point(15.0, 12.0, 0);
        complete &= MoveToEx(hdc, start.x, start.y, null_mut()) != 0;
        for quarter in 0..4 {
            let curve = [
                point(15.0, 12.0 + 3.0 * tangent, quarter),
                point(12.0 + 3.0 * tangent, 15.0, quarter),
                point(12.0, 15.0, quarter),
            ];
            complete &= PolyBezierTo(hdc, curve.as_ptr(), curve.len() as u32) != 0;
        }
        complete &= CloseFigure(hdc) != 0;
        if complete && EndPath(hdc) != 0 {
            if StrokePath(hdc) == 0 {
                AbortPath(hdc);
            }
        } else {
            AbortPath(hdc);
        }
    }
    SelectObject(hdc, previous_brush);
    SelectObject(hdc, previous_pen);
    DeleteObject(pen);
}

// 图形改编自 Lucide rotate-cw，原始路径和许可见 assets/lucide-rotate-cw.svg 与对应 LICENSE
unsafe fn refresh_icon(hdc: HDC, rect: RECT, dpi: u32, color: COLORREF) {
    if !refresh_icon_antialiased(hdc, rect, dpi, color) {
        refresh_icon_gdi(hdc, rect, dpi, color);
    }
}

unsafe fn refresh_icon_antialiased(hdc: HDC, rect: RECT, dpi: u32, color: COLORREF) -> bool {
    icon_path_antialiased(hdc, rect, dpi, color, |path, cx, cy, scale| {
        let point = |x: f32, y: f32| gdip::PointF {
            X: cx + (x - 12.0) * scale,
            Y: cy + (y - 12.0) * scale,
        };
        // 保留路径和描边的亚像素精度，避免小尺寸圆弧先取整后出现锯齿
        let tangent = 9.0 * 0.552_284_8;
        let curve = [
            point(21.0, 12.0),
            point(21.0, 12.0 + tangent),
            point(12.0 + tangent, 21.0),
            point(12.0, 21.0),
            point(12.0 - tangent, 21.0),
            point(3.0, 12.0 + tangent),
            point(3.0, 12.0),
            point(3.0, 12.0 - tangent),
            point(12.0 - tangent, 3.0),
            point(12.0, 3.0),
            point(14.52, 3.0),
            point(16.93, 4.0),
            point(18.74, 5.74),
        ];
        let arrow_start = point(21.0, 3.0);
        let arrow_tip = point(21.0, 8.0);
        let arrow_end = point(16.0, 8.0);
        let curve_end = curve[curve.len() - 1];
        gdip::GdipAddPathBeziers(path, curve.as_ptr(), curve.len() as i32) == gdip::Ok
            && gdip::GdipAddPathLine(path, curve_end.X, curve_end.Y, arrow_tip.X, arrow_tip.Y)
                == gdip::Ok
            && gdip::GdipStartPathFigure(path) == gdip::Ok
            && gdip::GdipAddPathLine(path, arrow_start.X, arrow_start.Y, arrow_tip.X, arrow_tip.Y)
                == gdip::Ok
            && gdip::GdipAddPathLine(path, arrow_tip.X, arrow_tip.Y, arrow_end.X, arrow_end.Y)
                == gdip::Ok
    })
}

unsafe fn refresh_icon_gdi(hdc: HDC, rect: RECT, dpi: u32, color: COLORREF) {
    let cx = (rect.left as f64 + rect.right as f64) / 2.0;
    let cy = (rect.top as f64 + rect.bottom as f64) / 2.0;
    let scale = 18.0 * dpi.max(96) as f64 / (96.0 * 24.0);
    let point = |x: f64, y: f64| POINT {
        x: (cx + (x - 12.0) * scale).round() as i32,
        y: (cy + (y - 12.0) * scale).round() as i32,
    };
    let brush = LOGBRUSH {
        lbStyle: BS_SOLID,
        lbColor: color,
        lbHatch: 0,
    };
    let stroke = ((dpi.max(96) as u64 * 3 + 96) / 192) as u32;
    let pen = ExtCreatePen(
        (PS_GEOMETRIC | PS_SOLID | PS_ENDCAP_ROUND | PS_JOIN_ROUND) as u32,
        stroke,
        &brush,
        0,
        null(),
    );
    if pen.is_null() {
        return;
    }
    let previous_pen = SelectObject(hdc, pen);
    let previous_brush = SelectObject(hdc, GetStockObject(NULL_BRUSH));
    if BeginPath(hdc) != 0 {
        let mut complete = true;
        let start = point(21.0, 12.0);
        let tangent = 9.0 * 0.552_284_749_830_793_6;
        let curve = [
            point(21.0, 12.0 + tangent),
            point(12.0 + tangent, 21.0),
            point(12.0, 21.0),
            point(12.0 - tangent, 21.0),
            point(3.0, 12.0 + tangent),
            point(3.0, 12.0),
            point(3.0, 12.0 - tangent),
            point(12.0 - tangent, 3.0),
            point(12.0, 3.0),
            point(14.52, 3.0),
            point(16.93, 4.0),
            point(18.74, 5.74),
        ];
        complete &= MoveToEx(hdc, start.x, start.y, null_mut()) != 0;
        complete &= PolyBezierTo(hdc, curve.as_ptr(), curve.len() as u32) != 0;
        let arrow_start = point(21.0, 3.0);
        let arrow_tip = point(21.0, 8.0);
        let arrow_end = point(16.0, 8.0);
        complete &= LineTo(hdc, arrow_tip.x, arrow_tip.y) != 0;
        complete &= MoveToEx(hdc, arrow_start.x, arrow_start.y, null_mut()) != 0;
        complete &= LineTo(hdc, arrow_tip.x, arrow_tip.y) != 0;
        complete &= LineTo(hdc, arrow_end.x, arrow_end.y) != 0;
        if complete && EndPath(hdc) != 0 {
            if StrokePath(hdc) == 0 {
                AbortPath(hdc);
            }
        } else {
            AbortPath(hdc);
        }
    }
    SelectObject(hdc, previous_brush);
    SelectObject(hdc, previous_pen);
    DeleteObject(pen);
}

pub unsafe fn draw_button(item: &DRAWITEMSTRUCT, style: ButtonStyle, selected: bool) {
    if let Some(buffer) = PaintBuffer::new(item.hDC, item.rcItem) {
        let buffered_item = DRAWITEMSTRUCT {
            hDC: buffer.dc(),
            ..*item
        };
        if draw_button_content(&buffered_item, style, selected) && buffer.present(item.hDC) {
            return;
        }
    }
    draw_button_content(item, style, selected);
}

unsafe fn name_visibility_icon(dc: HDC, rect: RECT, dpi: u32, color: COLORREF, visible: bool) {
    let scale = 16.0 * dpi.max(96) as f32 / (96.0 * 24.0);
    if scaled_icon_path_antialiased(
        dc,
        rect,
        color,
        scale,
        2.0 * scale,
        |path, cx, cy, scale| {
            for direction in [-1.0, 1.0] {
                if gdip::GdipStartPathFigure(path) != gdip::Ok
                    || gdip::GdipAddPathBezier(
                        path,
                        cx - 10.0 * scale,
                        cy,
                        cx - 5.0 * scale,
                        cy + direction * 8.0 * scale,
                        cx + 5.0 * scale,
                        cy + direction * 8.0 * scale,
                        cx + 10.0 * scale,
                        cy,
                    ) != gdip::Ok
                {
                    return false;
                }
            }
            if gdip::GdipStartPathFigure(path) != gdip::Ok {
                return false;
            }
            if visible {
                gdip::GdipAddPathEllipse(
                    path,
                    cx - 3.0 * scale,
                    cy - 3.0 * scale,
                    6.0 * scale,
                    6.0 * scale,
                ) == gdip::Ok
            } else {
                gdip::GdipAddPathLine(
                    path,
                    cx - 9.0 * scale,
                    cy - 9.0 * scale,
                    cx + 9.0 * scale,
                    cy + 9.0 * scale,
                ) == gdip::Ok
            }
        },
    ) {
        return;
    }
    let Some(saved) = SavedDc::new(dc) else {
        return;
    };
    let cx = (rect.left + rect.right) as f32 / 2.0;
    let cy = (rect.top + rect.bottom) as f32 / 2.0;
    let pen = CreatePen(PS_SOLID, (2.0 * scale).round().max(1.0) as i32, color);
    if pen.is_null() {
        return;
    }
    SelectObject(dc, pen);
    SelectObject(dc, GetStockObject(NULL_BRUSH));
    let point = |x: f32, y: f32| POINT {
        x: (cx + x * scale).round() as i32,
        y: (cy + y * scale).round() as i32,
    };
    for direction in [-1.0, 1.0] {
        let curve = [
            point(-10.0, 0.0),
            point(-5.0, direction * 8.0),
            point(5.0, direction * 8.0),
            point(10.0, 0.0),
        ];
        PolyBezier(dc, curve.as_ptr(), curve.len() as u32);
    }
    if visible {
        let first = point(-3.0, -3.0);
        let last = point(3.0, 3.0);
        Ellipse(dc, first.x, first.y, last.x, last.y);
    } else {
        let first = point(-9.0, -9.0);
        let last = point(9.0, 9.0);
        MoveToEx(dc, first.x, first.y, null_mut());
        LineTo(dc, last.x, last.y);
    }
    drop(saved);
    DeleteObject(pen);
}

unsafe fn open_window_icon(dc: HDC, rect: RECT, dpi: u32, color: COLORREF) {
    let lines: [&[(f32, f32)]; 3] = [
        &[
            (-1.5, -5.5),
            (-5.5, -5.5),
            (-5.5, 5.5),
            (5.5, 5.5),
            (5.5, 1.5),
        ],
        &[(-0.5, 0.5), (6.0, -6.0)],
        &[(1.5, -6.0), (6.0, -6.0), (6.0, -1.5)],
    ];
    draw_icon_lines(dc, rect, dpi, color, &lines);
}

unsafe fn draw_icon_lines(dc: HDC, rect: RECT, dpi: u32, color: COLORREF, lines: &[&[(f32, f32)]]) {
    let scale = dpi.max(96) as f32 / 96.0;
    let stroke = 1.5 * scale;
    if scaled_icon_path_antialiased(dc, rect, color, scale, stroke, |path, cx, cy, scale| {
        for line in lines {
            if gdip::GdipStartPathFigure(path) != gdip::Ok {
                return false;
            }
            for pair in line.windows(2) {
                if gdip::GdipAddPathLine(
                    path,
                    cx + pair[0].0 * scale,
                    cy + pair[0].1 * scale,
                    cx + pair[1].0 * scale,
                    cy + pair[1].1 * scale,
                ) != gdip::Ok
                {
                    return false;
                }
            }
        }
        true
    }) {
        return;
    }
    let Some(saved) = SavedDc::new(dc) else {
        return;
    };
    let cx = (rect.left + rect.right) as f32 / 2.0;
    let cy = (rect.top + rect.bottom) as f32 / 2.0;
    let pen = CreatePen(PS_SOLID, stroke.round().max(1.0) as i32, color);
    if pen.is_null() {
        return;
    }
    SelectObject(dc, pen);
    let point = |&(x, y): &(f32, f32)| POINT {
        x: (cx + x * scale).round() as i32,
        y: (cy + y * scale).round() as i32,
    };
    for line in lines {
        let mut points = line.iter().map(point);
        if let Some(start) = points.next() {
            MoveToEx(dc, start.x, start.y, null_mut());
            for end in points {
                LineTo(dc, end.x, end.y);
            }
        }
    }
    drop(saved);
    DeleteObject(pen);
}

unsafe fn mini_mode_icon(dc: HDC, rect: RECT, dpi: u32, color: COLORREF, expand: bool) {
    let (tip, tail, wing, scale) = if expand {
        (8.0, 2.0, 3.0, 11.0 / 16.0)
    } else {
        (2.0, 8.0, 7.0, 18.0 / 24.0)
    };
    let (tip, tail, wing) = (tip * scale, tail * scale, wing * scale);
    let lines: [&[(f32, f32)]; 4] = [
        &[(-tail, tail), (-tip, tip)],
        &[(-wing, tip), (-tip, tip), (-tip, wing)],
        &[(tail, -tail), (tip, -tip)],
        &[(wing, -tip), (tip, -tip), (tip, -wing)],
    ];
    draw_icon_lines(dc, rect, dpi, color, &lines);
}

unsafe fn info_icon(
    dc: HDC,
    rect: RECT,
    dpi: u32,
    color: COLORREF,
    halo: Option<COLORREF>,
    focused: bool,
) {
    let (side, _) = checkbox_metrics(dpi, false);
    let left = rect.left + (rect.right - rect.left - side) / 2;
    let glyph = row_glyph(rect, left, side);
    if let Some(background) = halo {
        draw_rounded_surface(
            dc,
            &inset(glyph, -pixels(3, dpi)),
            side,
            background,
            focused.then_some((ACCENT, pixels(1, dpi))),
        );
    }
    draw_rounded_surface(
        dc,
        &glyph,
        (side + 1) / 2,
        SURFACE,
        Some((color, pixels(1, dpi))),
    );
    draw_icon_lines(
        dc,
        glyph,
        dpi,
        color,
        &[
            &[(0.0, -3.25), (0.0, -2.75)],
            &[(-1.0, -0.25), (0.0, -0.25), (0.0, 3.0)],
            &[(-1.2, 3.0), (1.2, 3.0)],
        ],
    );
}

unsafe fn draw_button_content(item: &DRAWITEMSTRUCT, style: ButtonStyle, selected: bool) -> bool {
    let Some(_saved) = SavedDc::new(item.hDC) else {
        return false;
    };
    let dpi = GetDpiForWindow(item.hwndItem).max(96);
    let disabled = item.itemState & (ODS_DISABLED | ODS_GRAYED) != 0;
    let pressed = item.itemState & ODS_SELECTED != 0;
    let hot = !disabled && button_hover_state(item.hwndItem) == Some(true);
    let focused = !disabled
        && BUTTON_FOCUS_CUES.get()
        && item.itemState & ODS_FOCUS != 0
        && item.itemState & ODS_NOFOCUSRECT == 0;
    if matches!(style, ButtonStyle::Topmost) {
        fill(item.hDC, &item.rcItem, BACKGROUND);
        // 置顶状态通过图钉内部填色区分，按钮底色只响应交互状态
        let background = if disabled {
            SUBTLE
        } else if pressed {
            PRESSED
        } else if hot {
            HOVER
        } else {
            SURFACE
        };
        let border = if focused { ACCENT } else { BORDER };
        draw_rounded_surface(
            item.hDC,
            &inset(item.rcItem, pixels(1, dpi)),
            pixels(5, dpi),
            background,
            Some((border, pixels(1, dpi))),
        );
        let foreground = if disabled {
            DISABLED_TEXT
        } else if selected {
            if pressed {
                ACCENT_PRESSED
            } else if hot {
                ACCENT_HOVER
            } else {
                ACCENT
            }
        } else {
            MUTED
        };
        let side = pixels(16, dpi)
            .min((item.rcItem.right - item.rcItem.left).max(0))
            .min((item.rcItem.bottom - item.rcItem.top).max(0));
        if side > 0 {
            let left = item.rcItem.left + (item.rcItem.right - item.rcItem.left - side) / 2;
            let top = item.rcItem.top + (item.rcItem.bottom - item.rcItem.top - side) / 2;
            draw_window_action_icon(
                item.hDC,
                RECT {
                    left,
                    top,
                    right: left + side,
                    bottom: top + side,
                },
                foreground,
                if selected {
                    WindowActionIcon::TopmostFilled
                } else {
                    WindowActionIcon::Topmost
                },
            );
        }
        return true;
    }
    if matches!(style, ButtonStyle::Info) {
        fill(item.hDC, &item.rcItem, BACKGROUND);
        let (foreground, halo) = if disabled {
            (DISABLED_TEXT, None)
        } else if pressed {
            (ACCENT_PRESSED, Some(PRESSED))
        } else {
            (ACCENT, (hot || focused).then_some(HOVER))
        };
        info_icon(item.hDC, item.rcItem, dpi, foreground, halo, focused);
        return true;
    }
    // 名称行使用轻量图标按钮，常态不绘制外框或选中底色
    if matches!(style, ButtonStyle::NameVisibility) {
        fill(item.hDC, &item.rcItem, BACKGROUND);
        if !disabled && (hot || pressed || focused) {
            let background = if pressed { PRESSED } else { HOVER };
            rounded(
                item.hDC,
                &inset(item.rcItem, pixels(1, dpi)),
                pixels(5, dpi),
                background,
            );
        }
        let foreground = if disabled {
            DISABLED_TEXT
        } else if hot || pressed || focused {
            ACCENT
        } else {
            MUTED
        };
        // 与相邻置顶图标一样在独立点击区域内居中
        name_visibility_icon(item.hDC, item.rcItem, dpi, foreground, selected);
        return true;
    }
    let picker = matches!(style, ButtonStyle::Picker);
    let (background, border, foreground) = if disabled {
        (SUBTLE, BORDER, DISABLED_TEXT)
    } else if matches!(style, ButtonStyle::Primary) {
        let background = if pressed {
            ACCENT_PRESSED
        } else if hot {
            ACCENT_HOVER
        } else {
            ACCENT
        };
        (background, background, SURFACE)
    } else if matches!(style, ButtonStyle::Save) {
        if pressed {
            (PRESSED, ACCENT, ACCENT_PRESSED)
        } else if hot {
            (PICKER_HOVER, ACCENT, ACCENT_HOVER)
        } else {
            (ACCENT_SOFT, PICKER_BORDER, ACCENT_HOVER)
        }
    } else if picker {
        if pressed {
            (ACCENT, ACCENT_PRESSED, SURFACE)
        } else if hot {
            (PICKER_HOVER, ACCENT, ACCENT_HOVER)
        } else {
            (ACCENT_SOFT, PICKER_BORDER, ACCENT)
        }
    } else if selected && !matches!(style, ButtonStyle::MiniMode | ButtonStyle::MiniOrientation) {
        (if pressed { PRESSED } else { ACCENT_SOFT }, ACCENT, ACCENT)
    } else if pressed {
        (PRESSED, BORDER, TEXT)
    } else if hot {
        (HOVER, BORDER, TEXT)
    } else {
        (
            SURFACE,
            BORDER,
            if matches!(
                style,
                ButtonStyle::Icon
                    | ButtonStyle::Back
                    | ButtonStyle::OpenWindow
                    | ButtonStyle::MiniMode
                    | ButtonStyle::MiniOrientation
            ) {
                MUTED
            } else {
                TEXT
            },
        )
    };
    // 沿按钮原有圆角边框提示键盘焦点，避免叠加方形虚线
    let border = if focused {
        if matches!(style, ButtonStyle::Primary) {
            ACCENT_PRESSED
        } else {
            ACCENT
        }
    } else {
        border
    };
    fill(item.hDC, &item.rcItem, BACKGROUND);
    let outline = inset(item.rcItem, pixels(1, dpi));
    draw_rounded_surface(
        item.hDC,
        &outline,
        pixels(7, dpi),
        background,
        Some((border, pixels(1, dpi))),
    );
    let face = inset(outline, pixels(1, dpi));
    let mut content = inset(face, pixels(4, dpi));
    content.top = face.top + pixels(1, dpi);
    content.bottom = face.bottom - pixels(1, dpi);
    if picker {
        picker_icon(item.hDC, item.rcItem, dpi, foreground);
    } else if matches!(style, ButtonStyle::Refresh) {
        refresh_icon(item.hDC, item.rcItem, dpi, foreground);
    } else if matches!(style, ButtonStyle::Back) {
        back_icon(item.hDC, item.rcItem, dpi, foreground);
    } else if matches!(style, ButtonStyle::OpenWindow) {
        open_window_icon(item.hDC, item.rcItem, dpi, foreground);
    } else if matches!(style, ButtonStyle::Icon) {
        settings_icon(item.hDC, item.rcItem, dpi, foreground);
    } else if matches!(style, ButtonStyle::MiniMode) {
        mini_mode_icon(item.hDC, item.rcItem, dpi, foreground, selected);
    } else if matches!(style, ButtonStyle::MiniOrientation) {
        crate::mini_orientation_icon::draw(item.hDC, item.rcItem, dpi, foreground, background);
    } else {
        let mut text = [0_u16; 128];
        let copied = GetWindowTextW(item.hwndItem, text.as_mut_ptr(), text.len() as i32);
        font_for(item.hDC, item.hwndItem);
        SetBkMode(item.hDC, TRANSPARENT as i32);
        SetTextColor(item.hDC, foreground);
        DrawTextW(
            item.hDC,
            text.as_ptr(),
            copied,
            &mut content,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
    }
    true
}

#[derive(Clone, Copy)]
struct TrackbarVisual {
    client: RECT,
    channel: RECT,
    thumb: RECT,
    dpi: u32,
    compact: bool,
    vertical: bool,
    enabled: bool,
    highlighted: bool,
}

fn trackbar_thumb_radius(thumb: RECT, dpi: u32, compact: bool, vertical: bool) -> i32 {
    let radius = pixels(if compact { 5 } else { 8 }, dpi);
    if compact && !vertical {
        radius
    } else {
        radius.min(((thumb.right - thumb.left).min(thumb.bottom - thumb.top) / 2).max(1))
    }
}

struct TrackbarProbe {
    hwnd: HWND,
    position: LPARAM,
    previous: usize,
}

impl TrackbarProbe {
    fn new(hwnd: HWND, position: LPARAM) -> Self {
        Self {
            hwnd,
            position,
            previous: TRACKBAR_PROBE.with(|probe| probe.replace(hwnd as usize)),
        }
    }
}

impl Drop for TrackbarProbe {
    fn drop(&mut self) {
        unsafe {
            // 先恢复数值和原生手柄矩形，再解除临时绘制屏蔽
            SendMessageW(self.hwnd, TBM_SETPOS, 1, self.position);
            TRACKBAR_PROBE.with(|probe| probe.set(self.previous));
            InvalidateRect(self.hwnd, null(), 0);
        }
    }
}

unsafe fn horizontal_thumb_ends(hwnd: HWND) -> Option<(RECT, RECT)> {
    if GetCapture() == hwnd {
        return None;
    }
    let position = SendMessageW(hwnd, TBM_GETPOS, 0, 0);
    let minimum = SendMessageW(hwnd, TBM_GETRANGEMIN, 0, 0);
    let maximum = SendMessageW(hwnd, TBM_GETRANGEMAX, 0, 0);
    if minimum >= maximum {
        return None;
    }
    let mut first: RECT = zeroed();
    let mut last: RECT = zeroed();
    let probe = TrackbarProbe::new(hwnd, position);
    // 原生控件只有启用重绘才刷新手柄矩形，探测期间仅屏蔽临时画面
    // 先切到最大值，确保两次取样都发生实际位置变化
    SendMessageW(hwnd, TBM_SETPOS, 1, maximum);
    SendMessageW(hwnd, TBM_SETPOS, 1, minimum);
    SendMessageW(hwnd, TBM_GETTHUMBRECT, 0, &mut first as *mut RECT as LPARAM);
    SendMessageW(hwnd, TBM_SETPOS, 1, maximum);
    SendMessageW(hwnd, TBM_GETTHUMBRECT, 0, &mut last as *mut RECT as LPARAM);
    drop(probe);
    if SendMessageW(hwnd, TBM_GETPOS, 0, 0) != position
        || first.right <= first.left
        || first.bottom <= first.top
        || last.right <= last.left
        || last.bottom <= last.top
        || first.left + first.right >= last.left + last.right
    {
        return None;
    }
    Some((first, last))
}

unsafe fn clear_trackbar_centers(hwnd: HWND) {
    RemovePropW(hwnd, TRACKBAR_FIRST_CENTER);
    RemovePropW(hwnd, TRACKBAR_LAST_CENTER);
}

pub unsafe fn align_horizontal_trackbar(hwnd: HWND, left: i32, right: i32) -> bool {
    if hwnd.is_null() || right <= left {
        return false;
    }
    let mut client: RECT = zeroed();
    let mut bounds: RECT = zeroed();
    let parent = GetParent(hwnd);
    if parent.is_null()
        || GetClientRect(hwnd, &mut client) == 0
        || GetWindowRect(hwnd, &mut bounds) == 0
        || GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & TBS_VERT != 0
    {
        return false;
    }
    let mut origin = POINT {
        x: bounds.left,
        y: bounds.top,
    };
    if ScreenToClient(parent, &mut origin) == 0 {
        return false;
    }
    let Some((mut first, mut last)) = horizontal_thumb_ends(hwnd) else {
        return false;
    };
    let dpi = GetDpiForWindow(hwnd).max(96);
    // 圆心向内预留半径，让两端圆球的外缘分别贴合组件对齐线
    let left_inset = (first.left + first.right) / 2
        - trackbar_thumb_radius(first, dpi, false, false)
        - client.left;
    let right_inset = client.right
        - (last.left + last.right) / 2
        - trackbar_thumb_radius(last, dpi, false, false);
    let x = left - left_inset;
    let width = right - left + left_inset + right_inset;
    if width <= 0 {
        return false;
    }
    if origin.x != x || bounds.right - bounds.left != width {
        if SetWindowPos(
            hwnd,
            null_mut(),
            x,
            origin.y,
            width,
            bounds.bottom - bounds.top,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOREDRAW | SWP_NOCOPYBITS,
        ) == 0
        {
            return false;
        }
        let Some(final_ends) = horizontal_thumb_ends(hwnd) else {
            return false;
        };
        (first, last) = final_ends;
    }
    // 仅保存最终尺寸下的圆心，绘制时不探测或改变滑块值
    let first_center = (first.left + first.right) / 2;
    let last_center = (last.left + last.right) / 2;
    if SetPropW(
        hwnd,
        TRACKBAR_FIRST_CENTER,
        (first_center as usize + 1) as HANDLE,
    ) == 0
        || SetPropW(
            hwnd,
            TRACKBAR_LAST_CENTER,
            (last_center as usize + 1) as HANDLE,
        ) == 0
    {
        clear_trackbar_centers(hwnd);
        return false;
    }
    true
}

pub unsafe fn install_trackbar_theme(hwnd: HWND, compact: bool) -> bool {
    SetWindowSubclass(
        hwnd,
        Some(trackbar_theme_proc),
        TRACKBAR_THEME_SUBCLASS,
        if compact { TRACKBAR_COMPACT } else { 0 },
    ) != 0
}

unsafe extern "system" fn trackbar_theme_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass: usize,
    data: usize,
) -> LRESULT {
    let probing = TRACKBAR_PROBE.with(|probe| probe.get() == hwnd as usize);
    if probing {
        match message {
            WM_PAINT => {
                let mut paint: PAINTSTRUCT = zeroed();
                BeginPaint(hwnd, &mut paint);
                EndPaint(hwnd, &paint);
                return 0;
            }
            WM_PRINTCLIENT => return 0,
            _ => {}
        }
    }
    if matches!(
        message,
        WM_SIZE
            | WM_THEMECHANGED
            | WM_DPICHANGED_AFTERPARENT
            | TBM_SETTHUMBLENGTH
            | TBM_SETRANGE
            | TBM_SETRANGEMIN
            | TBM_SETRANGEMAX
            | WM_NCDESTROY
    ) {
        clear_trackbar_centers(hwnd);
    }
    match message {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            // 绘制仅消费已有失效区，避免在合成控件树时再次触发祖先重绘
            let mut paint: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            // 隐藏滑块只消费失效区，避免残留消息覆盖同位置的可见控件
            if !dc.is_null()
                && IsRectEmpty(&paint.rcPaint) == 0
                && IsWindowVisible(hwnd) != 0
                && !paint_trackbar(hwnd, dc, data, Some(paint.rcPaint))
            {
                DefSubclassProc(hwnd, WM_PRINTCLIENT, dc as usize, PRF_CLIENT as isize);
            }
            EndPaint(hwnd, &paint);
            return 0;
        }
        WM_PRINTCLIENT => {
            // 尊重调用方的可见性约束，未指定时仍支持离屏绘制
            if lparam & PRF_CHECKVISIBLE as isize != 0 && IsWindowVisible(hwnd) == 0 {
                return 0;
            }
            if paint_trackbar(hwnd, wparam as HDC, data, None) {
                return 0;
            }
        }
        WM_NCDESTROY => {
            RemoveWindowSubclass(hwnd, Some(trackbar_theme_proc), subclass);
        }
        _ => {}
    }
    // 在原生处理状态变化前扩展失效区，使同步绘制也覆盖旧进度和光晕
    let redraw = match message {
        TBM_SETPOS | TBM_SETRANGE | TBM_SETRANGEMIN | TBM_SETRANGEMAX => wparam != 0,
        WM_MOUSEMOVE => {
            track_mouse_leave(hwnd);
            // 拖动时始终更新进度，普通移动只在手柄悬停状态改变时请求整帧重绘
            GetCapture() == hwnd || data & trackbar_thumb(hwnd).1 == 0
        }
        WM_MOUSELEAVE
        | WM_LBUTTONDOWN
        | WM_LBUTTONUP
        | WM_KEYDOWN
        | WM_KEYUP
        | WM_MOUSEWHEEL
        | WM_TIMER
        | WM_CAPTURECHANGED
        | WM_CANCELMODE
        | WM_ENABLE
        | WM_SETFOCUS
        | WM_KILLFOCUS
        | WM_UPDATEUISTATE
        | WM_SIZE
        | WM_THEMECHANGED
        | WM_DPICHANGED_AFTERPARENT
        | TBM_SETTHUMBLENGTH
        | TBM_SETPOSNOTIFY => true,
        _ => false,
    };
    if redraw && !probing && IsWindowVisible(hwnd) != 0 {
        InvalidateRect(hwnd, null(), 0);
    }
    let result = DefSubclassProc(hwnd, message, wparam, lparam);
    if data & TRACKBAR_COMPACT == 0
        && matches!(message, WM_THEMECHANGED | WM_DPICHANGED_AFTERPARENT)
        && GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & TBS_VERT == 0
    {
        // 子控件的新尺寸生效后再排队布局，避免晚到的 DPI 通知清除有效圆心
        crate::app::invalidate_main_layout(GetParent(hwnd));
    }
    result
}

unsafe fn trackbar_thumb(hwnd: HWND) -> (RECT, usize) {
    let mut thumb: RECT = zeroed();
    SendMessageW(
        hwnd,
        TBM_GETTHUMBRECT,
        0,
        (&mut thumb as *mut RECT) as LPARAM,
    );
    let mut cursor: POINT = zeroed();
    let hot = GetCursorPos(&mut cursor) != 0
        && ScreenToClient(hwnd, &mut cursor) != 0
        && PtInRect(&thumb, cursor) != 0;
    (
        thumb,
        if hot {
            TRACKBAR_THUMB_HOT
        } else {
            TRACKBAR_THUMB_COLD
        },
    )
}

unsafe fn paint_trackbar(hwnd: HWND, dc: HDC, data: usize, dirty: Option<RECT>) -> bool {
    let mut client: RECT = zeroed();
    if dc.is_null() || GetClientRect(hwnd, &mut client) == 0 {
        return false;
    }
    // 零尺寸控件无需绘制，作为已处理避免回退原生路径
    if client.right <= client.left || client.bottom <= client.top {
        return true;
    }
    let dpi = GetDpiForWindow(hwnd).max(96);
    let enabled = IsWindowEnabled(hwnd) != 0;
    let vertical = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & TBS_VERT != 0;
    let compact = data & TRACKBAR_COMPACT != 0;
    let (thumb, hover) = trackbar_thumb(hwnd);
    // 仅完整重绘后记录悬停状态，局部重绘可能未覆盖手柄，离屏打印不影响此记录
    if let Some(dirty) = dirty {
        let current = (data & TRACKBAR_COMPACT)
            | if EqualRect(&dirty, &client) != 0 {
                hover
            } else {
                0
            };
        if data != current {
            SetWindowSubclass(
                hwnd,
                Some(trackbar_theme_proc),
                TRACKBAR_THEME_SUBCLASS,
                current,
            );
        }
    }
    let mut channel: RECT = zeroed();
    SendMessageW(
        hwnd,
        TBM_GETCHANNELRECT,
        0,
        &mut channel as *mut RECT as LPARAM,
    );
    if !compact && !vertical {
        let first = GetPropW(hwnd, TRACKBAR_FIRST_CENTER) as usize;
        let last = GetPropW(hwnd, TRACKBAR_LAST_CENTER) as usize;
        if first > 0 && last > first {
            channel.left = (first - 1) as i32;
            channel.right = (last - 1) as i32;
        }
    }
    let keyboard_focus = GetFocus() == hwnd
        && SendMessageW(hwnd, WM_QUERYUISTATE, 0, 0) as u32 & UISF_HIDEFOCUS == 0;
    let visual = TrackbarVisual {
        client,
        channel,
        thumb,
        dpi,
        compact,
        vertical,
        enabled,
        highlighted: hover == TRACKBAR_THUMB_HOT || keyboard_focus || GetCapture() == hwnd,
    };
    if let Some(buffer) = PaintBuffer::new(dc, client) {
        if draw_trackbar_frame(buffer.dc(), visual) && buffer.present(dc) {
            return true;
        }
    }
    draw_trackbar_frame(dc, visual)
}

unsafe fn draw_trackbar_frame(dc: HDC, visual: TrackbarVisual) -> bool {
    let Some(_saved) = SavedDc::new(dc) else {
        return false;
    };
    let TrackbarVisual {
        client,
        mut channel,
        thumb,
        dpi,
        compact,
        vertical,
        enabled,
        highlighted,
    } = visual;
    // 背景、轨道和手柄在同一缓冲中完成，消除擦底与分项绘制造成的闪动
    fill(dc, &client, BACKGROUND);
    let cx = (thumb.left + thumb.right) / 2;
    let cy = (thumb.top + thumb.bottom) / 2;
    // 主手柄和竖向手柄不超出原生命中矩形，保持可见圆边缘可以拖动
    let radius = trackbar_thumb_radius(thumb, dpi, compact, vertical);
    let thickness = pixels(if compact { 3 } else { 4 }, dpi);
    if vertical {
        // 只取原生轨道长边，避开竖向控件返回矩形的横纵坐标差异
        let length = (channel.right - channel.left)
            .max(channel.bottom - channel.top)
            .clamp(1, client.bottom - client.top);
        channel.top = client.top + (client.bottom - client.top - length) / 2;
        channel.bottom = channel.top + length;
        channel.left = cx - thickness / 2;
        channel.right = channel.left + thickness;
    } else {
        channel.top = cy - thickness / 2;
        channel.bottom = channel.top + thickness;
    }
    rounded(dc, &channel, thickness, TRACK);
    if enabled && vertical && cy < channel.bottom {
        channel.top = cy.max(channel.top);
        rounded(dc, &channel, thickness, ACCENT);
    } else if enabled && !vertical && cx > channel.left {
        channel.right = cx.min(channel.right);
        rounded(dc, &channel, thickness, ACCENT);
    }
    let circle = RECT {
        left: cx - radius,
        top: cy - radius,
        right: cx + radius,
        bottom: cy + radius,
    };
    if enabled && highlighted {
        let halo = inset(circle, -pixels(2, dpi));
        rounded(dc, &halo, radius + pixels(2, dpi), ACCENT_SOFT);
    }
    draw_rounded_surface(
        dc,
        &circle,
        radius,
        SURFACE,
        Some((if enabled { ACCENT } else { DISABLED_TEXT }, pixels(2, dpi))),
    );
    true
}

const LIST_BADGE_SIDE: i32 = 11;

#[derive(Clone, Copy)]
pub(crate) enum WindowActionIcon {
    Hidden,
    Topmost,
    TopmostFilled,
    Container,
    Remove,
}

impl WindowActionIcon {
    // 状态标记与菜单图标共用十二单位画布，轮廓留出描边和抗锯齿所需边距
    fn lines(self) -> &'static [&'static [(f32, f32)]] {
        match self {
            Self::Hidden => &[&[(3.1, 8.9), (8.9, 3.1)]],
            Self::Topmost | Self::TopmostFilled => &[
                &[
                    (7.27, 1.19),
                    (10.81, 4.73),
                    (9.04, 5.08),
                    (7.77, 6.35),
                    (7.41, 8.83),
                    (3.17, 4.59),
                    (5.65, 4.23),
                    (6.92, 2.96),
                    (7.27, 1.19),
                ],
                &[(5.29, 6.71), (2.96, 9.04)],
            ],
            Self::Container => &[
                &[(4.5, 3.3), (4.5, 1.7), (10.3, 1.7), (10.3, 7.5), (8.7, 7.5)],
                &[(1.7, 4.5), (7.5, 4.5), (7.5, 10.3), (1.7, 10.3), (1.7, 4.5)],
            ],
            Self::Remove => &[&[(3.0, 3.0), (9.0, 9.0)], &[(9.0, 3.0), (3.0, 9.0)]],
        }
    }
}

pub(crate) unsafe fn draw_window_action_icon(
    dc: HDC,
    rect: RECT,
    color: COLORREF,
    icon: WindowActionIcon,
) {
    let scale = (rect.right - rect.left) as f32 / 12.0;
    let filled = matches!(icon, WindowActionIcon::TopmostFilled);
    if scaled_icon_path_antialiased_with_fill(
        dc,
        rect,
        color,
        scale,
        1.25 * scale,
        filled,
        |path, cx, cy, scale| {
            let point = |(x, y): (f32, f32)| (cx + (x - 6.0) * scale, cy + (y - 6.0) * scale);
            for (index, line) in icon.lines().iter().enumerate() {
                if gdip::GdipStartPathFigure(path) != gdip::Ok {
                    return false;
                }
                for segment in line.windows(2) {
                    let (x1, y1) = point(segment[0]);
                    let (x2, y2) = point(segment[1]);
                    if gdip::GdipAddPathLine(path, x1, y1, x2, y2) != gdip::Ok {
                        return false;
                    }
                }
                // 图钉主体闭合填充，针尖保留为独立线段
                if filled && index == 0 && gdip::GdipClosePathFigure(path) != gdip::Ok {
                    return false;
                }
            }
            if matches!(icon, WindowActionIcon::Hidden)
                && (gdip::GdipStartPathFigure(path) != gdip::Ok
                    || gdip::GdipAddPathEllipse(
                        path,
                        cx - 4.1 * scale,
                        cy - 4.1 * scale,
                        8.2 * scale,
                        8.2 * scale,
                    ) != gdip::Ok)
            {
                return false;
            }
            true
        },
    ) {
        return;
    }
    // GDI+ 不可用时沿用同一浮点轮廓，保持符号含义和比例
    let Some(saved) = SavedDc::new(dc) else {
        return;
    };
    let pen = CreatePen(PS_SOLID, (1.25 * scale).round().max(1.0) as i32, color);
    if pen.is_null() {
        return;
    }
    SelectObject(dc, pen);
    SelectObject(dc, GetStockObject(NULL_BRUSH));
    let point = |(x, y): (f32, f32)| POINT {
        x: (rect.left as f32 + x * scale).round() as i32,
        y: (rect.top as f32 + y * scale).round() as i32,
    };
    for (index, line) in icon.lines().iter().enumerate() {
        if filled && index == 0 {
            let points: Vec<POINT> = line.iter().copied().map(point).collect();
            SetDCBrushColor(dc, color);
            SelectObject(dc, GetStockObject(DC_BRUSH));
            Polygon(dc, points.as_ptr(), points.len() as i32);
            SelectObject(dc, GetStockObject(NULL_BRUSH));
            continue;
        }
        let start = point(line[0]);
        MoveToEx(dc, start.x, start.y, null_mut());
        for &position in &line[1..] {
            let end = point(position);
            LineTo(dc, end.x, end.y);
        }
    }
    if matches!(icon, WindowActionIcon::Hidden) {
        let first = point((1.9, 1.9));
        let last = point((10.1, 10.1));
        Ellipse(dc, first.x, first.y, last.x, last.y);
    }
    drop(saved);
    DeleteObject(pen);
}

// 返回能完整放下的 UTF-16 前缀长度，避免在代理对中间截断
unsafe fn fitting_name_prefix(dc: HDC, text: &[u16], width: i32) -> usize {
    let mut fit = 0;
    let mut extent: SIZE = zeroed();
    if width <= 0
        || GetTextExtentExPointW(
            dc,
            text.as_ptr(),
            text.len() as i32,
            width,
            &mut fit,
            null_mut(),
            &mut extent,
        ) == 0
    {
        return 0;
    }
    let end = (fit as usize).min(text.len());
    if end > 0 && (0xD800..=0xDBFF).contains(&text[end - 1]) {
        end - 1
    } else {
        end
    }
}

// Unicode 17 的 Default_Ignorable_Code_Point 不单独触发名称显示
// 测宽和绘制仍使用含这些格式字符的原始 UTF-16 前缀
fn first_visible_name_end(text: &[u16]) -> Option<usize> {
    let mut end = 0;
    for ch in char::decode_utf16(text.iter().copied()) {
        let ch = ch.unwrap_or(char::REPLACEMENT_CHARACTER);
        end += ch.len_utf16();
        let ignorable = matches!(ch as u32,
            0x00AD | 0x034F | 0x061C | 0x115F..=0x1160 | 0x17B4..=0x17B5 |
            0x180B..=0x180F | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F |
            0x3164 | 0xFE00..=0xFE0F | 0xFEFF | 0xFFA0 | 0xFFF0..=0xFFF8 |
            0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0000..=0xE0FFF);
        // 盲文空白占用字宽，但没有可见点位
        if !ch.is_whitespace() && !ch.is_control() && !ignorable && ch != '\u{2800}' {
            return Some(end);
        }
    }
    None
}

const LIST_NAME_CAPACITY: usize = 1024;
const MINI_NAME_DOTS: [u16; 3] = [b'.' as u16; 3];

unsafe fn fit_mini_icon_name(
    dc: HDC,
    text: &mut [u16; LIST_NAME_CAPACITY + 4],
    length: usize,
    width: i32,
    badge_width: i32,
) -> (usize, bool) {
    let name = &text[..length];
    let Some(first_end) = first_visible_name_end(name) else {
        return (0, false);
    };
    let mut dots: SIZE = zeroed();
    let mut first: SIZE = zeroed();
    if GetTextExtentPoint32W(
        dc,
        MINI_NAME_DOTS.as_ptr(),
        MINI_NAME_DOTS.len() as i32,
        &mut dots,
    ) == 0
        || width < dots.cx
        || GetTextExtentPoint32W(dc, name.as_ptr(), first_end as i32, &mut first) == 0
    {
        return (0, false);
    }

    // 每一档都按三个点预留空间，避免短名称跳过最后一档前缀
    let prefix_space = width - dots.cx;
    let show_badges = prefix_space >= first.cx + badge_width;
    let prefix = if prefix_space < first.cx {
        0
    } else {
        // 首字之后再为状态标记留位，标记出现时名称前缀不会缩短
        let available = (prefix_space - badge_width).max(first.cx);
        fitting_name_prefix(dc, name, available).max(first_end)
    };
    if prefix == length {
        return (length, show_badges);
    }
    let end = prefix + MINI_NAME_DOTS.len();
    text[prefix..end].copy_from_slice(&MINI_NAME_DOTS);
    (end, show_badges)
}

unsafe fn draw_list_name(draw: &NMLVCUSTOMDRAW, mini_min_width: Option<i32>) -> bool {
    let list = draw.nmcd.hdr.hwndFrom;
    let row = draw.nmcd.dwItemSpec;
    let dc = draw.nmcd.hdc;
    let mut bounds = RECT {
        left: LVIR_BOUNDS as i32,
        ..zeroed()
    };
    let column_width = SendMessageW(list, LVM_GETCOLUMNWIDTH, 0, 0) as i32;
    if column_width <= 0
        || SendMessageW(
            list,
            LVM_GETITEMRECT,
            row,
            &mut bounds as *mut RECT as LPARAM,
        ) == 0
    {
        return false;
    }
    let Some(_saved) = SavedDc::new(dc) else {
        return false;
    };
    let cell = RECT {
        right: bounds.left + column_width,
        ..bounds
    };
    match IntersectClipRect(dc, cell.left, cell.top, cell.right, cell.bottom) {
        ERROR => return false,
        NULLREGION => return true,
        _ => {}
    }
    let images = SendMessageW(list, LVM_GETIMAGELIST, LVSIL_SMALL as usize, 0) as HIMAGELIST;
    let mut item = LVITEMW {
        mask: LVIF_IMAGE | LVIF_STATE,
        iItem: row as i32,
        stateMask: LVIS_SELECTED | LVIS_CUT,
        ..zeroed()
    };
    if SendMessageW(list, LVM_GETITEMW, 0, &mut item as *mut LVITEMW as LPARAM) == 0 {
        return false;
    }
    let selected = item.state & LVIS_SELECTED != 0;
    let focused = selected && GetFocus() == list;
    let mut foreground = if selected {
        GetSysColor(if focused {
            COLOR_HIGHLIGHTTEXT
        } else {
            COLOR_BTNTEXT
        })
    } else {
        TEXT
    };
    let background = if selected {
        GetSysColor(if focused {
            COLOR_HIGHLIGHT
        } else {
            COLOR_3DFACE
        })
    } else {
        SURFACE
    };
    fill(dc, &cell, background);
    if selected {
        let theme = GetWindowTheme(list);
        if theme != 0 {
            let state = if focused {
                LISS_SELECTED
            } else {
                LISS_SELECTEDNOTFOCUS
            };
            if DrawThemeBackground(theme, dc, LVP_LISTITEM, state, &bounds, &cell) >= 0 {
                let mut themed_text = foreground;
                if GetThemeColor(
                    theme,
                    LVP_LISTITEM,
                    state,
                    TMT_TEXTCOLOR as i32,
                    &mut themed_text,
                ) >= 0
                {
                    foreground = themed_text;
                }
            }
        }
    }
    let dpi = GetDpiForWindow(list).max(96);
    let mut icon_width = 0;
    let mut icon_height = 0;
    let has_icon = images != 0
        && item.iImage >= 0
        && ImageList_GetIconSize(images, &mut icon_width, &mut icon_height) != 0;
    let gap = pixels(2, dpi);
    let side = pixels(LIST_BADGE_SIDE, dpi).min((cell.bottom - cell.top).max(1));
    let badges = window_badges(draw.nmcd.lItemlParam as usize);
    let mut badge_width = [badges.topmost, badges.container, badges.hidden]
        .into_iter()
        .filter(|enabled| *enabled)
        .count() as i32
        * (side + gap);
    // 关闭应用图标时不保留图标宽度
    let text_left = cell.left + pixels(4, dpi);
    // 横版隐藏百分比时，整列参与选中和点击，文字与标记仍使用名称的内容宽度
    let name_width = if mini_min_width.is_some()
        && crate::app::mini_horizontal_active()
        && SendMessageW(list, LVM_GETCOLUMNWIDTH, 1, 0) == 0
    {
        crate::mini_list::content_widths(column_width, dpi, images != 0)[0]
    } else {
        column_width
    };
    let name_right = cell.left + name_width - pixels(4, dpi);
    let mut content = RECT {
        left: if has_icon {
            text_left + icon_width + pixels(4, dpi)
        } else {
            text_left
        },
        right: name_right,
        ..cell
    };
    let mini_icon = mini_min_width.filter(|_| has_icon);
    let icon_only = mini_icon.is_some_and(|minimum| {
        let mut parent: RECT = zeroed();
        GetClientRect(GetParent(list), &mut parent) != 0
            && parent.right - parent.left <= pixels(minimum, dpi)
    });
    // DrawTextExW 的省略处理最多额外写入四个字符
    let mut text = [0_u16; LIST_NAME_CAPACITY + 4];
    let mut draw_length = 0;
    let mut text_flags = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX;
    if !icon_only && content.right > content.left {
        font_for(dc, list);
        let mut name = LVITEMW {
            pszText: text.as_mut_ptr(),
            cchTextMax: LIST_NAME_CAPACITY as i32,
            ..zeroed()
        };
        let length = SendMessageW(
            list,
            LVM_GETITEMTEXTW,
            row,
            &mut name as *mut LVITEMW as LPARAM,
        );
        draw_length = length.clamp(0, name.cchTextMax as isize - 1) as usize;
    }
    if mini_icon.is_some() && draw_length > 0 {
        let (visible, show_badges) = fit_mini_icon_name(
            dc,
            &mut text,
            draw_length,
            content.right - content.left,
            badge_width,
        );
        draw_length = visible;
        text[visible] = 0;
        if !show_badges {
            badge_width = 0;
        }
    } else {
        text_flags |= DT_END_ELLIPSIS | DT_MODIFYSTRING;
    }
    content.right -= badge_width;
    if has_icon {
        let x = if mini_min_width.is_some() && draw_length == 0 {
            cell.left + (column_width - icon_width) / 2
        } else {
            text_left
        };
        ImageList_Draw(
            images,
            item.iImage,
            dc,
            x,
            cell.top + (cell.bottom - cell.top - icon_height) / 2,
            ILD_TRANSPARENT
                | if item.state & LVIS_CUT != 0 {
                    ILD_BLEND50
                } else {
                    0
                },
        );
    }
    if content.right <= content.left || draw_length == 0 {
        // 窄列或空名称仍保留已绘制的原色图标，避免原生选中绘制再次覆盖
        return true;
    }
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, foreground);
    if DrawTextExW(
        dc,
        text.as_mut_ptr(),
        draw_length as i32,
        &mut content,
        text_flags,
        null(),
    ) == 0
    {
        return true;
    }
    if badge_width == 0 {
        return true;
    }
    let shown_length = text
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(draw_length);
    let mut extent: SIZE = zeroed();
    if GetTextExtentPoint32W(dc, text.as_ptr(), shown_length as i32, &mut extent) == 0 {
        return true;
    }
    // 状态符号紧贴名称末端横向排列，关闭的状态不占位
    let mut left = (content.left + extent.cx + gap).min(name_right - badge_width + gap);
    let top = cell.top + (cell.bottom - cell.top - side) / 2;
    for (enabled, icon) in [
        (badges.topmost, WindowActionIcon::Topmost),
        (badges.container, WindowActionIcon::Container),
        (badges.hidden, WindowActionIcon::Hidden),
    ] {
        if enabled {
            draw_window_action_icon(
                dc,
                RECT {
                    left,
                    top,
                    right: left + side,
                    bottom: top + side,
                },
                foreground,
                icon,
            );
            left += side + gap;
        }
    }
    true
}

pub unsafe fn draw_list(draw: &mut NMLVCUSTOMDRAW, mini_min_width: Option<i32>) -> LRESULT {
    match draw.nmcd.dwDrawStage {
        CDDS_PREPAINT => CDRF_NOTIFYITEMDRAW as LRESULT,
        CDDS_ITEMPREPAINT => {
            let state = SendMessageW(
                draw.nmcd.hdr.hwndFrom,
                LVM_GETITEMSTATE,
                draw.nmcd.dwItemSpec,
                LVIS_SELECTED as LPARAM,
            ) as u32;
            let notify_subitems = CDRF_NOTIFYSUBITEMDRAW;
            if state & LVIS_SELECTED != 0 {
                return notify_subitems as LRESULT;
            }
            draw.clrText = TEXT;
            draw.clrTextBk = SURFACE;
            (CDRF_NEWFONT | notify_subitems) as LRESULT
        }
        stage if stage == CDDS_ITEMPREPAINT | CDDS_SUBITEM && draw.iSubItem == 0 => {
            if draw_list_name(draw, mini_min_width) {
                CDRF_SKIPDEFAULT as LRESULT
            } else {
                CDRF_DODEFAULT as LRESULT
            }
        }
        _ => CDRF_DODEFAULT as LRESULT,
    }
}

pub unsafe fn draw_header(draw: &NMCUSTOMDRAW) -> LRESULT {
    if draw.dwDrawStage == CDDS_PREPAINT {
        return CDRF_NOTIFYITEMDRAW as LRESULT;
    }
    if draw.dwDrawStage != CDDS_ITEMPREPAINT {
        return CDRF_DODEFAULT as LRESULT;
    }
    let Some(_saved) = SavedDc::new(draw.hdc) else {
        return CDRF_DODEFAULT as LRESULT;
    };
    let hwnd = draw.hdr.hwndFrom;
    let dpi = GetDpiForWindow(hwnd).max(96);
    let mut text = [0_u16; 256];
    let mut item = HDITEMW {
        mask: HDI_TEXT | HDI_FORMAT,
        pszText: text.as_mut_ptr(),
        cchTextMax: text.len() as i32,
        ..zeroed()
    };
    if SendMessageW(
        hwnd,
        HDM_GETITEMW,
        draw.dwItemSpec,
        (&mut item as *mut HDITEMW) as LPARAM,
    ) == 0
    {
        return CDRF_DODEFAULT as LRESULT;
    }
    fill(draw.hdc, &draw.rc, SUBTLE);
    let separator = RECT {
        top: draw.rc.bottom - pixels(1, dpi),
        ..draw.rc
    };
    fill(draw.hdc, &separator, BORDER);
    let mut content = draw.rc;
    content.left += pixels(8, dpi);
    content.right -= pixels(8, dpi);
    font_for(draw.hdc, hwnd);
    SetBkMode(draw.hdc, TRANSPARENT as i32);
    SetTextColor(draw.hdc, MUTED);
    let align = if item.fmt & HDF_RIGHT != 0 {
        DT_RIGHT
    } else if item.fmt & HDF_CENTER != 0 {
        DT_CENTER
    } else {
        DT_LEFT
    };
    DrawTextW(
        draw.hdc,
        text.as_ptr(),
        -1,
        &mut content,
        align | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
    CDRF_SKIPDEFAULT as LRESULT
}

#[cfg(test)]
mod rendering_tests {
    use super::*;
    use std::sync::Mutex;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetGuiResources, GR_GDIOBJECTS,
    };

    // 所有画布均为内存 DIB，不创建窗口或获取桌面 DC
    static GDI_TEST_LOCK: Mutex<()> = Mutex::new(());
    const SENTINEL: COLORREF = rgb(217, 31, 183);

    #[test]
    fn first_visible_name_includes_leading_format_marks_in_its_prefix() {
        for (title, end) in [
            ("\u{200E}A", Some(2)),
            ("\u{200B}中", Some(2)),
            ("\u{2800}中", Some(2)),
            ("\u{2800}", None),
            (" \u{2066}😀", Some(4)),
            ("\u{FEFF}\u{E0100}", None),
        ] {
            let text: Vec<_> = title.encode_utf16().collect();
            assert_eq!(first_visible_name_end(&text), end);
        }
    }

    #[test]
    fn widening_mini_name_reveals_each_prefix_before_the_full_name() {
        let _serial = GDI_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        unsafe {
            let canvas = Canvas::new(1, 1, SURFACE);
            for badge_width in [0, 24] {
                for (name, expected) in [
                    ("abc", &["", "...", "a...", "ab...", "abc"][..]),
                    ("a", &["", "...", "a"][..]),
                    ("中文", &["", "...", "中...", "中文"][..]),
                    ("😀b", &["", "...", "😀...", "😀b"][..]),
                    ("\u{2800}", &[""][..]),
                ] {
                    let title: Vec<_> = name.encode_utf16().collect();
                    let mut stages = Vec::new();
                    for width in 0..=200 {
                        let mut text = [0; LIST_NAME_CAPACITY + 4];
                        text[..title.len()].copy_from_slice(&title);
                        let (end, _) = fit_mini_icon_name(
                            canvas.dc,
                            &mut text,
                            title.len(),
                            width,
                            badge_width,
                        );
                        let shown = String::from_utf16(&text[..end]).unwrap();
                        if stages.last() != Some(&shown) {
                            stages.push(shown);
                        }
                    }
                    assert_eq!(stages, expected);
                }
            }
        }
    }

    struct Canvas {
        dc: HDC,
        bitmap: HBITMAP,
        previous_bitmap: HGDIOBJ,
        bits: *mut u32,
        width: i32,
        height: i32,
    }

    impl Canvas {
        unsafe fn new(width: i32, height: i32, background: COLORREF) -> Self {
            assert!(width > 0 && height > 0);
            let dc = CreateCompatibleDC(null_mut());
            assert!(!dc.is_null(), "CreateCompatibleDC failed");
            let mut canvas = Self {
                dc,
                bitmap: null_mut(),
                previous_bitmap: null_mut(),
                bits: null_mut(),
                width,
                height,
            };
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..zeroed()
                },
                ..zeroed()
            };
            let mut bits = null_mut();
            canvas.bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            assert!(!canvas.bitmap.is_null(), "CreateDIBSection failed");
            assert!(!bits.is_null(), "DIB pixels are missing");
            canvas.bits = bits.cast();
            canvas.previous_bitmap = SelectObject(dc, canvas.bitmap);
            assert!(!canvas.previous_bitmap.is_null(), "SelectObject failed");
            fill(dc, &canvas.rect(), background);
            canvas
        }

        fn rect(&self) -> RECT {
            RECT {
                left: 0,
                top: 0,
                right: self.width,
                bottom: self.height,
            }
        }

        unsafe fn pixels(&self) -> Vec<u32> {
            assert_ne!(GdiFlush(), 0, "GDI drawing did not finish");
            std::slice::from_raw_parts(self.bits, (self.width * self.height) as usize)
                .iter()
                .map(|pixel| pixel & 0x00ff_ffff)
                .collect()
        }
    }

    impl Drop for Canvas {
        fn drop(&mut self) {
            unsafe {
                if !self.previous_bitmap.is_null() {
                    SelectObject(self.dc, self.previous_bitmap);
                }
                if !self.bitmap.is_null() {
                    DeleteObject(self.bitmap);
                }
                DeleteDC(self.dc);
            }
        }
    }

    unsafe fn title_sample(dpi: u32, title: &str) -> (Canvas, i32) {
        title_sample_with_face(dpi, title, windows_sys::core::w!("Microsoft YaHei UI"))
    }

    unsafe fn title_sample_with_face(dpi: u32, title: &str, face: *const u16) -> (Canvas, i32) {
        let width = pixels(140, dpi);
        let canvas = Canvas::new(width, pixels(32, dpi), SENTINEL);
        let font = CreateFontW(
            -pixels(20, dpi),
            0,
            0,
            0,
            FW_SEMIBOLD as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_TT_ONLY_PRECIS as u32,
            0,
            CLEARTYPE_QUALITY as u32,
            (DEFAULT_PITCH | FF_DONTCARE) as u32,
            face,
        );
        assert!(!font.is_null());
        let text: Vec<_> = title.encode_utf16().collect();
        let mut size = SIZE::default();
        let previous = SelectObject(canvas.dc, font);
        GetTextExtentPoint32W(canvas.dc, text.as_ptr(), 1, &mut size);
        SelectObject(canvas.dc, previous);
        settings_title::paint(canvas.dc, canvas.rect(), font, &text);
        assert_ne!(DeleteObject(font), 0);
        (canvas, size.cx)
    }

    #[test]
    fn settings_title_ink_stays_aligned_across_dpi_changes() {
        let _serial = GDI_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let _graphics = GdiPlusSession::new().expect("GDI+ startup failed");
        unsafe {
            for dpi in [96, 120, 144, 168, 192, 216, 240, 288, 384, 96] {
                let (canvas, advance) = title_sample(dpi, "设置");
                let mut spans = [(canvas.height, -1); 2];
                for (i, pixel) in canvas.pixels().into_iter().enumerate() {
                    // 以主要笔画为准，不把抗锯齿产生的浅色边缘算入高度
                    let luminance =
                        54 * (pixel >> 16) + 183 * ((pixel >> 8) & 255) + 19 * (pixel & 255);
                    if luminance < 128 * 256 {
                        let x = i as i32 % canvas.width;
                        let y = i as i32 / canvas.width;
                        let span = &mut spans[usize::from(x >= advance)];
                        span.0 = span.0.min(y);
                        span.1 = span.1.max(y);
                    }
                }
                let height = spans[0].1 - spans[0].0 + 1;
                assert!(
                    height >= pixels(16, dpi) && height <= pixels(21, dpi),
                    "{dpi}: {spans:?}"
                );
                assert_eq!(spans[0], spans[1], "{dpi} DPI");
                println!("{dpi} DPI: {spans:?}, height={height}");
            }
        }
    }

    #[test]
    fn settings_title_english_keeps_native_rendering_and_chinese_has_fallback() {
        let _serial = GDI_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        unsafe {
            let english = title_sample(96, "Settings").0.pixels();
            let native = title_sample(96, "设置").0.pixels();
            let latin = windows_sys::core::w!("Arial");
            let substitute = title_sample_with_face(96, "设置", latin).0.pixels();
            assert!(english.iter().any(|&p| p != dib_color(BACKGROUND)));
            assert!(native.iter().any(|&p| p != dib_color(BACKGROUND)));
            let _graphics = GdiPlusSession::new().expect("GDI+ startup failed");
            assert!(english == title_sample(96, "Settings").0.pixels());
            assert!(native != title_sample(96, "设置").0.pixels());
            assert!(substitute == title_sample_with_face(96, "设置", latin).0.pixels());
        }
    }

    fn dib_color(color: COLORREF) -> u32 {
        ((color & 0xff) << 16) | (color & 0xff00) | ((color >> 16) & 0xff)
    }

    fn inside(rect: RECT, x: i32, y: i32) -> bool {
        x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
    }

    fn trackbar_visual(length: i32, dpi: u32, vertical: bool, compact: bool) -> TrackbarVisual {
        let side = pixels(32, dpi);
        let length = pixels(length, dpi);
        let half = pixels(9, dpi);
        let center = length / 3;
        let (client, thumb, channel) = if vertical {
            (
                RECT {
                    right: side,
                    bottom: length,
                    ..unsafe { zeroed() }
                },
                RECT {
                    left: side / 2 - half,
                    top: center - half,
                    right: side / 2 + half,
                    bottom: center + half,
                },
                RECT {
                    left: 0,
                    top: 0,
                    right: length - pixels(20, dpi),
                    bottom: pixels(4, dpi),
                },
            )
        } else {
            (
                RECT {
                    right: length,
                    bottom: side,
                    ..unsafe { zeroed() }
                },
                RECT {
                    left: center - half,
                    top: side / 2 - half,
                    right: center + half,
                    bottom: side / 2 + half,
                },
                RECT {
                    left: pixels(10, dpi),
                    top: 0,
                    right: length - pixels(10, dpi),
                    bottom: pixels(4, dpi),
                },
            )
        };
        TrackbarVisual {
            client,
            thumb,
            channel,
            dpi,
            vertical,
            compact,
            enabled: true,
            highlighted: true,
        }
    }

    #[test]
    fn trackbar_resize_replaces_old_thumb_and_background_in_one_buffer() {
        let _serial = GDI_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        unsafe {
            for dpi in [96, 144, 192] {
                for vertical in [false, true] {
                    for compact in [false, true] {
                        let canvas = Canvas::new(pixels(240, dpi), pixels(240, dpi), SENTINEL);
                        for length in [220, 80, 150, 220] {
                            let mut visual = trackbar_visual(length, dpi, vertical, compact);
                            visual.enabled = length != 80;
                            let reference = Canvas::new(canvas.width, canvas.height, SENTINEL);
                            assert!(draw_trackbar_frame(reference.dc, visual));
                            {
                                let buffer = PaintBuffer::new(canvas.dc, visual.client)
                                    .expect("buffer creation failed");
                                assert!(draw_trackbar_frame(buffer.dc(), visual));
                                assert!(buffer.present(canvas.dc));
                            }
                            let actual = canvas.pixels();
                            let expected = reference.pixels();
                            for y in visual.client.top..visual.client.bottom {
                                for x in visual.client.left..visual.client.right {
                                    let index = (y * canvas.width + x) as usize;
                                    assert_ne!(
                                        actual[index],
                                        dib_color(SENTINEL),
                                        "unpainted slider pixel"
                                    );
                                    assert_eq!(
                                        actual[index], expected[index],
                                        "old thumb or channel remained at ({x}, {y})"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn trackbar_partial_updates_reconstruct_the_same_complete_frame() {
        let _serial = GDI_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        unsafe {
            for vertical in [false, true] {
                let visual = trackbar_visual(160, 144, vertical, false);
                let reference = Canvas::new(240, 240, SENTINEL);
                let partial = Canvas::new(240, 240, SENTINEL);
                assert!(draw_trackbar_frame(reference.dc, visual));
                let middle = visual.client.right / 2;
                for clip in [
                    RECT {
                        right: middle,
                        ..visual.client
                    },
                    RECT {
                        left: middle,
                        ..visual.client
                    },
                ] {
                    let _saved = SavedDc::new(partial.dc).expect("SaveDC failed");
                    assert_ne!(
                        IntersectClipRect(partial.dc, clip.left, clip.top, clip.right, clip.bottom),
                        ERROR
                    );
                    let buffer = PaintBuffer::new(partial.dc, visual.client)
                        .expect("buffer creation failed");
                    assert!(draw_trackbar_frame(buffer.dc(), visual));
                    assert!(buffer.present(partial.dc));
                }
                assert_eq!(partial.pixels(), reference.pixels());
            }
        }
    }

    const BUTTON_STYLES: [(&str, ButtonStyle); 13] = [
        ("picker", ButtonStyle::Picker),
        ("refresh", ButtonStyle::Refresh),
        ("eye", ButtonStyle::NameVisibility),
        ("info", ButtonStyle::Info),
        ("save", ButtonStyle::Save),
        ("topmost", ButtonStyle::Topmost),
        ("mini", ButtonStyle::MiniMode),
        ("mini orientation", ButtonStyle::MiniOrientation),
        ("back", ButtonStyle::Back),
        ("open window", ButtonStyle::OpenWindow),
        ("primary", ButtonStyle::Primary),
        ("secondary", ButtonStyle::Secondary),
        ("settings", ButtonStyle::Icon),
    ];

    #[test]
    fn mouse_focus_preserves_button_appearance_and_keyboard_focus_is_visible() {
        let _serial = GDI_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let _graphics = GdiPlusSession::new().expect("GDI+ startup failed");
        let render = |style, selected, state, cues| unsafe {
            let canvas = Canvas::new(32, 32, SENTINEL);
            let item = DRAWITEMSTRUCT {
                CtlType: ODT_BUTTON,
                itemAction: ODA_DRAWENTIRE,
                itemState: state,
                hDC: canvas.dc,
                rcItem: canvas.rect(),
                ..zeroed()
            };
            let previous = BUTTON_FOCUS_CUES.replace(cues);
            draw_button(&item, style, selected);
            BUTTON_FOCUS_CUES.set(previous);
            canvas.pixels()
        };
        for (name, style) in BUTTON_STYLES {
            for selected in [false, true] {
                let idle = render(style, selected, 0, true);
                assert!(
                    render(style, selected, ODS_FOCUS, false) == idle,
                    "{name}: mouse"
                );
                assert!(
                    render(style, selected, ODS_FOCUS | ODS_NOFOCUSRECT, true) == idle,
                    "{name}: hidden"
                );
                if !selected {
                    assert!(
                        render(style, false, ODS_FOCUS, true) != idle,
                        "{name}: keyboard"
                    );
                }
            }
        }
        // 图钉与横竖切换按钮在同一排，键盘聚焦时顶部直线段应同色
        let top_edge = 32 + 16;
        assert_eq!(
            render(ButtonStyle::Topmost, true, ODS_FOCUS, true)[top_edge],
            render(ButtonStyle::MiniOrientation, false, ODS_FOCUS, true)[top_edge]
        );
    }

    #[test]
    fn all_button_styles_match_direct_drawing_after_repeated_resizing() {
        let _serial = GDI_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let _graphics = GdiPlusSession::new().expect("GDI+ startup failed");
        unsafe {
            for (name, style) in BUTTON_STYLES {
                for size in [32, 24, 44, 32] {
                    for state in [0, ODS_DISABLED, ODS_SELECTED] {
                        let reference = Canvas::new(80, 72, SENTINEL);
                        let buffered = Canvas::new(80, 72, SENTINEL);
                        let rect = RECT {
                            left: 13,
                            top: 9,
                            right: 13 + size,
                            bottom: 9 + size,
                        };
                        let item = DRAWITEMSTRUCT {
                            CtlType: ODT_BUTTON,
                            itemAction: ODA_DRAWENTIRE,
                            itemState: state,
                            hDC: reference.dc,
                            rcItem: rect,
                            ..zeroed()
                        };
                        assert!(draw_button_content(&item, style, true));
                        let item = DRAWITEMSTRUCT {
                            hDC: buffered.dc,
                            ..item
                        };
                        draw_button(&item, style, true);
                        let expected = reference.pixels();
                        assert_eq!(
                            buffered.pixels(),
                            expected,
                            "{name}, size={size}, state={state}"
                        );
                        let mut ink = 0;
                        for y in 0..reference.height {
                            for x in 0..reference.width {
                                let pixel = expected[(y * reference.width + x) as usize];
                                if inside(rect, x, y) {
                                    assert_ne!(
                                        pixel,
                                        dib_color(SENTINEL),
                                        "unpainted {name} at ({x}, {y})"
                                    );
                                    ink += usize::from(pixel != dib_color(BACKGROUND));
                                } else {
                                    assert_eq!(
                                        pixel,
                                        dib_color(SENTINEL),
                                        "{name} painted outside its bounds"
                                    );
                                }
                            }
                        }
                        assert!(ink > 0, "{name} disappeared");
                    }
                }
            }
        }
    }

    #[test]
    fn partial_button_repaints_reconstruct_the_complete_image() {
        let _serial = GDI_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let _graphics = GdiPlusSession::new().expect("GDI+ startup failed");
        unsafe {
            for style in [
                ButtonStyle::Picker,
                ButtonStyle::Refresh,
                ButtonStyle::Icon,
                ButtonStyle::MiniMode,
            ] {
                let reference = Canvas::new(64, 56, SENTINEL);
                let partial = Canvas::new(64, 56, SENTINEL);
                let rect = RECT {
                    left: 11,
                    top: 7,
                    right: 43,
                    bottom: 39,
                };
                let item = DRAWITEMSTRUCT {
                    CtlType: ODT_BUTTON,
                    itemAction: ODA_DRAWENTIRE,
                    hDC: reference.dc,
                    rcItem: rect,
                    ..zeroed()
                };
                draw_button(&item, style, false);
                let item = DRAWITEMSTRUCT {
                    hDC: partial.dc,
                    ..item
                };
                for clip in [RECT { right: 27, ..rect }, RECT { left: 27, ..rect }] {
                    let _saved = SavedDc::new(partial.dc).expect("SaveDC failed");
                    assert_ne!(
                        IntersectClipRect(partial.dc, clip.left, clip.top, clip.right, clip.bottom),
                        ERROR
                    );
                    draw_button(&item, style, false);
                }
                assert_eq!(partial.pixels(), reference.pixels());
            }
        }
    }

    #[test]
    fn scrollbar_matches_direct_drawing_in_an_offset_gutter() {
        let _serial = GDI_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let _graphics = GdiPlusSession::new().expect("GDI+ startup failed");
        unsafe {
            let reference = Canvas::new(96, 120, SENTINEL);
            let partial = Canvas::new(96, 120, SENTINEL);
            let gutter = RECT {
                left: 70,
                top: 9,
                right: 88,
                bottom: 109,
            };
            let buffer = PaintBuffer::new(partial.dc, gutter).expect("buffer creation failed");
            for dc in [reference.dc, buffer.dc()] {
                fill(dc, &gutter, BACKGROUND);
                draw_scrollbar(dc, inset(gutter, 2), 24, 46, 144, true, true);
            }
            assert!(buffer.present(partial.dc));
            assert_eq!(partial.pixels(), reference.pixels());
        }
    }

    #[test]
    fn paint_buffer_preserves_client_clip_with_nonzero_dirty_origin() {
        let _serial = GDI_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        unsafe {
            let canvas = Canvas::new(64, 48, SENTINEL);
            let dirty = RECT {
                left: 7,
                top: 5,
                right: 57,
                bottom: 43,
            };
            let client = RECT {
                left: 12,
                top: 13,
                right: 52,
                bottom: 38,
            };
            let marker = RECT {
                left: 10,
                top: 7,
                right: 20,
                bottom: 11,
            };
            let _saved = SavedDc::new(canvas.dc).expect("SaveDC failed");
            assert_ne!(
                ExcludeClipRect(
                    canvas.dc,
                    client.left,
                    client.top,
                    client.right,
                    client.bottom
                ),
                ERROR
            );
            {
                let buffer = PaintBuffer::new(canvas.dc, dirty).expect("buffer creation failed");
                fill(buffer.dc(), &dirty, BACKGROUND);
                fill(buffer.dc(), &marker, ACCENT);
                assert!(buffer.present(canvas.dc));
            }
            assert_eq!(
                GetCurrentObject(canvas.dc, OBJ_BITMAP as u32),
                canvas.bitmap
            );
            let pixels = canvas.pixels();
            for y in 0..canvas.height {
                for x in 0..canvas.width {
                    let expected = if !inside(dirty, x, y) || inside(client, x, y) {
                        SENTINEL
                    } else if inside(marker, x, y) {
                        ACCENT
                    } else {
                        BACKGROUND
                    };
                    assert_eq!(
                        pixels[(y * canvas.width + x) as usize],
                        dib_color(expected),
                        "at ({x}, {y})"
                    );
                }
            }
        }
    }

    #[test]
    fn paint_buffer_resize_sequence_repaints_edges_and_releases_gdi_objects() {
        let _serial = GDI_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        unsafe {
            let canvas = Canvas::new(80, 60, SENTINEL);
            // 预热兼容位图路径后再检查重复扩缩时的资源数
            drop(PaintBuffer::new(canvas.dc, canvas.rect()).expect("buffer creation failed"));
            assert_ne!(GdiFlush(), 0);
            let baseline = GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS);
            assert!(baseline > 0, "GDI resource query failed");
            for &(width, height) in [(72, 52), (24, 20), (61, 43), (38, 29)]
                .iter()
                .cycle()
                .take(32)
            {
                fill(canvas.dc, &canvas.rect(), SENTINEL);
                let bounds = RECT {
                    left: 0,
                    top: 0,
                    right: width,
                    bottom: height,
                };
                {
                    let buffer =
                        PaintBuffer::new(canvas.dc, bounds).expect("buffer creation failed");
                    fill(buffer.dc(), &bounds, BACKGROUND);
                    fill(
                        buffer.dc(),
                        &RECT {
                            left: width - 1,
                            ..bounds
                        },
                        ACCENT,
                    );
                    fill(
                        buffer.dc(),
                        &RECT {
                            top: height - 1,
                            ..bounds
                        },
                        TEXT,
                    );
                    assert!(buffer.present(canvas.dc));
                }
                let pixels = canvas.pixels();
                for y in 0..canvas.height {
                    for x in 0..canvas.width {
                        let expected = if !inside(bounds, x, y) {
                            SENTINEL
                        } else if y == height - 1 {
                            TEXT
                        } else if x == width - 1 {
                            ACCENT
                        } else {
                            BACKGROUND
                        };
                        assert_eq!(
                            pixels[(y * canvas.width + x) as usize],
                            dib_color(expected),
                            "size {width}x{height}, at ({x}, {y})"
                        );
                    }
                }
            }
            assert_eq!(
                GetCurrentObject(canvas.dc, OBJ_BITMAP as u32),
                canvas.bitmap
            );
            assert_eq!(
                GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS),
                baseline,
                "repeated buffer allocation leaked GDI objects"
            );
        }
    }

    #[test]
    fn mini_toolbar_icons_are_distinct_in_both_renderers() {
        let _serial = GDI_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        for antialiased in [false, true] {
            let _graphics =
                antialiased.then(|| GdiPlusSession::new().expect("GDI+ startup failed"));
            for dpi in [96, 120, 144, 168, 192] {
                let face = if dpi == 120 || dpi == 168 {
                    HOVER
                } else {
                    BACKGROUND
                };
                let mut rendered = Vec::new();
                for expand in [None, Some(true), Some(false)] {
                    unsafe {
                        let canvas = Canvas::new(40, 40, face);
                        match expand {
                            None => crate::mini_orientation_icon::draw(
                                canvas.dc,
                                canvas.rect(),
                                dpi,
                                TEXT,
                                face,
                            ),
                            Some(expand) => {
                                mini_mode_icon(canvas.dc, canvas.rect(), dpi, TEXT, expand)
                            }
                        }
                        let pixels = canvas.pixels();
                        let mut ink = pixels
                            .iter()
                            .copied()
                            .filter(|&pixel| pixel != dib_color(face));
                        assert!(ink.clone().next().is_some());
                        if expand.is_none() && face == HOVER {
                            assert!(!pixels.contains(&dib_color(BACKGROUND)));
                        }
                        assert_eq!(
                            ink.any(|pixel| pixel != dib_color(TEXT)),
                            expand.is_none() || antialiased
                        );
                        assert!(
                            !rendered.contains(&pixels),
                            "identical toolbar icons at {dpi} DPI"
                        );
                        rendered.push(pixels);
                    }
                }
            }
        }
    }

    #[test]
    fn caption_icons_match_when_buffer_origin_is_nonzero() {
        let _serial = GDI_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let _graphics = GdiPlusSession::new().expect("GDI+ startup failed");
        unsafe {
            let rect = RECT {
                left: 17,
                top: 11,
                right: 49,
                bottom: 43,
            };
            for dpi in [96, 144, 192] {
                for close in [false, true] {
                    let reference = Canvas::new(64, 56, BACKGROUND);
                    let buffered = Canvas::new(64, 56, BACKGROUND);
                    assert!(draw_caption_button_icon(
                        reference.dc,
                        rect,
                        dpi,
                        TEXT,
                        close
                    ));
                    {
                        let buffer =
                            PaintBuffer::new(buffered.dc, rect).expect("buffer creation failed");
                        fill(buffer.dc(), &rect, BACKGROUND);
                        assert!(draw_caption_button_icon(
                            buffer.dc(),
                            rect,
                            dpi,
                            TEXT,
                            close
                        ));
                        assert!(buffer.present(buffered.dc));
                    }
                    let expected = reference.pixels();
                    assert!(
                        expected.iter().any(|&pixel| pixel != dib_color(BACKGROUND)),
                        "the reference icon is empty"
                    );
                    assert_eq!(buffered.pixels(), expected, "dpi={dpi}, close={close}");
                }
            }
        }
    }

    #[test]
    fn caption_icon_partial_clip_preserves_pixels_outside_clip() {
        let _serial = GDI_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let _graphics = GdiPlusSession::new().expect("GDI+ startup failed");
        unsafe {
            let reference = Canvas::new(64, 48, BACKGROUND);
            let clipped = Canvas::new(64, 48, BACKGROUND);
            let rect = RECT {
                left: 20,
                top: 8,
                right: 44,
                bottom: 32,
            };
            let clip = RECT { right: 32, ..rect };
            assert!(draw_caption_button_icon(
                reference.dc,
                rect,
                144,
                TEXT,
                true
            ));
            {
                let _saved = SavedDc::new(clipped.dc).expect("SaveDC failed");
                assert_ne!(
                    IntersectClipRect(clipped.dc, clip.left, clip.top, clip.right, clip.bottom),
                    ERROR
                );
                assert!(draw_caption_button_icon(clipped.dc, rect, 144, TEXT, true));
            }
            let reference_pixels = reference.pixels();
            let clipped_pixels = clipped.pixels();
            let mut visible_ink = 0;
            for y in 0..clipped.height {
                for x in 0..clipped.width {
                    let index = (y * clipped.width + x) as usize;
                    let expected = if inside(clip, x, y) {
                        reference_pixels[index]
                    } else {
                        dib_color(BACKGROUND)
                    };
                    visible_ink += usize::from(expected != dib_color(BACKGROUND));
                    assert_eq!(clipped_pixels[index], expected, "at ({x}, {y})");
                }
            }
            assert!(visible_ink > 0, "the clipped icon is empty");
        }
    }
}
