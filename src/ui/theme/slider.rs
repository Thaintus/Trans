use super::*;

#[derive(Clone, Copy)]
pub(super) struct TrackbarVisual {
    pub(super) client: RECT,
    pub(super) channel: RECT,
    pub(super) thumb: RECT,
    pub(super) dpi: u32,
    pub(super) compact: bool,
    pub(super) vertical: bool,
    pub(super) enabled: bool,
    pub(super) highlighted: bool,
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
        crate::app::invalidate_main_layout(GetAncestor(hwnd, GA_ROOT));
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

pub(super) unsafe fn draw_trackbar_frame(dc: HDC, visual: TrackbarVisual) -> bool {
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
    let rail = RoundedSurface {
        rect: channel,
        radius: thickness,
        color: TRACK,
        border: None,
    };
    let progress = if enabled {
        if vertical {
            channel.top = cy.max(channel.top);
        } else {
            channel.right = cx.min(channel.right);
        }
        RoundedSurface {
            rect: channel,
            color: ACCENT,
            ..rail
        }
    } else {
        RoundedSurface::default()
    };
    let circle = RECT {
        left: cx - radius,
        top: cy - radius,
        right: cx + radius,
        bottom: cy + radius,
    };
    let halo = if enabled && highlighted {
        let padding = pixels(2, dpi);
        RoundedSurface {
            rect: inset(circle, -padding),
            radius: radius + padding,
            color: ACCENT_SOFT,
            border: None,
        }
    } else {
        RoundedSurface::default()
    };
    let handle = RoundedSurface {
        rect: circle,
        radius,
        color: SURFACE,
        border: Some((if enabled { ACCENT } else { DISABLED_TEXT }, pixels(2, dpi))),
    };
    draw_surfaces(dc, [rail, progress, halo, handle])
}
