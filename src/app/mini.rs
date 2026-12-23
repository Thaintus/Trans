use super::controls::{set_button_selected, set_text};
use super::layout::{
    default_window_bounds, fit_main_window_geometry, geometry_at, main_window_geometry,
    minimum_client_height, minimum_client_width,
};
use super::*;

impl App {
    pub(super) unsafe fn set_mini_mode(&mut self, mini: bool) -> bool {
        self.switch_window_layout(mini, self.mini_horizontal)
    }

    pub(super) unsafe fn resize_for_layout(&mut self, mini: bool, horizontal: bool) -> bool {
        let previous_mini = self.mini_mode;
        let previous_horizontal = self.mini_horizontal;
        self.cancel_picker();
        let capture = GetCapture();
        if capture == self.control(ID_SLIDER) || capture == self.control(ID_MINI_SLIDER) {
            ReleaseCapture();
        }
        next_interaction();
        MAIN_FRAME.with(|frame| frame.cancel_interaction(self.hwnd));
        MINI_FRAME.with(|frame| frame.cancel_interaction(self.hwnd));
        invalidate_window_search();
        set_combo_updating(true);
        SendMessageW(self.control(ID_WINDOWS), CB_SHOWDROPDOWN, 0, 0);
        set_combo_updating(false);
        self.remember_main_window_geometry();
        let current = main_window_geometry(self.hwnd);
        let dpi = GetDpiForWindow(self.hwnd).max(96);
        let saved = self.saved_window_geometry(mini, horizontal);
        let migrated = mini && !horizontal && !self.mini_geometry_vertical;
        let position = saved.or(current).map_or((0, 0), |g| (g.x, g.y));
        let target_at = |dpi| {
            saved.filter(|_| !migrated).unwrap_or_else(|| {
                geometry_at(position, default_window_bounds(mini, horizontal, dpi))
            })
        };
        // 先切换尺寸约束快照，SetWindowPos 同步回调不能借用 App
        self.mini_mode = mini;
        self.mini_horizontal = horizontal;
        set_window_mode_flags(mini, horizontal);
        let moved = fit_main_window_geometry(target_at(dpi), 1, 1).is_some_and(|initial| {
            if SetWindowPos(
                self.hwnd,
                null_mut(),
                initial.x,
                initial.y,
                initial.width,
                initial.height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            ) == 0
            {
                return false;
            }
            // 到达目标显示器后再按实际 DPI 恢复原始快照，避免跨屏反复放大
            let target_dpi = GetDpiForWindow(self.hwnd).max(96);
            let mut minimum = RECT {
                right: minimum_client_width(target_dpi),
                bottom: minimum_client_height(self.hwnd, target_dpi),
                ..zeroed()
            };
            crate::window::container_frame::expand_client(&mut minimum, target_dpi);
            let Some(fitted) = fit_main_window_geometry(
                target_at(target_dpi),
                minimum.right - minimum.left,
                minimum.bottom - minimum.top,
            ) else {
                return false;
            };
            SetWindowPos(
                self.hwnd,
                null_mut(),
                fitted.x,
                fitted.y,
                fitted.width,
                fitted.height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            ) != 0
        });
        if !moved {
            MAIN_FRAME.with(|frame| frame.cancel_interaction(self.hwnd));
            MINI_FRAME.with(|frame| frame.cancel_interaction(self.hwnd));
            self.mini_mode = previous_mini;
            self.mini_horizontal = previous_horizontal;
            set_window_mode_flags(previous_mini, previous_horizontal);
            if let Some(current) = current {
                SetWindowPos(
                    self.hwnd,
                    null_mut(),
                    current.x,
                    current.y,
                    current.width,
                    current.height,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            self.layout_size = None;
            self.layout();
            self.report_error(tr(
                "无法切换窗口模式，请重试",
                "Could not switch window mode; try again",
            ));
            return false;
        }
        if !previous_mini || !mini {
            self.mini_detail = None;
        }
        if previous_mini && !mini {
            if let Some(list) = &mut self.mini_list {
                list.suspend();
            }
            set_text(self.control(ID_MINI_TITLE), "");
        }
        self.pending_mini_selection = None;
        self.pending_mini_activation = None;
        self.window_query.clear();
        self.layout_size = None;
        self.sync_mini_button();
        true
    }

    pub(super) unsafe fn switch_window_layout(&mut self, mini: bool, horizontal: bool) -> bool {
        let previous_mini = self.mini_mode;
        if previous_mini == mini && self.mini_horizontal == horizontal {
            // 从迷你模式进入设置后，托盘的「打开」仍应明确切换到普通模式
            if !self.settings_from_mini {
                return true;
            }
            self.layout_size = None;
        } else if !self.resize_for_layout(mini, horizontal) {
            return false;
        }
        let from_settings = self.settings_page;
        self.hide_path_tooltip();
        self.settings_page = false;
        self.container_tooltip = None;
        self.settings_from_mini = false;
        set_button_selected(self.control(ID_SETTINGS), false);
        if !previous_mini && mini {
            self.discard_window_options();
        }
        self.update_page_visibility();
        self.layout();
        self.refresh_changed_list(false);
        self.update_mini_view();
        self.update_enabled();
        let (stage, _) = self.current_mini_visibility();
        SetFocus(self.control(if previous_mini && mini && stage >= 1 {
            ID_MINI_ORIENTATION
        } else if mini && (from_settings || self.mini_detail.is_some()) {
            self.mini_focus_control()
        } else if self.mini_mode_button_visible(stage) {
            ID_MINI_MODE
        } else {
            ID_TOPMOST
        }));
        if let Err(error) = self.save_current_settings() {
            self.report_error(&error);
        }
        true
    }

    pub(super) fn mini_orientation_caption(&self) -> &'static str {
        if self.mini_horizontal {
            tr("切换为竖版", "Switch to vertical layout")
        } else {
            tr("切换为横版", "Switch to horizontal layout")
        }
    }

    pub(super) unsafe fn sync_mini_button(&mut self) {
        let button = self.control(ID_MINI_MODE);
        let caption = if self.mini_mode {
            tr("展开完整界面", "Expand full interface")
        } else {
            tr("切换到迷你模式", "Switch to mini mode")
        };
        set_text(button, caption);
        set_button_selected(button, self.mini_mode);
        if let Some(tooltip) = &mut self.mini_tooltip {
            tooltip.update_caption(self.hwnd, button, caption);
        }
        let orientation = self.control(ID_MINI_ORIENTATION);
        let caption = self.mini_orientation_caption();
        set_text(orientation, caption);
        if let Some(tooltip) = &mut self.mini_orientation_tooltip {
            tooltip.update_caption(self.hwnd, orientation, caption);
        }
    }

    pub(super) fn mini_focus_control(&self) -> i32 {
        if self.mini_detail.is_some() {
            target_slider_id()
        } else if self.changed_windows.is_empty() {
            ID_PICK
        } else {
            ID_MINI_LIST
        }
    }

    pub(super) unsafe fn list_entry(&mut self, index: usize) -> crate::ui::mini_list::Entry {
        let title = self.display_name(index);
        let row = &self.changed_windows[index];
        let image = self.icons.as_mut().map_or(I_IMAGENONE, |icons| {
            icons.icon_index(&row.window, row.token)
        });
        crate::ui::mini_list::Entry {
            identity: row.window.identity(),
            token: row.token,
            title,
            transparency: row.transparency,
            image,
        }
    }

    pub(super) unsafe fn sync_mini_list(&mut self) {
        let entries = (0..self.changed_windows.len())
            .map(|index| self.list_entry(index))
            .collect();
        self.apply_mini_entries(entries);
    }

    pub(super) unsafe fn apply_mini_entries(&mut self, entries: Vec<crate::ui::mini_list::Entry>) {
        if let Some(list) = &mut self.mini_list {
            if let Err(error) = list.sync(entries) {
                self.report_error(&error);
            }
        }
    }

    // 控制器按令牌排序，拖动滑条时可直接定位并再次核对窗口身份
    pub(super) fn changed_index(&self, window: &WindowInfo, token: usize) -> Option<usize> {
        self.changed_windows
            .binary_search_by_key(&token, |row| row.token)
            .ok()
            .filter(|&index| same_window(&self.changed_windows[index].window, window))
    }

    pub(super) fn mini_detail_index(&self) -> Option<usize> {
        let (window, token) = self.mini_detail.as_ref()?;
        if !self.selected_valid || !same_window(self.selected.as_ref()?, window) {
            return None;
        }
        self.changed_index(window, *token)
    }

    pub(super) unsafe fn update_mini_view(&mut self) {
        if !self.mini_mode {
            return;
        }
        let detail = self.mini_detail_index();
        let invalid = self.mini_detail.is_some() && detail.is_none();
        if invalid {
            if GetCapture() == self.control(target_slider_id()) {
                ReleaseCapture();
            }
            self.mini_detail = None;
            self.pending_mini_activation = None;
            self.layout_size = None;
        }
        let title = detail
            .map(|index| self.display_name(index))
            .unwrap_or_default();
        set_text(self.control(ID_MINI_TITLE), &title);
        let focused = GetFocus();
        self.update_page_visibility();
        self.layout();
        let hidden_focus =
            !focused.is_null() && IsChild(self.hwnd, focused) != 0 && IsWindowVisible(focused) == 0;
        if (invalid || hidden_focus) && main_window_active(self.hwnd) {
            SetFocus(self.control(self.mini_focus_control()));
        }
    }

    pub(super) unsafe fn show_mini_list(&mut self) {
        if !self.mini_mode || self.picking {
            return;
        }
        next_interaction();
        self.pending_mini_selection = None;
        self.pending_mini_activation = None;
        if GetCapture() == self.control(target_slider_id()) {
            ReleaseCapture();
        }
        self.mini_detail = None;
        self.layout_size = None;
        if self.mini_list.as_ref().is_some_and(|list| list.dirty()) {
            self.sync_mini_list();
        }
        if let Some(list) = &self.mini_list {
            list.select(self.selected.as_ref());
        }
        self.update_mini_view();
        SetFocus(self.control(self.mini_focus_control()));
    }

    pub(super) unsafe fn show_mini_detail(&mut self, window: &WindowInfo, token: usize) {
        if !self.mini_mode
            || self.picking
            || !self.selected_valid
            || !self
                .selected
                .as_ref()
                .is_some_and(|selected| same_window(selected, window))
        {
            return;
        }
        let Some(index) = self.changed_index(window, token) else {
            return;
        };
        self.mini_detail = Some((self.changed_windows[index].window.clone(), token));
        self.layout_size = None;
        self.update_mini_view();
        if main_window_active(self.hwnd) {
            SetFocus(self.control(self.mini_focus_control()));
        }
    }

    pub(super) fn mini_row(&self, index: usize) -> Option<&ChangedWindowInfo> {
        let entry = self.mini_list.as_ref()?.entry(index)?;
        self.changed_windows
            .get(index)
            .filter(|row| row.token == entry.token && row.window.identity() == entry.identity)
    }

    pub(super) unsafe fn queue_mini_selection(&mut self, index: i32) {
        if !self.mini_mode || self.mini_detail.is_some() || self.picking || index < 0 {
            return;
        }
        self.pending_mini_selection = self
            .mini_row(index as usize)
            .map(|row| (row.window.clone(), row.token));
        if self.pending_mini_selection.is_some() {
            post(self.hwnd, EVENT_MINI_SELECT, next_interaction() as isize);
        }
    }

    pub(super) unsafe fn queue_mini_activation(&mut self) {
        self.pending_mini_activation = None;
        if !self.mini_mode || self.settings_page || self.picking || !self.selected_valid {
            return;
        }
        self.pending_mini_activation = self.mini_detail.clone();
        if self.pending_mini_activation.is_some() {
            post(
                self.hwnd,
                EVENT_MINI_ACTIVATE,
                interaction_version() as isize,
            );
        }
    }
}
