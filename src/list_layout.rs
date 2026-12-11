use std::cell::Cell;
use std::mem::zeroed;

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::Controls::{
    ShowScrollBar, HDM_GETITEMCOUNT, LVM_GETCOLUMNWIDTH, LVM_GETHEADER, LVM_SCROLL,
    LVM_SETCOLUMNWIDTH,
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
        // 先缩窄再扩宽，避免逐列更新时临时超过可用宽度
        for shrinking in [true, false] {
            for (index, target) in targets.iter().copied().enumerate() {
                let old = SendMessageW(hwnd, LVM_GETCOLUMNWIDTH, index, 0) as i32;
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

fn shrink_columns(current: &[i32], capacity: i32) -> Vec<i32> {
    let widths: Vec<_> = current.iter().map(|&width| width.max(0)).collect();
    let total: i64 = widths.iter().map(|&width| i64::from(width)).sum();
    let capacity = capacity.max(0);
    if total <= i64::from(capacity) {
        return widths;
    }
    let mut prefix = 0i64;
    let mut allocated = 0i32;
    widths
        .into_iter()
        .map(|width| {
            prefix += i64::from(width);
            let end = (i128::from(prefix) * i128::from(capacity) / i128::from(total)) as i32;
            let result = end - allocated;
            allocated = end;
            result
        })
        .collect()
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
    let current: Vec<_> = (0..count as usize)
        .map(|index| SendMessageW(hwnd, LVM_GETCOLUMNWIDTH, index, 0) as i32)
        .collect();
    let targets = shrink_columns(&current, capacity);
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
    fn shrink_happens_before_the_native_client_width_changes() {
        for border in [0, 2, 4] {
            let mut outer = 800;
            for requested in [600, 320, 700, 95, 52, 500] {
                let client = outer - border;
                let current = [client - 39, 38];
                let capacity = resize_capacity(client, outer, requested);
                let prepared = shrink_columns(&current, capacity);
                assert_eq!(capacity, column_capacity(requested - border));
                assert!(prepared.iter().sum::<i32>() <= capacity);
                assert!(prepared.iter().zip(current).all(|(&new, old)| new <= old));
                outer = requested;
            }
        }
    }

    #[test]
    fn mini_hidden_percentage_column_stays_hidden_during_preshrink() {
        assert_eq!(shrink_columns(&[200, 0], 49), [49, 0]);
        assert_eq!(shrink_columns(&[0, 200], 49), [0, 49]);
        assert_eq!(shrink_columns(&[0, 0], 49), [0, 0]);
        assert_eq!(shrink_columns(&[10, 20], 50), [10, 20]);
    }

    #[test]
    fn shrinking_columns_never_creates_a_transient_overflow() {
        for current in [
            vec![301, 100, 100],
            vec![150, 38],
            vec![1, 0],
            vec![i32::MAX; 3],
        ] {
            for capacity in [0, 1, 2, 49, 299, i32::MAX] {
                let target = shrink_columns(&current, capacity);
                let mut applied = current.clone();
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
