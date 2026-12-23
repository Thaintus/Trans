use super::*;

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

pub(super) unsafe extern "system" fn compact_checkbox_proc(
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

pub(super) fn checkbox_metrics(dpi: u32, right_aligned: bool) -> (i32, i32) {
    if right_aligned {
        (pixels(12, dpi), pixels(5, dpi))
    } else {
        (pixels(13, dpi), pixels(6, dpi))
    }
}

// 复选框和提示图标共用单行文字的垂直居中方式，避免缩放后分别取整产生错位
pub(super) fn row_glyph(row: RECT, left: i32, side: i32) -> RECT {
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
    if !rounded_path(
        &path,
        rect.left as f32 + 0.5 * scale,
        rect.top as f32 + 0.5 * scale,
        rect.right as f32 - 0.5 * scale,
        rect.bottom as f32 - 0.5 * scale,
        5.0 * scale,
    ) || gdip::GdipFillPath(graphics.0, brush.0.cast(), path.0) != gdip::Ok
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
