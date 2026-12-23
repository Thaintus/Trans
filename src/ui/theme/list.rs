use super::*;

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

const LIST_BADGE_SIDE: i32 = 11;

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
pub(super) fn first_visible_name_end(text: &[u16]) -> Option<usize> {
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

pub(super) const LIST_NAME_CAPACITY: usize = 1024;
const MINI_NAME_DOTS: [u16; 3] = [b'.' as u16; 3];

pub(super) unsafe fn fit_mini_icon_name(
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
    let icons = [
        badges.topmost.then_some(WindowActionIcon::Topmost),
        badges.container,
        badges.hidden.then_some(WindowActionIcon::Hidden),
    ];
    let mut badge_width = icons.iter().flatten().count() as i32 * (side + gap);
    // 关闭应用图标时不保留图标宽度
    let text_left = cell.left + pixels(4, dpi);
    // 横版隐藏百分比时，整列参与选中和点击，文字与标记仍使用名称的内容宽度
    let name_width = if mini_min_width.is_some()
        && crate::app::mini_horizontal_active()
        && SendMessageW(list, LVM_GETCOLUMNWIDTH, 1, 0) == 0
    {
        crate::ui::mini_list::content_widths(column_width, dpi, images != 0)[0]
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
    for icon in icons.into_iter().flatten() {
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
