use super::*;

const INPUT_HOVERED: usize = 1;
const INPUT_PERCENT: usize = 2;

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
    install_input(hwnd, 0)
}

pub unsafe fn install_percent_input_theme(hwnd: HWND) -> bool {
    install_input(hwnd, INPUT_PERCENT)
}

unsafe fn install_input(hwnd: HWND, flags: usize) -> bool {
    let empty = [0_u16];
    SetWindowTheme(hwnd, empty.as_ptr(), empty.as_ptr());
    SetWindowSubclass(hwnd, Some(input_theme_proc), INPUT_THEME_SUBCLASS, flags) != 0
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
    let mut flags = 0;
    GetWindowSubclass(
        hwnd,
        Some(input_theme_proc),
        INPUT_THEME_SUBCLASS,
        &mut flags,
    );
    let percent = flags & INPUT_PERCENT != 0;
    let dc = GetDC(hwnd);
    let mut text_height = pixels(18, dpi);
    let mut number_width = pixels(14, dpi);
    let mut suffix_width = pixels(10, dpi);
    if !dc.is_null() {
        if let Some(_saved) = SavedDc::new(dc) {
            font_for(dc, hwnd);
            let mut metrics: TEXTMETRICW = zeroed();
            if GetTextMetricsW(dc, &mut metrics) != 0 {
                text_height = metrics.tmHeight;
            }
            if percent {
                // 编辑时固定两位数字的空间，未聚焦时将数值和百分号一起居中
                let digits = if GetFocus() == hwnd {
                    2
                } else {
                    GetWindowTextLengthW(hwnd).clamp(1, 3)
                };
                let mut size: SIZE = zeroed();
                if GetTextExtentPoint32W(dc, windows_sys::core::w!("000"), digits, &mut size) != 0 {
                    number_width = size.cx;
                }
                if GetTextExtentPoint32W(dc, windows_sys::core::w!("%"), 1, &mut size) != 0 {
                    suffix_width = size.cx;
                }
            }
        }
        ReleaseDC(hwnd, dc);
    }
    let height = (rect.bottom - rect.top).max(0);
    let edit = is_edit_control(hwnd);
    let line_height = (text_height + if edit { 0 } else { pixels(2, dpi) }).min(height);
    let top = rect.top + (height - line_height) / 2;
    let width = (rect.right - rect.left).max(0);
    if percent {
        let right = (width + number_width - suffix_width) / 2;
        rect.right = rect.left + right.clamp(0, (width - suffix_width).max(0));
        rect.left = (rect.left + pixels(3, dpi)).min(rect.right);
    } else {
        let horizontal = pixels(if edit { 6 } else { 9 }, dpi).min(width / 2);
        rect.left += horizontal;
        rect.right -= horizontal;
    }
    rect.top = top;
    rect.bottom = top + line_height;
    rect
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
            paint_input_frame(hwnd, data);
            return 0;
        }
        WM_NCHITTEST => return HTCLIENT as isize,
        WM_MOUSEMOVE if data & INPUT_HOVERED == 0 => {
            track_mouse_leave(hwnd);
            SetWindowSubclass(hwnd, Some(input_theme_proc), subclass, data | INPUT_HOVERED);
            RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_FRAME);
        }
        WM_MOUSELEAVE => {
            SetWindowSubclass(
                hwnd,
                Some(input_theme_proc),
                subclass,
                data & !INPUT_HOVERED,
            );
            RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_FRAME);
        }
        WM_NCDESTROY => {
            RemoveWindowSubclass(hwnd, Some(input_theme_proc), subclass);
        }
        _ => {}
    }
    let percent = data & INPUT_PERCENT != 0;
    let old_digits = (percent && message == WM_SETTEXT).then(|| GetWindowTextLengthW(hwnd));
    let result = DefSubclassProc(hwnd, message, wparam, lparam);
    let digits_changed = old_digits.is_some_and(|length| length != GetWindowTextLengthW(hwnd));
    if message == WM_SETFONT
        || digits_changed
        || (percent && matches!(message, WM_SETFOCUS | WM_KILLFOCUS))
    {
        update_input_metrics(hwnd);
    }
    if percent && message == WM_SETFOCUS {
        // 等原生鼠标定位结束后再全选，首次输入直接替换原值
        PostMessageW(hwnd, EM_SETSEL, 0, -1);
    }
    if digits_changed
        || matches!(
            message,
            WM_SETFOCUS | WM_KILLFOCUS | WM_ENABLE | WM_THEMECHANGED
        )
    {
        RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_FRAME);
    }
    result
}

unsafe fn paint_input_frame(hwnd: HWND, flags: usize) {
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
        let percent = flags & INPUT_PERCENT != 0;
        let border = if enabled && GetFocus() == hwnd {
            ACCENT
        } else if enabled && (flags & INPUT_HOVERED != 0 || percent) {
            PICKER_BORDER
        } else {
            BORDER
        };
        fill(dc, &rect, BACKGROUND);
        let outline = inset(rect, pixels(1, dpi));
        if percent {
            rounded_gdi(
                dc,
                &inset(rect, pixels(2, dpi)),
                pixels(6, dpi),
                ACCENT_SOFT,
            );
        }
        if !draw_input_outline_antialiased(dc, rect, dpi, border) {
            rounded_gdi(dc, &outline, pixels(7, dpi), border);
            rounded_gdi(
                dc,
                &inset(outline, pixels(1, dpi)),
                pixels(6, dpi),
                if percent { ACCENT_SOFT } else { SURFACE },
            );
        }
        if percent {
            font_for(dc, hwnd);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, if enabled { ACCENT } else { DISABLED_TEXT });
            TextOutW(dc, left + client.right, top, windows_sys::core::w!("%"), 1);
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

unsafe fn draw_input_outline_antialiased(dc: HDC, rect: RECT, dpi: u32, border: COLORREF) -> bool {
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
    rounded_input_path(&path, rect, scale)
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
    if !rounded_input_path(&path, rect, scale)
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
