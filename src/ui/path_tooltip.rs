use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::ptr::{copy_nonoverlapping, null, null_mut};

use windows_sys::core::w;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::UI::Controls::{WM_MOUSEHOVER, WM_MOUSELEAVE};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, GetKeyState, IsWindowEnabled, TrackMouseEvent, TME_CANCEL, TME_HOVER, TME_LEAVE,
    TRACKMOUSEEVENT, VK_TAB,
};
use windows_sys::Win32::UI::Shell::{
    DefSubclassProc, GetWindowSubclass, RemoveWindowSubclass, SetWindowSubclass,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::config::localization::tr;
use crate::platform::autostart;
use crate::ui::theme::{pixels, SavedDc};
use crate::ui::tooltip_surface::{self, PAD_X, PAD_Y, SHADOW, TAIL};

const HOVER_MS: u32 = 300;
const FEEDBACK_MS: u32 = 1200;
const TAB_TIMER: usize = 0x5452_5041;
const HOVER_PENDING: usize = 1;
const WAIT_FOR_LEAVE: usize = 2;

pub struct PathTooltip {
    button: HWND,
    tip: HWND,
}

impl PathTooltip {
    pub unsafe fn install(button: HWND) -> Result<Self, String> {
        // 独立的无焦点窗口可以跨过主窗边缘，鼠标消息仍发给下方控件
        let tip = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST,
            w!("STATIC"),
            null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            GetAncestor(button, GA_ROOT),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        let tooltip = Self { button, tip };
        if tip.is_null() || SetWindowSubclass(button, Some(button_proc), tip as usize, 0) == 0 {
            return Err(tr("无法初始化路径提示", "Cannot initialize the path tooltip").into());
        }
        Ok(tooltip)
    }

    pub unsafe fn hide(&self) -> bool {
        hide(self.button, self.tip)
    }

    pub unsafe fn copy_path(&self) {
        let owner = GetAncestor(self.button, GA_ROOT);
        if !active(self.button, owner) {
            return;
        }
        let copied = current_path().is_some_and(|path| copy_text(owner, &path));
        if !active(self.button, owner) {
            return;
        }
        KillTimer(self.button, TAB_TIMER);
        let message = if copied {
            tr("已复制", "Copied")
        } else {
            tr("复制失败，请重试", "Could not copy. Try again.")
        };
        let text: Vec<u16> = message.encode_utf16().collect();
        if !show(self.button, self.tip, &text)
            || SetTimer(self.button, self.tip as usize, FEEDBACK_MS, None) == 0
        {
            self.hide();
        }
    }
}

impl Drop for PathTooltip {
    fn drop(&mut self) {
        unsafe {
            if self.tip.is_null() {
                return;
            }
            if IsWindow(self.button) != 0 {
                KillTimer(self.button, TAB_TIMER);
                KillTimer(self.button, self.tip as usize);
                RemoveWindowSubclass(self.button, Some(button_proc), self.tip as usize);
            }
            if IsWindow(self.tip) != 0 {
                DestroyWindow(self.tip);
            }
        }
    }
}

fn current_path() -> Option<Vec<u16>> {
    autostart::current_exe()
        .ok()
        .map(|p| p.as_os_str().encode_wide().collect())
}

// 在打开剪贴板前准备好完整路径，写入成功后内存归系统所有
unsafe fn copy_text(owner: HWND, text: &[u16]) -> bool {
    let memory = GlobalAlloc(GMEM_MOVEABLE, (text.len() + 1) * size_of::<u16>());
    if memory.is_null() {
        return false;
    }
    let target = GlobalLock(memory).cast::<u16>();
    if target.is_null() {
        GlobalFree(memory);
        return false;
    }
    copy_nonoverlapping(text.as_ptr(), target, text.len());
    *target.add(text.len()) = 0;
    GlobalUnlock(memory);
    if OpenClipboard(owner) != 0 {
        let copied =
            EmptyClipboard() != 0 && !SetClipboardData(u32::from(CF_UNICODETEXT), memory).is_null();
        CloseClipboard();
        if copied {
            return true;
        }
    }
    GlobalFree(memory);
    false
}

unsafe fn active(button: HWND, owner: HWND) -> bool {
    IsWindowVisible(button) != 0
        && IsWindowEnabled(button) != 0
        && IsIconic(owner) == 0
        && GetForegroundWindow() == owner
}

unsafe fn hide(button: HWND, tip: HWND) -> bool {
    if IsWindowVisible(tip) == 0 {
        return false;
    }
    // 按 Esc 收起键盘提示后，忽略已经在队列中的悬停通知
    let mut state = 0;
    if GetWindowSubclass(button, Some(button_proc), tip as usize, &mut state) != 0
        && state == HOVER_PENDING
    {
        SetWindowSubclass(button, Some(button_proc), tip as usize, WAIT_FOR_LEAVE);
        track_hover(button, TME_CANCEL | TME_HOVER);
    }
    KillTimer(button, TAB_TIMER);
    KillTimer(button, tip as usize);
    ShowWindow(tip, SW_HIDE);
    true
}

unsafe fn track_hover(button: HWND, flags: u32) -> bool {
    let mut request = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: flags,
        hwndTrack: button,
        dwHoverTime: HOVER_MS,
    };
    TrackMouseEvent(&mut request) != 0
}

unsafe extern "system" fn button_proc(
    button: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    tracking: usize,
) -> LRESULT {
    let tip = id as HWND;
    match message {
        WM_MOUSEMOVE if tracking == 0 => {
            // 先让通用按钮样式登记离开事件，再追加一次悬停跟踪
            let result = DefSubclassProc(button, message, wparam, lparam);
            if track_hover(button, TME_HOVER | TME_LEAVE) {
                SetWindowSubclass(button, Some(button_proc), id, HOVER_PENDING);
            }
            return result;
        }
        WM_SETFOCUS if GetKeyState(VK_TAB as i32) < 0 => {
            // 给设置面板留出将焦点控件滚入视口的时间
            SetTimer(button, TAB_TIMER, HOVER_MS, None);
        }
        WM_MOUSEHOVER | WM_TIMER if message == WM_MOUSEHOVER || wparam == TAB_TIMER => {
            let mut point = POINT::default();
            let requested = if message == WM_MOUSEHOVER {
                if tracking != HOVER_PENDING {
                    return 0;
                }
                SetWindowSubclass(button, Some(button_proc), id, WAIT_FOR_LEAVE);
                GetCursorPos(&mut point) != 0 && WindowFromPoint(point) == button
            } else {
                KillTimer(button, TAB_TIMER);
                GetFocus() == button
            };
            if requested
                && IsWindowVisible(tip) == 0
                && active(button, GetAncestor(button, GA_ROOT))
            {
                if let Some(path) = current_path() {
                    show(button, tip, &path);
                }
            }
            return 0;
        }
        WM_MOUSELEAVE => {
            SetWindowSubclass(button, Some(button_proc), id, 0);
            hide(button, tip);
        }
        WM_KILLFOCUS | WM_CANCELMODE => {
            KillTimer(button, TAB_TIMER);
            hide(button, tip);
        }
        WM_TIMER if wparam == id => {
            KillTimer(button, id);
            hide(button, tip);
            return 0;
        }
        WM_NCDESTROY => {
            RemoveWindowSubclass(button, Some(button_proc), id);
        }
        _ => {}
    }
    DefSubclassProc(button, message, wparam, lparam)
}

fn horizontal_padding(dpi: u32) -> i32 {
    2 * (pixels(SHADOW, dpi) + pixels(PAD_X, dpi)) + pixels(TAIL, dpi)
}

// 只受当前显示器的工作区限制，优先向右，右侧不够时选较宽的一侧
fn placement(anchor: RECT, work: RECT, dpi: u32, text: SIZE) -> Option<(RECT, bool)> {
    let shadow = pixels(SHADOW, dpi);
    let padding_x = horizontal_padding(dpi);
    let padding_y = 2 * (shadow + pixels(PAD_Y, dpi));
    let right_start = (anchor.right - shadow).max(work.left);
    let left_end = (anchor.left + shadow).min(work.right);
    let right_room = work.right - right_start;
    let left_room = left_end - work.left;
    let natural_width = text.cx + padding_x;
    let point_left = natural_width <= right_room || right_room >= left_room;
    let width = natural_width.min(if point_left { right_room } else { left_room });
    let height = (text.cy + padding_y).min(work.bottom - work.top);
    if width <= padding_x || height <= padding_y {
        return None;
    }
    let left = if point_left {
        right_start
    } else {
        left_end - width
    };
    let top = (anchor.top + (anchor.bottom - anchor.top - height).div_euclid(2))
        .clamp(work.top, work.bottom - height);
    Some((
        RECT {
            left,
            top,
            right: left + width,
            bottom: top + height,
        },
        point_left,
    ))
}

unsafe fn show(button: HWND, tip: HWND, text: &[u16]) -> bool {
    let mut anchor = RECT::default();
    let mut panel = RECT::default();
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetWindowRect(button, &mut anchor) == 0
        || GetWindowRect(GetParent(button), &mut panel) == 0
        || anchor.bottom <= panel.top
        || anchor.top >= panel.bottom
        || GetMonitorInfoW(
            MonitorFromRect(&anchor, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        ) == 0
    {
        return false;
    }
    let dc = GetDC(button);
    if dc.is_null() {
        return false;
    }
    let font = SendMessageW(button, WM_GETFONT, 0, 0) as HFONT;
    let dpi = GetDpiForWindow(button).max(96);
    let drawn = SavedDc::new(dc).is_some_and(|_saved| {
        if !font.is_null() {
            SelectObject(dc, font);
        }
        let mut size = SIZE::default();
        if GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut size) == 0 {
            return false;
        }
        let Some((bounds, point_left)) = placement(anchor, monitor.rcWork, dpi, size) else {
            return false;
        };
        let max_width = bounds.right - bounds.left - horizontal_padding(dpi);
        if size.cx <= max_width {
            return tooltip_surface::render(
                tip,
                bounds,
                dpi,
                font,
                text,
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
                point_left,
            );
        }
        // 连续的英文目录名可能没有空格，按实际字宽折行，保留原始路径供复制
        let Some((lines, count)) = wrap_path(dc, text, max_width) else {
            return false;
        };
        size.cy *= count;
        let Some((bounds, _)) = placement(anchor, monitor.rcWork, dpi, size) else {
            return false;
        };
        tooltip_surface::render(
            tip,
            bounds,
            dpi,
            font,
            &lines,
            DT_NOPREFIX | DT_EDITCONTROL,
            point_left,
        )
    });
    ReleaseDC(button, dc);
    if drawn {
        ShowWindow(tip, SW_SHOWNOACTIVATE);
    }
    drawn && IsWindowVisible(tip) != 0
}

unsafe fn wrap_path(dc: HDC, mut text: &[u16], width: i32) -> Option<(Vec<u16>, i32)> {
    let mut lines = Vec::with_capacity(text.len());
    let mut count = 1;
    while !text.is_empty() {
        let mut fit = 0;
        let mut size = SIZE::default();
        if GetTextExtentExPointW(
            dc,
            text.as_ptr(),
            text.len() as i32,
            width,
            &mut fit,
            null_mut(),
            &mut size,
        ) == 0
            || fit <= 0
        {
            return None;
        }
        let mut end = fit as usize;
        if end >= text.len() {
            lines.extend_from_slice(text);
            break;
        }
        if let Some(separator) = text[..end].iter().rposition(|&c| c == b'\\' as u16) {
            end = separator + 1;
        } else if (0xd800..=0xdbff).contains(&text[end - 1])
            && (0xdc00..=0xdfff).contains(&text[end])
        {
            end -= 1;
        }
        if end == 0 {
            return None;
        }
        lines.extend_from_slice(&text[..end]);
        lines.push(b'\n' as u16);
        text = &text[end..];
        count += 1;
    }
    Some((lines, count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_text_uses_the_checkbox_row_center_at_fractional_scaling() {
        let work = RECT {
            left: -1920,
            top: -1080,
            right: 0,
            bottom: 0,
        };
        for dpi in [96, 120, 144, 168, 192] {
            let row = pixels(26, dpi);
            let anchor = RECT {
                left: -1750,
                top: -700,
                right: -1750 + row,
                bottom: -700 + row,
            };
            for height in [pixels(16, dpi), pixels(16, dpi) + 1] {
                let text = SIZE {
                    cx: pixels(420, dpi),
                    cy: height,
                };
                let (bounds, point_left) = placement(anchor, work, dpi, text).unwrap();
                assert!(point_left);
                assert_eq!(bounds.left + pixels(SHADOW, dpi), anchor.right);
                assert_eq!(
                    bounds.right - bounds.left,
                    text.cx + horizontal_padding(dpi)
                );
                assert_eq!(
                    bounds.top + pixels(SHADOW, dpi) + pixels(PAD_Y, dpi),
                    anchor.top + (row - height) / 2
                );
            }
        }
    }

    #[test]
    fn tooltip_uses_the_left_side_at_the_screen_edge_and_bounds_long_paths() {
        let work = RECT {
            left: 0,
            top: 0,
            right: 1024,
            bottom: 720,
        };
        let anchor = RECT {
            left: 950,
            top: 330,
            right: 976,
            bottom: 356,
        };
        let (bounds, point_left) = placement(anchor, work, 96, SIZE { cx: 460, cy: 16 }).unwrap();
        assert!(!point_left);
        assert_eq!(bounds.right - SHADOW, anchor.left);
        assert_eq!(bounds.top + bounds.bottom, anchor.top + anchor.bottom);
        let (bounds, _) = placement(anchor, work, 96, SIZE { cx: 3000, cy: 80 }).unwrap();
        assert_eq!(bounds.left, work.left);
        assert!(bounds.right <= work.right);
        assert_eq!(bounds.top + bounds.bottom, anchor.top + anchor.bottom);
    }
}
