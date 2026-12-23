use std::cell::Cell;
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use std::rc::Rc;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::config::localization::tr;
use crate::ui::list_layout::{set_list_cell, set_list_percent};
use crate::ui::theme;
use crate::window::control::{ChangedWindowInfo, WindowIdentity, WindowInfo};

pub struct Entry {
    pub identity: WindowIdentity,
    pub token: usize,
    pub title: Rc<str>,
    pub transparency: u8,
    pub image: i32,
}

impl Entry {
    fn key(&self) -> (WindowIdentity, usize) {
        (self.identity, self.token)
    }
}

#[derive(Default)]
struct ListPosition {
    top: usize,
    first: Option<(WindowIdentity, usize)>,
    selected: Option<(WindowIdentity, usize)>,
}

impl ListPosition {
    fn resolve(&self, entries: &[Entry]) -> (usize, Option<usize>) {
        let find = |key| entries.iter().position(|entry| entry.key() == key);
        let top = self
            .first
            .and_then(find)
            .unwrap_or_else(|| self.top.min(entries.len().saturating_sub(1)));
        (top, self.selected.and_then(find))
    }
}

// HWND 和图标列表由 App 管理，此处仅维护行数据和布局
pub struct MiniList {
    hwnd: HWND,
    entries: Vec<Entry>,
    position: ListPosition,
    dirty: bool,
    fitting: Cell<bool>,
}

struct RedrawGuard {
    hwnd: HWND,
    suspended: bool,
}

impl RedrawGuard {
    unsafe fn new(hwnd: HWND) -> Self {
        // 隐藏列表不能发送 WM_SETREDRAW(TRUE)，否则会重新变为可见
        let suspended = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_VISIBLE != 0;
        if suspended {
            SendMessageW(hwnd, WM_SETREDRAW, 0, 0);
        }
        Self { hwnd, suspended }
    }
}

impl Drop for RedrawGuard {
    fn drop(&mut self) {
        if self.suspended {
            unsafe {
                SendMessageW(self.hwnd, WM_SETREDRAW, 1, 0);
            }
        }
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

pub(crate) fn content_widths(capacity: i32, dpi: u32, show_icons: bool) -> [i32; 2] {
    let percent = theme::pixels(38, dpi);
    let standard =
        crate::ui::list_layout::column_capacity((100 * u64::from(dpi)).div_ceil(96) as i32);
    // 提前预留百分比宽度，使名称在百分比出现时不会变短；有图标时均分新增空间
    let extra = (capacity - (standard - percent)).max(0);
    let reserved = (extra / if show_icons { 2 } else { 1 }).min(percent);
    // 只显示完整的百分比列，预留期间仍保留单元格中的真实数值
    [
        capacity - reserved,
        if reserved == percent { percent } else { 0 },
    ]
}

fn column_widths(capacity: i32, dpi: u32, show_icons: bool, horizontal: bool) -> [i32; 2] {
    let [name, percent] = content_widths(capacity, dpi, show_icons);
    // 横版让实际列、选区和点击区域填满列表，名称内容仍按原来的节奏展开
    [if horizontal { capacity - percent } else { name }, percent]
}

impl MiniList {
    pub unsafe fn new(hwnd: HWND) -> Result<Self, String> {
        if hwnd.is_null() || IsWindow(hwnd) == 0 {
            return Err(tr(
                "迷你窗口列表尚未创建",
                "The mini window list has not been created",
            )
            .into());
        }
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        SetWindowLongPtrW(
            hwnd,
            GWL_STYLE,
            ((style & !LVS_TYPEMASK)
                | LVS_REPORT
                | LVS_NOCOLUMNHEADER
                | LVS_SINGLESEL
                | LVS_SHOWSELALWAYS
                | LVS_SHAREIMAGELISTS) as isize,
        );
        SendMessageW(hwnd, LVM_SETBKCOLOR, 0, theme::SURFACE as isize);
        SendMessageW(hwnd, LVM_SETTEXTBKCOLOR, 0, theme::SURFACE as isize);
        SendMessageW(hwnd, LVM_SETTEXTCOLOR, 0, theme::TEXT as isize);
        // 原生标签浮层会对极窄列反复测量自绘名称，禁用以避免提示布局循环
        let extended = LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER;
        SendMessageW(
            hwnd,
            LVM_SETEXTENDEDLISTVIEWSTYLE,
            (extended | LVS_EX_LABELTIP) as usize,
            extended as isize,
        );
        for (index, name) in [tr("窗口名称", "Window"), tr("透明度", "%")]
            .iter()
            .enumerate()
        {
            let mut text = wide(name);
            let column = LVCOLUMNW {
                mask: LVCF_TEXT | LVCF_WIDTH | LVCF_FMT,
                fmt: if index == 0 {
                    LVCFMT_LEFT
                } else {
                    LVCFMT_RIGHT
                },
                cx: 1,
                pszText: text.as_mut_ptr(),
                ..zeroed()
            };
            if SendMessageW(
                hwnd,
                LVM_INSERTCOLUMNW,
                index,
                &column as *const LVCOLUMNW as isize,
            ) != index as isize
            {
                for _ in 0..index {
                    SendMessageW(hwnd, LVM_DELETECOLUMN, 0, 0);
                }
                return Err(tr(
                    "无法初始化迷你窗口列表",
                    "Cannot initialize the mini window list",
                )
                .into());
            }
        }
        if !crate::ui::list_scrollbar::install_without_bars(hwnd) {
            SendMessageW(hwnd, LVM_DELETECOLUMN, 1, 0);
            SendMessageW(hwnd, LVM_DELETECOLUMN, 0, 0);
            return Err(tr(
                "无法初始化迷你列表滚动行为",
                "Cannot initialize mini list scrolling",
            )
            .into());
        }
        let list = Self {
            hwnd,
            entries: Vec::new(),
            position: ListPosition::default(),
            dirty: true,
            fitting: Cell::new(false),
        };
        list.fit_columns();
        Ok(list)
    }

    pub fn entry(&self, index: usize) -> Option<&Entry> {
        if self.dirty {
            None
        } else {
            self.entries.get(index)
        }
    }

    pub fn dirty(&self) -> bool {
        self.dirty
    }

    unsafe fn remember_position(&mut self) {
        if !self.dirty {
            let top = SendMessageW(self.hwnd, LVM_GETTOPINDEX, 0, 0).max(0) as usize;
            let selected = SendMessageW(
                self.hwnd,
                LVM_GETNEXTITEM,
                usize::MAX,
                LVNI_SELECTED as isize,
            );
            self.position = ListPosition {
                top,
                first: self.entries.get(top).map(Entry::key),
                selected: usize::try_from(selected)
                    .ok()
                    .and_then(|i| self.entries.get(i))
                    .map(Entry::key),
            };
        }
    }

    // 退出迷你模式只保留首行和选中项身份，重新进入时按令牌恢复
    pub unsafe fn suspend(&mut self) {
        self.remember_position();
        self.dirty = true;
        self.entries = Vec::new();
        SendMessageW(self.hwnd, LVM_DELETEALLITEMS, 0, 0);
    }

    pub unsafe fn update_title(&mut self, index: usize, row: &ChangedWindowInfo, title: Rc<str>) {
        let Some(entry) = self
            .entries
            .get_mut(index)
            .filter(|entry| entry.identity == row.window.identity() && entry.token == row.token)
        else {
            self.dirty = true;
            return;
        };
        if !self.dirty && entry.title != title {
            if set_list_cell(self.hwnd, index, 0, &title) {
                entry.title = title;
            } else {
                self.dirty = true;
            }
        }
    }

    // 调用方已确认身份与顺序不变，写入失败后由完整同步恢复
    pub unsafe fn update_percent(&mut self, index: usize, percent: u8) -> bool {
        if self.dirty || index >= self.entries.len() || !set_list_percent(self.hwnd, index, percent)
        {
            self.dirty = true;
            return false;
        }
        self.entries[index].transparency = percent;
        true
    }

    pub unsafe fn sync(&mut self, entries: Vec<Entry>) -> Result<(), String> {
        let rebuild = self.dirty
            || entries.len() != self.entries.len()
            || !entries
                .iter()
                .zip(&self.entries)
                .all(|(left, right)| left.key() == right.key());
        let (top, selected) = if rebuild && !entries.is_empty() {
            self.remember_position();
            self.position.resolve(&entries)
        } else {
            (0, None)
        };
        // 修改期间禁止通过行号取旧数据，失败后只有完整同步成功才恢复访问
        self.dirty = true;
        let redraw = RedrawGuard::new(self.hwnd);
        let updated = self.update_rows(&entries, rebuild);
        if !updated {
            SendMessageW(self.hwnd, LVM_DELETEALLITEMS, 0, 0);
            self.entries = Vec::new();
            drop(redraw);
            self.fit_columns();
            InvalidateRect(self.hwnd, null(), 1);
            return Err(tr(
                "无法更新迷你项目列表，请展开完整界面后重新进入迷你模式",
                "Cannot update the mini list; expand the full interface and re-enter mini mode",
            )
            .into());
        }
        self.entries = entries;
        self.position = ListPosition::default();
        self.dirty = false;
        if rebuild {
            crate::ui::list_layout::select_row(self.hwnd, selected);
        }
        drop(redraw);
        self.fit_columns();
        if rebuild && !self.entries.is_empty() {
            crate::ui::list_layout::restore_top_row(self.hwnd, top);
        }
        // 徽标映射由 App 单独维护，内容相同时仍允许重绘状态符号
        RedrawWindow(self.hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_FRAME);
        Ok(())
    }

    unsafe fn update_rows(&self, entries: &[Entry], rebuild: bool) -> bool {
        if entries.len() > i32::MAX as usize || IsWindow(self.hwnd) == 0 {
            return false;
        }
        if rebuild && SendMessageW(self.hwnd, LVM_DELETEALLITEMS, 0, 0) == 0 {
            return false;
        }
        let mut text = Vec::new();
        for (index, entry) in entries.iter().enumerate() {
            if rebuild {
                if !crate::ui::list_layout::insert_row(
                    self.hwnd,
                    index,
                    entry.identity.hwnd,
                    entry.image,
                    &entry.title,
                    &mut text,
                ) {
                    return false;
                }
            } else {
                let previous = &self.entries[index];
                if previous.title != entry.title
                    && !set_list_cell(self.hwnd, index, 0, &entry.title)
                {
                    return false;
                }
                if previous.image != entry.image {
                    let item = LVITEMW {
                        mask: LVIF_PARAM | LVIF_IMAGE,
                        iItem: index as i32,
                        lParam: entry.identity.hwnd as isize,
                        iImage: entry.image,
                        ..zeroed()
                    };
                    if SendMessageW(self.hwnd, LVM_SETITEMW, 0, &item as *const LVITEMW as isize)
                        == 0
                    {
                        return false;
                    }
                }
            }
            if (rebuild || self.entries[index].transparency != entry.transparency)
                && !set_list_percent(self.hwnd, index, entry.transparency)
            {
                return false;
            }
        }
        true
    }

    pub unsafe fn select(&self, window: Option<&WindowInfo>) {
        if self.dirty {
            return;
        }
        let index = window.and_then(|window| {
            self.entries
                .iter()
                .position(|entry| entry.identity == window.identity())
        });
        crate::ui::list_layout::select_row(self.hwnd, index);
    }

    pub unsafe fn fit_columns(&self) {
        if IsWindow(self.hwnd) == 0 {
            return;
        }
        let dpi = GetDpiForWindow(self.hwnd).max(96);
        let show_icons = SendMessageW(self.hwnd, LVM_GETIMAGELIST, LVSIL_SMALL as usize, 0) != 0;
        let horizontal = crate::app::mini_horizontal_active();
        crate::ui::list_layout::fit_columns(self.hwnd, &self.fitting, |capacity| {
            column_widths(capacity, dpi, show_icons, horizontal)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_and_selection_follow_the_same_registration_after_reordering() {
        let entry = |hwnd: usize, token: usize| {
            let window = WindowInfo {
                hwnd: hwnd as HWND,
                title: "Example".into(),
                process_id: 7,
                thread_id: 8,
            };
            Entry {
                identity: window.identity(),
                token,
                title: window.title,
                transparency: 0,
                image: 0,
            }
        };
        let position = ListPosition {
            top: 2,
            first: Some(entry(1, 10).key()),
            selected: Some(entry(2, 20).key()),
        };
        assert_eq!(
            position.resolve(&[entry(1, 10), entry(2, 20)]),
            (0, Some(1))
        );
        assert_eq!(position.resolve(&[entry(2, 21), entry(1, 10)]), (1, None));
        assert_eq!(position.resolve(&[entry(2, 20)]), (0, Some(0)));
        assert_eq!(position.resolve(&[]), (0, None));
    }

    #[test]
    fn widening_rows_preserves_name_width_and_shows_whole_percentages() {
        for dpi in [96, 110, 120, 137, 144, 168, 192, 240] {
            let percent = theme::pixels(38, dpi);
            for icons in [false, true] {
                let mut previous = 0;
                for capacity in 0..=theme::pixels(160, dpi) {
                    let [name, shown] = content_widths(capacity, dpi, icons);
                    assert_eq!(column_widths(capacity, dpi, icons, false), [name, shown]);
                    let horizontal = column_widths(capacity, dpi, icons, true);
                    assert_eq!(horizontal, [capacity - shown, shown]);
                    assert!(horizontal[0] >= name);
                    assert!(name >= previous);
                    assert!(shown == 0 || shown == percent);
                    assert!(name + shown <= capacity);
                    previous = name;
                }
                assert_eq!(
                    content_widths(theme::pixels(160, dpi), dpi, icons)[1],
                    percent
                );
            }
        }
        assert_eq!(content_widths(98, 96, false), [61, 0]);
        assert_eq!(content_widths(99, 96, false), [61, 38]);
    }
}
