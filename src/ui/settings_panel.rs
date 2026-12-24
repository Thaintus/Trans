use std::cell::Cell;
use std::marker::PhantomData;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::config::localization::tr;
use crate::ui::theme::{self, pixels};

pub const SCROLL_CHANGED: u32 = WM_APP + 4;
const LAYOUT_NOTICE: u32 = WM_APP + 51;
const CHILD_SUBCLASS: usize = 0x5452_5350;
pub const HEADER_HEIGHT: i32 = 28;
pub const MAX_GENERAL_ROWS: usize = 6;
pub const OPTION_PITCH: i32 = 28;
const HEADER_GAP: i32 = 6;
const SECTION_GAP: i32 = 8;
const SCROLL_LINE: i32 = 24;
const SCROLL_GUTTER: i32 = 12;

// 标题、分组边框、子控件和滚动范围共用同一套逻辑坐标
#[derive(Clone, Copy)]
pub struct Section {
    pub header: i32,
    pub top: i32,
    pub bottom: i32,
}

impl Section {
    const fn new(header: i32, height: i32) -> Self {
        let top = header + HEADER_HEIGHT + HEADER_GAP;
        Self {
            header,
            top,
            bottom: top + height,
        }
    }
}

struct ScrollGeometry {
    top: i32,
    bottom: i32,
    thumb_top: i32,
    thumb_height: i32,
    travel: i32,
}

struct PanelState {
    hwnd: Cell<HWND>,
    parent: HWND,
    dpi: Cell<u32>,
    general_rows: Cell<usize>,
    bounds: Cell<Option<[i32; 4]>>,
    width: Cell<i32>,
    height: Cell<i32>,
    offset: Cell<i32>,
    applied_offset: Cell<i32>,
    wheel_remainder: Cell<i32>,
    scrollbar_hovered: Cell<bool>,
    tracking_mouse: Cell<bool>,
    drag_anchor: Cell<Option<i32>>,
    updating_metrics: Cell<bool>,
    notice_pending: Cell<bool>,
}

impl PanelState {
    fn sections(&self) -> [Section; 5] {
        let general = Section::new(0, 64 + self.general_rows.get() as i32 * OPTION_PITCH);
        let transparency = Section::new(general.bottom + SECTION_GAP, 52);
        let shortcut = Section::new(transparency.bottom + SECTION_GAP, 56);
        let presets = Section::new(shortcut.bottom + SECTION_GAP, 74);
        let about = Section::new(presets.bottom + SECTION_GAP, 68);
        [general, transparency, shortcut, presets, about]
    }

    fn content_height(&self) -> i32 {
        let [.., about] = self.sections();
        pixels(about.bottom + 4, self.dpi.get())
    }

    fn max_offset(&self) -> i32 {
        (self.content_height() - self.height.get()).max(0)
    }

    fn content_width(&self) -> i32 {
        let gutter = if self.max_offset() > 0 {
            pixels(SCROLL_GUTTER, self.dpi.get())
        } else {
            0
        };
        (self.width.get() - gutter).max(0)
    }

    fn scroll_geometry(&self) -> Option<ScrollGeometry> {
        if self.max_offset() == 0 || self.width.get() <= 0 || self.height.get() <= 0 {
            return None;
        }
        let margin = pixels(4, self.dpi.get()).min(self.height.get() / 2);
        let top = margin;
        let bottom = self.height.get() - margin;
        let track_height = bottom - top;
        if track_height <= 0 {
            return None;
        }
        let content = self.content_height();
        let thumb_height = ((track_height as i64 * self.height.get() as i64 / content as i64)
            as i32)
            .max(pixels(32, self.dpi.get()))
            .min(track_height);
        let travel = track_height - thumb_height;
        let thumb_top =
            top + (self.offset.get() as i64 * travel as i64 / self.max_offset() as i64) as i32;
        Some(ScrollGeometry {
            top,
            bottom,
            thumb_top,
            thumb_height,
            travel,
        })
    }

    fn scrollbar_hit(&self, x: i32, y: i32) -> bool {
        self.max_offset() > 0
            && x >= self.content_width()
            && x < self.width.get()
            && y >= 0
            && y < self.height.get()
    }

    unsafe fn invalidate_scrollbar(&self) {
        if self.hwnd.get().is_null() {
            return;
        }
        let rect = RECT {
            left: self.content_width(),
            top: 0,
            right: self.width.get(),
            bottom: self.height.get(),
        };
        InvalidateRect(self.hwnd.get(), &rect, 0);
    }

    unsafe fn set_hovered(&self, hovered: bool) {
        if self.scrollbar_hovered.replace(hovered) != hovered {
            self.invalidate_scrollbar();
        }
    }

    unsafe fn end_drag(&self) {
        if self.drag_anchor.take().is_some() {
            if GetCapture() == self.hwnd.get() {
                ReleaseCapture();
            }
            self.invalidate_scrollbar();
        }
    }

    unsafe fn mouse_move(&self, x: i32, y: i32) {
        if !self.tracking_mouse.get() {
            let mut tracking = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd.get(),
                dwHoverTime: 0,
            };
            self.tracking_mouse.set(TrackMouseEvent(&mut tracking) != 0);
        }
        self.set_hovered(self.scrollbar_hit(x, y));
        if let Some(anchor) = self.drag_anchor.get() {
            if GetCapture() != self.hwnd.get() {
                self.end_drag();
                return;
            }
            if let Some(geometry) = self.scroll_geometry() {
                if geometry.travel > 0 {
                    let position = y
                        .saturating_sub(geometry.top)
                        .saturating_sub(anchor)
                        .clamp(0, geometry.travel);
                    let requested = ((position as i64 * self.max_offset() as i64
                        + geometry.travel as i64 / 2)
                        / geometry.travel as i64) as i32;
                    self.set_offset(requested);
                }
            }
        }
    }

    unsafe fn mouse_down(&self, x: i32, y: i32) -> bool {
        if !self.scrollbar_hit(x, y) {
            return false;
        }
        let Some(geometry) = self.scroll_geometry() else {
            return false;
        };
        self.set_hovered(true);
        if y >= geometry.thumb_top && y < geometry.thumb_top + geometry.thumb_height {
            if geometry.travel > 0 {
                self.drag_anchor.set(Some(y - geometry.thumb_top));
                SetCapture(self.hwnd.get());
                if GetCapture() != self.hwnd.get() {
                    self.drag_anchor.set(None);
                }
                self.invalidate_scrollbar();
            }
        } else {
            let line = pixels(SCROLL_LINE, self.dpi.get());
            let page = (self.height.get() - line).max(line);
            let requested = if y < geometry.thumb_top {
                self.offset.get().saturating_sub(page)
            } else {
                self.offset.get().saturating_add(page)
            };
            self.set_offset(requested);
        }
        true
    }

    fn set_dpi(&self, dpi: u32) -> bool {
        let dpi = dpi.max(96);
        let previous = self.dpi.replace(dpi);
        if previous == dpi {
            return false;
        }
        self.offset.set(
            ((self.offset.get() as i64 * dpi as i64 + previous as i64 / 2) / previous as i64)
                as i32,
        );
        true
    }

    unsafe fn request_layout(&self) {
        let hwnd = self.hwnd.get();
        if !hwnd.is_null()
            && !self.notice_pending.replace(true)
            && PostMessageW(hwnd, LAYOUT_NOTICE, 0, 0) == 0
        {
            self.notice_pending.set(false);
        }
    }

    unsafe fn sync_metrics(&self) {
        let hwnd = self.hwnd.get();
        if hwnd.is_null() || self.updating_metrics.replace(true) {
            return;
        }
        let mut rect: RECT = zeroed();
        if GetClientRect(hwnd, &mut rect) == 0 {
            self.updating_metrics.set(false);
            return;
        }
        let previous = (self.width.get(), self.height.get(), self.offset.get());
        let height = (rect.bottom - rect.top).max(0);
        self.width.set((rect.right - rect.left).max(0));
        self.height.set(height);
        self.offset
            .set(self.offset.get().clamp(0, self.max_offset()));
        if (previous.0, previous.1) != (self.width.get(), self.height.get()) {
            self.end_drag();
        }
        if self.max_offset() == 0 {
            self.end_drag();
            self.scrollbar_hovered.set(false);
        }
        self.updating_metrics.set(false);
        if previous != (self.width.get(), self.height.get(), self.offset.get()) {
            InvalidateRect(hwnd, null(), 0);
            self.request_layout();
        }
    }

    unsafe fn set_offset(&self, requested: i32) {
        let offset = requested.clamp(0, self.max_offset());
        if offset == self.offset.replace(offset) {
            return;
        }
        self.invalidate_scrollbar();
        // 控件统一由应用重新布局，避免直接滚动后与已缓存的控件坐标不一致
        self.request_layout();
    }

    unsafe fn vertical_scroll(&self, command: i32) {
        let offset = self.offset.get();
        let line = pixels(SCROLL_LINE, self.dpi.get());
        let page = (self.height.get() - line).max(line);
        let requested = match command {
            SB_LINEUP => offset.saturating_sub(line),
            SB_LINEDOWN => offset.saturating_add(line),
            SB_PAGEUP => offset.saturating_sub(page),
            SB_PAGEDOWN => offset.saturating_add(page),
            SB_TOP => 0,
            SB_BOTTOM => self.max_offset(),
            _ => return,
        };
        self.set_offset(requested);
    }

    unsafe fn mouse_wheel(&self, wparam: WPARAM) {
        let Some((steps, lines)) = theme::wheel_scroll(&self.wheel_remainder, wparam) else {
            return;
        };
        let distance = if lines == u32::MAX {
            self.height.get().max(1)
        } else {
            pixels(SCROLL_LINE, self.dpi.get()).saturating_mul(lines.min(i32::MAX as u32) as i32)
        };
        self.set_offset(
            self.offset
                .get()
                .saturating_sub(steps.saturating_mul(distance)),
        );
    }

    unsafe fn ensure_visible(&self, child: HWND) {
        let height = self.height.get();
        if height <= 0 || self.max_offset() == 0 {
            return;
        }
        let mut rect: RECT = zeroed();
        if GetWindowRect(child, &mut rect) == 0 {
            return;
        }
        MapWindowPoints(
            null_mut(),
            self.hwnd.get(),
            (&mut rect as *mut RECT).cast(),
            2,
        );
        let margin = pixels(4, self.dpi.get());
        // 子项尚未完成异步布局时，用已应用的偏移还原内容坐标
        let content_top = rect.top.saturating_add(self.applied_offset.get());
        let content_bottom = rect.bottom.saturating_add(self.applied_offset.get());
        let offset = self.offset.get();
        let requested = if content_top < offset.saturating_add(margin) {
            content_top.saturating_sub(margin)
        } else if content_bottom > offset.saturating_add(height - margin) {
            content_bottom.saturating_sub(height - margin)
        } else {
            return;
        };
        self.set_offset(requested);
    }

    unsafe fn draw(&self, dc: HDC, rect: &RECT) {
        FillRect(dc, rect, GetStockObject(WHITE_BRUSH));
        let dpi = self.dpi.get();
        let offset = self.applied_offset.get();
        let content_width = self.content_width();
        let sections = self.sections();
        for group in sections {
            let header = pixels(group.header, dpi) - offset;
            let top = pixels(group.top, dpi) - offset;
            let bottom = pixels(group.bottom, dpi) - offset;
            // 保留边缘一像素的抗锯齿余量，滚动条单独重绘时跳过所有分组
            if rect.left >= content_width || rect.bottom < header || rect.top > bottom {
                continue;
            }
            if rect.top < top {
                let center = header + pixels(HEADER_HEIGHT, dpi) / 2;
                theme::draw_rounded_surface(
                    dc,
                    &RECT {
                        left: 1,
                        top: center - pixels(7, dpi),
                        right: 1 + pixels(3, dpi),
                        bottom: center + pixels(7, dpi),
                    },
                    pixels(2, dpi),
                    theme::ACCENT,
                    None,
                );
            }
            if rect.bottom < top {
                continue;
            }
            theme::draw_rounded_surface(
                dc,
                &RECT {
                    left: 1,
                    top,
                    right: content_width - 1,
                    bottom,
                },
                pixels(8, dpi),
                theme::BACKGROUND,
                Some((theme::BORDER, 1)),
            );
        }
        let divider = pixels(sections[0].top + 50, dpi) - offset;
        if rect.top <= divider && divider < rect.bottom && rect.left < content_width {
            let inset = pixels(12, dpi);
            SetDCBrushColor(dc, theme::BORDER);
            FillRect(
                dc,
                &RECT {
                    left: inset,
                    top: divider,
                    right: content_width - inset,
                    bottom: divider + 1,
                },
                GetStockObject(DC_BRUSH),
            );
        }
        if rect.right <= content_width {
            return;
        }
        if let Some(geometry) = self.scroll_geometry() {
            theme::draw_scrollbar(
                dc,
                RECT {
                    left: content_width,
                    top: geometry.top,
                    right: self.width.get(),
                    bottom: geometry.bottom,
                },
                geometry.thumb_top,
                geometry.thumb_height,
                dpi,
                self.scrollbar_hovered.get(),
                self.drag_anchor.get().is_some(),
            );
        }
    }
}

pub struct SettingsPanel {
    state: Box<PanelState>,
    _thread: PhantomData<*mut ()>,
}

impl SettingsPanel {
    pub unsafe fn new(parent: HWND) -> Result<Self, String> {
        let class_name = windows_sys::core::w!("Trans.SettingsPanel.v1");
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(panel_proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class_name,
            ..zeroed()
        };
        if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(format!(
                "{} {}",
                tr(
                    "无法初始化设置滚动区域，Windows 错误码",
                    "Cannot initialize the settings scroll area; Windows error"
                ),
                GetLastError()
            ));
        }
        let mut state = Box::new(PanelState {
            hwnd: Cell::new(null_mut()),
            parent,
            dpi: Cell::new(GetDpiForWindow(parent).max(96)),
            general_rows: Cell::new(MAX_GENERAL_ROWS),
            bounds: Cell::new(None),
            width: Cell::new(0),
            height: Cell::new(0),
            offset: Cell::new(0),
            applied_offset: Cell::new(0),
            wheel_remainder: Cell::new(0),
            scrollbar_hovered: Cell::new(false),
            tracking_mouse: Cell::new(false),
            drag_anchor: Cell::new(None),
            updating_metrics: Cell::new(false),
            notice_pending: Cell::new(false),
        });
        let hwnd = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            class_name,
            null(),
            WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            0,
            0,
            0,
            0,
            parent,
            null_mut(),
            instance,
            (&mut *state as *mut PanelState).cast(),
        );
        if hwnd.is_null() {
            return Err(format!(
                "{} {}",
                tr(
                    "无法创建设置滚动区域，Windows 错误码",
                    "Cannot create the settings scroll area; Windows error"
                ),
                GetLastError()
            ));
        }
        Ok(Self {
            state,
            _thread: PhantomData,
        })
    }

    pub fn hwnd(&self) -> HWND {
        self.state.hwnd.get()
    }

    pub unsafe fn set_bounds(&self, bounds: [i32; 4], dpi: u32, general_rows: usize) -> bool {
        let hwnd = self.hwnd();
        if hwnd.is_null() || IsWindow(hwnd) == 0 {
            return false;
        }
        let dpi_changed = self.state.set_dpi(dpi);
        let rows_changed = self.state.general_rows.replace(general_rows) != general_rows;
        if dpi_changed || rows_changed {
            self.state.end_drag();
        }
        let positioned = if self.state.bounds.get() == Some(bounds) {
            true
        } else {
            let [x, y, width, height] = bounds;
            let positioned = SetWindowPos(
                hwnd,
                null_mut(),
                x,
                y,
                width.max(0),
                height.max(0),
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW,
            ) != 0;
            if positioned {
                self.state.bounds.set(Some(bounds));
            }
            positioned
        };
        self.state.sync_metrics();
        if dpi_changed {
            self.state.request_layout();
        }
        positioned
    }

    pub unsafe fn client_width(&self) -> i32 {
        self.state.content_width()
    }

    pub fn sections(&self) -> [Section; 5] {
        self.state.sections()
    }

    pub fn scroll_offset(&self) -> i32 {
        self.state.offset.get()
    }

    pub fn layout_is_current(&self) -> bool {
        self.state.applied_offset.get() == self.state.offset.get()
    }

    pub fn commit_layout(&self, applied_offset: i32) {
        // 仅在该轮子项位置全部应用后记录，保留与实际 HWND 几何一致的偏移
        self.state.applied_offset.set(applied_offset);
    }

    pub unsafe fn show(&self, visible: bool) {
        let hwnd = self.hwnd();
        if hwnd.is_null() {
            return;
        }
        if visible {
            self.state.sync_metrics();
        } else {
            self.state.end_drag();
            self.state.set_hovered(false);
            self.state.tracking_mouse.set(false);
        }
        ShowWindow(hwnd, if visible { SW_SHOWNA } else { SW_HIDE });
    }

    pub unsafe fn install_child(&self, child: HWND) -> bool {
        !child.is_null()
            && GetParent(child) == self.hwnd()
            && SetWindowSubclass(
                child,
                Some(child_proc),
                CHILD_SUBCLASS,
                (&*self.state as *const PanelState) as usize,
            ) != 0
    }
}

impl Drop for SettingsPanel {
    fn drop(&mut self) {
        let hwnd = self.hwnd();
        if !hwnd.is_null() {
            // Box 保持到窗口及所有子项销毁后，再释放子类过程引用的状态
            unsafe { DestroyWindow(hwnd) };
        }
    }
}

unsafe extern "system" fn panel_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCCREATE {
        let create = &*(lparam as *const CREATESTRUCTW);
        let state = create.lpCreateParams as *const PanelState;
        if state.is_null() {
            return 0;
        }
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);
        (*state).hwnd.set(hwnd);
    }
    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const PanelState;
    if state_ptr.is_null() {
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }
    let state = &*state_ptr;
    match message {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut paint: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            if !dc.is_null() && IsRectEmpty(&paint.rcPaint) == 0 {
                // 缓冲只覆盖失效区域，保留客户区坐标和目标 DC 的子控件剪裁
                if let Some(buffer) = theme::PaintBuffer::new(dc, paint.rcPaint) {
                    state.draw(buffer.dc(), &paint.rcPaint);
                    if !buffer.present(dc) {
                        state.draw(dc, &paint.rcPaint);
                    }
                } else {
                    state.draw(dc, &paint.rcPaint);
                }
            }
            EndPaint(hwnd, &paint);
            0
        }
        WM_SIZE => {
            state.sync_metrics();
            0
        }
        WM_DPICHANGED_AFTERPARENT => {
            if state.set_dpi(GetDpiForWindow(hwnd)) {
                state.end_drag();
            }
            state.sync_metrics();
            state.request_layout();
            0
        }
        WM_VSCROLL if lparam == 0 => {
            state.vertical_scroll((wparam & 0xffff) as i32);
            0
        }
        WM_MOUSEWHEEL => {
            state.mouse_wheel(wparam);
            0
        }
        WM_MOUSEMOVE => {
            state.mouse_move(
                lparam as u16 as i16 as i32,
                (lparam >> 16) as u16 as i16 as i32,
            );
            0
        }
        WM_MOUSELEAVE => {
            state.tracking_mouse.set(false);
            state.set_hovered(false);
            0
        }
        WM_LBUTTONDOWN => {
            if state.mouse_down(
                lparam as u16 as i16 as i32,
                (lparam >> 16) as u16 as i16 as i32,
            ) {
                0
            } else {
                DefWindowProcW(hwnd, message, wparam, lparam)
            }
        }
        WM_LBUTTONUP => {
            if state.drag_anchor.get().is_some() {
                state.mouse_move(
                    lparam as u16 as i16 as i32,
                    (lparam >> 16) as u16 as i16 as i32,
                );
            }
            state.end_drag();
            state.set_hovered(state.scrollbar_hit(
                lparam as u16 as i16 as i32,
                (lparam >> 16) as u16 as i16 as i32,
            ));
            0
        }
        WM_CAPTURECHANGED => {
            state.drag_anchor.set(None);
            state.set_hovered(false);
            state.invalidate_scrollbar();
            0
        }
        WM_CANCELMODE => {
            state.end_drag();
            state.set_hovered(false);
            0
        }
        WM_SHOWWINDOW if wparam == 0 => {
            state.end_drag();
            state.set_hovered(false);
            state.tracking_mouse.set(false);
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
        LAYOUT_NOTICE => {
            state.notice_pending.set(false);
            PostMessageW(state.parent, SCROLL_CHANGED, 0, 0);
            0
        }
        WM_COMMAND | WM_NOTIFY | WM_DRAWITEM | WM_MEASUREITEM | WM_CTLCOLORSTATIC
        | WM_CTLCOLOREDIT | WM_CTLCOLORBTN | WM_CTLCOLORLISTBOX | WM_CTLCOLORSCROLLBAR
        | WM_CTLCOLORDLG | WM_CTLCOLORMSGBOX | WM_HSCROLL | WM_VSCROLL => {
            SendMessageW(state.parent, message, wparam, lparam)
        }
        WM_NCDESTROY => {
            state.end_drag();
            state.hwnd.set(null_mut());
            state.notice_pending.set(false);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

unsafe extern "system" fn child_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    if message == WM_NCDESTROY {
        RemoveWindowSubclass(hwnd, Some(child_proc), CHILD_SUBCLASS);
        return DefSubclassProc(hwnd, message, wparam, lparam);
    }
    let state = &*(data as *const PanelState);
    if message == WM_MOUSEWHEEL {
        // 每次只交给容器处理，避免原生过程继续向父窗口冒泡而滚动两次
        state.mouse_wheel(wparam);
        return 0;
    }
    let result = DefSubclassProc(hwnd, message, wparam, lparam);
    if message == WM_SETFOCUS {
        state.ensure_visible(hwnd);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    // 仅构造内存状态，不注册窗口或访问桌面
    fn panel() -> SettingsPanel {
        SettingsPanel {
            state: Box::new(PanelState {
                hwnd: Cell::new(null_mut()),
                parent: null_mut(),
                dpi: Cell::new(96),
                general_rows: Cell::new(MAX_GENERAL_ROWS),
                bounds: Cell::new(None),
                width: Cell::new(320),
                height: Cell::new(200),
                offset: Cell::new(0),
                applied_offset: Cell::new(0),
                wheel_remainder: Cell::new(0),
                scrollbar_hovered: Cell::new(false),
                tracking_mouse: Cell::new(false),
                drag_anchor: Cell::new(None),
                updating_metrics: Cell::new(false),
                notice_pending: Cell::new(false),
            }),
            _thread: PhantomData,
        }
    }

    #[test]
    fn collapsing_a_row_moves_following_sections_and_reclaims_the_scroll_gutter() {
        let panel = panel();
        let expanded = panel.sections();
        let height = panel.state.content_height();
        panel.state.height.set(height - OPTION_PITCH);
        assert_eq!(panel.state.max_offset(), OPTION_PITCH);
        assert!(panel.state.scroll_geometry().is_some());
        let width = panel.state.content_width();

        panel.state.general_rows.set(MAX_GENERAL_ROWS - 1);
        let collapsed = panel.sections();
        assert_eq!(collapsed[0].top, expanded[0].top);
        assert_eq!(collapsed[0].bottom, expanded[0].bottom - OPTION_PITCH);
        for (before, after) in expanded.iter().zip(&collapsed).skip(1) {
            assert_eq!(after.header, before.header - OPTION_PITCH);
            assert_eq!(after.bottom, before.bottom - OPTION_PITCH);
        }
        assert_eq!(panel.state.max_offset(), 0);
        assert!(panel.state.scroll_geometry().is_none());
        assert_eq!(panel.state.content_width(), width + SCROLL_GUTTER);
    }

    #[test]
    fn committed_layout_consumes_an_already_queued_resize_notice() {
        let panel = panel();
        panel.state.notice_pending.set(true);
        panel.state.offset.set(80);
        assert!(!panel.layout_is_current());

        panel.commit_layout(panel.scroll_offset());
        assert!(panel.layout_is_current());
        assert!(panel.state.notice_pending.get());
    }

    #[test]
    fn scrolling_after_commit_or_a_stale_commit_still_requires_layout() {
        let panel = panel();
        panel.state.offset.set(120);
        assert!(!panel.layout_is_current());
        panel.commit_layout(120);
        assert!(panel.layout_is_current());

        panel.state.offset.set(144);
        panel.commit_layout(120);
        assert!(!panel.layout_is_current());
        panel.commit_layout(144);
        assert!(panel.layout_is_current());
    }

    #[test]
    fn offset_clamped_after_growing_viewport_requires_a_new_commit() {
        let panel = panel();
        panel.state.offset.set(300);
        panel.commit_layout(300);
        assert!(panel.layout_is_current());

        panel.state.height.set(panel.state.content_height());
        panel
            .state
            .offset
            .set(panel.scroll_offset().clamp(0, panel.state.max_offset()));
        assert_eq!(panel.scroll_offset(), 0);
        assert!(!panel.layout_is_current());
        panel.commit_layout(0);
        assert!(panel.layout_is_current());
    }
}
