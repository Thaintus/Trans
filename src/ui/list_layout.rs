use std::cell::Cell;
use std::mem::zeroed;

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::Controls::{
    ShowScrollBar, HDM_GETITEMCOUNT, LVIF_IMAGE, LVIF_INDENT, LVIF_PARAM, LVIF_TEXT, LVIR_BOUNDS,
    LVIS_FOCUSED, LVIS_SELECTED, LVITEMW, LVM_GETCOLUMNWIDTH, LVM_GETHEADER, LVM_GETITEMRECT,
    LVM_GETITEMSTATE, LVM_GETNEXTITEM, LVM_GETTOPINDEX, LVM_INSERTITEMW, LVM_SCROLL,
    LVM_SETCOLUMNWIDTH, LVM_SETITEMSTATE, LVM_SETITEMTEXTW, LVNI_FOCUSED, LVNI_SELECTED,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetScrollPos, GetWindowLongPtrW, GetWindowRect, SendMessageW, GWL_STYLE,
    SB_HORZ, SWP_NOSIZE, WINDOWPOS, WS_HSCROLL,
};

thread_local! {
    static PREPARING_LIST: Cell<usize> = const { Cell::new(0) };
}

struct PrepareScope(usize);

impl PrepareScope {
    fn new(hwnd: HWND) -> Self {
        Self(PREPARING_LIST.with(|current| current.replace(hwnd as usize)))
    }
}

impl Drop for PrepareScope {
    fn drop(&mut self) {
        PREPARING_LIST.with(|current| current.set(self.0));
    }
}

pub fn is_preparing(hwnd: HWND) -> bool {
    PREPARING_LIST.with(|current| current.get() == hwnd as usize)
}

// 列尾留一个物理像素，避免原生滚动范围在临界宽度舍入后溢出
pub fn column_capacity(client_width: i32) -> i32 {
    client_width.saturating_sub(1).max(0)
}

// 滑动时直接生成带结束符的 UTF-16 文本，主窗口和两种列表共用
pub fn percent_text(percent: u8) -> [u16; 5] {
    let digit = |value: u8| u16::from(b'0' + value % 10);
    let sign = u16::from(b'%');
    match percent {
        0..=9 => [digit(percent), sign, 0, 0, 0],
        10..=99 => [digit(percent / 10), digit(percent), sign, 0, 0],
        _ => [
            digit(percent / 100),
            digit(percent / 10),
            digit(percent),
            sign,
            0,
        ],
    }
}

pub unsafe fn set_list_percent(hwnd: HWND, row: usize, percent: u8) -> bool {
    set_cell(hwnd, row, 1, &mut percent_text(percent))
}

pub unsafe fn set_list_pid(hwnd: HWND, row: usize, pid: u32) -> bool {
    set_cell(hwnd, row, 2, pid_text(pid, &mut [0; 11]))
}

// 十位十进制 PID 加一个结束符，列表和搜索候选共用
pub fn pid_text(mut value: u32, text: &mut [u16; 11]) -> &mut [u16] {
    let mut start = text.len() - 1;
    text[start] = 0;
    loop {
        start -= 1;
        text[start] = u16::from(b'0') + (value % 10) as u16;
        value /= 10;
        if value == 0 {
            return &mut text[start..];
        }
    }
}

// 两个列表按行复制文本，同一轮插入只需一份 UTF-16 缓冲区
pub unsafe fn insert_row(
    list: HWND,
    row: usize,
    window: HWND,
    image: i32,
    title: &str,
    text: &mut Vec<u16>,
) -> bool {
    text.clear();
    text.extend(title.encode_utf16().chain([0]));
    let item = LVITEMW {
        mask: LVIF_TEXT | LVIF_PARAM | LVIF_IMAGE | LVIF_INDENT,
        iItem: row as i32,
        pszText: text.as_mut_ptr(),
        lParam: window as isize,
        iImage: image,
        ..zeroed()
    };
    SendMessageW(list, LVM_INSERTITEMW, 0, &item as *const LVITEMW as isize) == row as isize
}

// 主列表和迷你列表均为单选，已有选择和焦点一致时不再清空重设
pub unsafe fn select_row(list: HWND, index: Option<usize>) {
    let mask = LVIS_SELECTED | LVIS_FOCUSED;
    let matches = if let Some(index) = index {
        SendMessageW(list, LVM_GETITEMSTATE, index, mask as isize) as u32 == mask
    } else {
        [LVNI_SELECTED, LVNI_FOCUSED]
            .into_iter()
            .all(|flag| SendMessageW(list, LVM_GETNEXTITEM, usize::MAX, flag as isize) < 0)
    };
    if matches {
        return;
    }
    let mut item = LVITEMW {
        stateMask: mask,
        ..zeroed()
    };
    SendMessageW(
        list,
        LVM_SETITEMSTATE,
        usize::MAX,
        &item as *const LVITEMW as isize,
    );
    if let Some(index) = index {
        item.state = mask;
        SendMessageW(
            list,
            LVM_SETITEMSTATE,
            index,
            &item as *const LVITEMW as isize,
        );
    }
}

// 重建后恢复首行，位置未变时不再测量行高或滚动
pub unsafe fn restore_top_row(list: HWND, top: usize) {
    let current = SendMessageW(list, LVM_GETTOPINDEX, 0, 0).max(0) as usize;
    if current == top {
        return;
    }
    let mut bounds = RECT {
        left: LVIR_BOUNDS as i32,
        ..zeroed()
    };
    if SendMessageW(list, LVM_GETITEMRECT, 0, &mut bounds as *mut RECT as isize) != 0 {
        let height = bounds.bottom - bounds.top;
        if height > 0 {
            let distance = (top as i64 - current as i64) * i64::from(height);
            SendMessageW(
                list,
                LVM_SCROLL,
                0,
                distance.clamp(i32::MIN as i64, i32::MAX as i64) as isize,
            );
        }
    }
}

pub unsafe fn set_list_cell(hwnd: HWND, row: usize, column: i32, value: &str) -> bool {
    let mut text: Vec<_> = value.encode_utf16().chain(Some(0)).collect();
    set_cell(hwnd, row, column, &mut text)
}

unsafe fn set_cell(hwnd: HWND, row: usize, column: i32, text: &mut [u16]) -> bool {
    let item = LVITEMW {
        iSubItem: column,
        pszText: text.as_mut_ptr(),
        ..zeroed()
    };
    SendMessageW(
        hwnd,
        LVM_SETITEMTEXTW,
        row,
        &item as *const LVITEMW as isize,
    ) != 0
}

pub unsafe fn reset_horizontal_offset(hwnd: HWND) {
    let offset = GetScrollPos(hwnd, SB_HORZ) as isize;
    if offset != 0 {
        SendMessageW(hwnd, LVM_SCROLL, (-offset) as usize, 0);
    }
}

pub unsafe fn fit_columns<const N: usize>(
    hwnd: HWND,
    fitting: &Cell<bool>,
    column_widths: impl Fn(i32) -> [i32; N],
) {
    if is_preparing(hwnd) || fitting.replace(true) {
        return;
    }
    let client_width = || {
        let mut bounds: RECT = zeroed();
        (GetClientRect(hwnd, &mut bounds) != 0).then_some(bounds.right - bounds.left)
    };
    let mut width = client_width();
    for _ in 0..3 {
        let Some(current) = width.filter(|&w| w > 0) else {
            break;
        };
        let targets = column_widths(column_capacity(current));
        let widths: [i32; N] =
            std::array::from_fn(|index| SendMessageW(hwnd, LVM_GETCOLUMNWIDTH, index, 0) as i32);
        // 先缩窄再扩宽，避免逐列更新时临时超过可用宽度
        for shrinking in [true, false] {
            for (index, target) in targets.iter().copied().enumerate() {
                let old = widths[index];
                if old != target && (old > target) == shrinking {
                    SendMessageW(hwnd, LVM_SETCOLUMNWIDTH, index, target as isize);
                }
            }
        }
        reset_horizontal_offset(hwnd);
        if GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_HSCROLL != 0 {
            ShowScrollBar(hwnd, SB_HORZ, 0);
        }
        // 纵向滚动条显隐会改变客户区宽度，稳定后结束调整
        width = client_width();
        if width == Some(current) {
            break;
        }
    }
    fitting.set(false);
}

fn resize_capacity(client_width: i32, outer_width: i32, requested_width: i32) -> i32 {
    let width =
        i64::from(client_width) + i64::from(requested_width.max(0)) - i64::from(outer_width);
    column_capacity(width.clamp(0, i64::from(i32::MAX)) as i32)
}

fn shrink_columns<const N: usize>(current: [i32; N], capacity: i32) -> [i32; N] {
    let widths = current.map(|width| width.max(0));
    let total: i64 = widths.iter().map(|&width| i64::from(width)).sum();
    let capacity = capacity.max(0);
    if total <= i64::from(capacity) {
        return widths;
    }
    let mut prefix = 0i64;
    let mut allocated = 0i32;
    widths.map(|width| {
        prefix += i64::from(width);
        let end = (i128::from(prefix) * i128::from(capacity) / i128::from(total)) as i32;
        let result = end - allocated;
        allocated = end;
        result
    })
}

pub unsafe fn prepare_resize(hwnd: HWND, position: &WINDOWPOS) {
    if position.flags & SWP_NOSIZE != 0 || is_preparing(hwnd) {
        return;
    }
    let mut outer: RECT = zeroed();
    let mut client: RECT = zeroed();
    if GetWindowRect(hwnd, &mut outer) == 0 || GetClientRect(hwnd, &mut client) == 0 {
        return;
    }
    if position.cx == outer.right - outer.left && position.cy == outer.bottom - outer.top {
        return;
    }
    let header = SendMessageW(hwnd, LVM_GETHEADER, 0, 0) as HWND;
    if header.is_null() {
        return;
    }
    let count = SendMessageW(header, HDM_GETITEMCOUNT, 0, 0);
    if !(2..=3).contains(&count) {
        return;
    }
    let capacity = resize_capacity(
        client.right - client.left,
        outer.right - outer.left,
        position.cx,
    );
    let mut current = [0; 3];
    for (index, width) in current[..count as usize].iter_mut().enumerate() {
        *width = SendMessageW(hwnd, LVM_GETCOLUMNWIDTH, index, 0) as i32;
    }
    let targets = shrink_columns(current, capacity);
    let _scope = PrepareScope::new(hwnd);
    for (index, (old, target)) in current.into_iter().zip(targets).enumerate() {
        if target < old {
            SendMessageW(hwnd, LVM_SETCOLUMNWIDTH, index, target as isize);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pid_text_covers_the_entire_unsigned_range_with_a_terminator() {
        let mut buffer = [u16::MAX; 11];
        for pid in [u32::MAX, 100, 1, 0] {
            let actual = pid_text(pid, &mut buffer);
            let expected: Vec<_> = format!("{pid}\0").encode_utf16().collect();
            assert_eq!(actual, expected.as_slice());
        }
    }

    #[test]
    fn percentage_text_is_terminated_and_has_no_leading_zeroes() {
        for percent in 0..=u8::MAX {
            let text = percent_text(percent);
            let end = text.iter().position(|&c| c == 0).unwrap();
            assert_eq!(
                String::from_utf16(&text[..end]).unwrap(),
                format!("{percent}%")
            );
        }
    }

    #[test]
    fn shrink_happens_before_the_native_client_width_changes() {
        for border in [0, 2, 4] {
            let mut outer = 800;
            for requested in [600, 320, 700, 95, 52, 500] {
                let client = outer - border;
                let current = [client - 39, 38];
                let capacity = resize_capacity(client, outer, requested);
                let prepared = shrink_columns(current, capacity);
                assert_eq!(capacity, column_capacity(requested - border));
                assert!(prepared.iter().sum::<i32>() <= capacity);
                assert!(prepared.iter().zip(current).all(|(&new, old)| new <= old));
                outer = requested;
            }
        }
    }

    #[test]
    fn mini_hidden_percentage_column_stays_hidden_during_preshrink() {
        assert_eq!(shrink_columns([200, 0], 49), [49, 0]);
        assert_eq!(shrink_columns([0, 200], 49), [0, 49]);
        assert_eq!(shrink_columns([0, 0], 49), [0, 0]);
        assert_eq!(shrink_columns([10, 20], 50), [10, 20]);
    }

    #[test]
    fn shrinking_columns_never_creates_a_transient_overflow() {
        for current in [[301, 100, 100], [150, 38, 0], [1, 0, 0], [i32::MAX; 3]] {
            for capacity in [0, 1, 2, 49, 299, i32::MAX] {
                let target = shrink_columns(current, capacity);
                let mut applied = current;
                for (index, width) in target.iter().copied().enumerate() {
                    applied[index] = width;
                    assert!(applied.iter().zip(&current).all(|(new, old)| new <= old));
                }
                assert!(
                    applied.iter().map(|&width| i64::from(width)).sum::<i64>()
                        <= i64::from(capacity)
                );
            }
        }
    }
}
