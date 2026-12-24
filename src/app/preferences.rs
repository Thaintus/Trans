use super::controls::{control_caption, set_button_selected, set_text};
use super::layout::main_window_geometry;
use super::messages::set_restore_binding;
use super::*;

impl App {
    pub(super) unsafe fn show_page(&mut self, settings: bool) {
        if settings && self.mini_mode {
            // 设置页临时借用普通布局，保留迷你方向和各自的窗口位置
            if !self.resize_for_layout(false, self.mini_horizontal) {
                return;
            }
            self.settings_from_mini = true;
        } else if !settings && self.settings_from_mini {
            self.set_mini_mode(true);
            return;
        }
        self.cancel_picker();
        self.hide_path_tooltip();
        if settings {
            self.discard_window_options();
            self.clear_current_selection();
        }
        if self.settings_page != settings {
            // 页面切换后重新计算可见内容和固定底栏
            self.layout_size = None;
        }
        self.settings_page = settings;
        self.sync_container_tooltip();
        if settings {
            self.sync_autostart(None);
            self.sync_settings_transparency(false);
        } else {
            self.refresh_managed_windows();
        }
        self.layout();
        set_button_selected(self.control(ID_SETTINGS), settings);
        self.update_page_visibility();
        SetFocus(self.control(if settings {
            ID_LANGUAGE
        } else if self.mini_mode {
            self.mini_focus_control()
        } else {
            ID_PICK
        }));
        MAIN_REDRAW.with(WindowRedraw::request);
    }

    unsafe fn sync_container_tooltip(&mut self) {
        if !self.settings_page {
            self.container_tooltip = None;
            return;
        }
        let button = self.control(ID_DEFAULT_CONTAINER);
        let caption = tr(
            "只自动托管支持嵌入的窗口。其他窗口可在列表中右键选择「启用兼容联动」",
            "Only compatible windows are embedded automatically. Right-click others for linked mode.",
        );
        if let Some(tooltip) = &mut self.container_tooltip {
            tooltip.update_caption(self.hwnd, button, caption);
        } else {
            self.container_tooltip = ControlTooltip::new(self.hwnd, button, caption);
        }
    }

    pub(super) unsafe fn apply_language_text(&mut self) {
        self.hide_path_tooltip();
        self.sync_container_tooltip();
        for control in &self.controls {
            if control.id == ID_TARGET && self.selected.is_some() {
                continue;
            }
            if let Some(caption) = control_caption(control.id) {
                set_text(control.hwnd, caption);
            }
        }
        set_text(
            self.control(ID_CHANGED_TITLE),
            &format!(
                "{} · {}",
                tr("窗口列表", "Windows"),
                self.changed_windows.len()
            ),
        );
        let list = self.control(ID_CHANGED_LIST);
        for (index, name) in [tr("窗口名称", "Window"), tr("透明度", "%"), "PID"]
            .iter()
            .enumerate()
        {
            let mut text = wide(name);
            let column = LVCOLUMNW {
                mask: LVCF_TEXT,
                pszText: text.as_mut_ptr(),
                ..zeroed()
            };
            SendMessageW(
                list,
                LVM_SETCOLUMNW,
                index,
                &column as *const LVCOLUMNW as isize,
            );
        }
        let pick = self.control(ID_PICK);
        if let Some(tooltip) = &mut self.picker_tooltip {
            tooltip.update_caption(
                self.hwnd,
                pick,
                tr("按住并拖动，选择窗口", "Hold and drag to pick a window"),
            );
        }
        let refresh = self.control(ID_REFRESH);
        if let Some(tooltip) = &mut self.refresh_tooltip {
            tooltip.update_caption(
                self.hwnd,
                refresh,
                tr("刷新窗口列表", "Refresh window list"),
            );
        }
        let mini_open = self.control(ID_MINI_OPEN);
        if let Some(tooltip) = &mut self.mini_open_tooltip {
            tooltip.update_caption(
                self.hwnd,
                mini_open,
                tr("打开该应用窗口", "Open this app window"),
            );
        }
        self.sync_language_selection();
        self.sync_name_button();
        self.sync_mini_button();
        self.sync_topmost_button();
        self.update_mini_view();
        InvalidateRect(self.control(ID_HOTKEY_INPUT), null(), 0);
    }

    unsafe fn sync_name_button(&mut self) {
        let button = self.control(ID_SHOW_WINDOW_NAME);
        let caption = if self.settings.show_window_name {
            tr("隐藏顶部窗口名称", "Hide the window name above")
        } else {
            tr("显示顶部窗口名称", "Show the window name above")
        };
        set_text(button, caption);
        set_button_selected(button, self.settings.show_window_name);
        if let Some(tooltip) = &mut self.name_tooltip {
            tooltip.update_caption(self.hwnd, button, caption);
        }
    }

    pub(super) unsafe fn sync_topmost_button(&mut self) {
        let button = self.control(ID_TOPMOST);
        if button.is_null() {
            return;
        }
        let topmost = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
        let caption = if topmost {
            tr("已置顶，点击取消置顶", "On top — click to turn off")
        } else {
            tr("未置顶，点击置顶", "Not on top — click to turn on")
        };
        set_button_selected(button, topmost);
        if read_text(button) != caption {
            set_text(button, caption);
            if let Some(tooltip) = &mut self.topmost_tooltip {
                tooltip.update_caption(self.hwnd, button, caption);
            }
        }
    }

    pub(super) unsafe fn toggle_topmost(&mut self) {
        let topmost = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
        let changed = SetWindowPos(
            self.hwnd,
            if topmost {
                HWND_NOTOPMOST
            } else {
                HWND_TOPMOST
            },
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        let error = if changed == 0 {
            Some(GetLastError())
        } else {
            None
        };
        // 按实际窗口状态更新图标，失败时不会显示为已切换
        self.sync_topmost_button();
        if let Some(error) = error {
            self.report_error(&format!(
                "{} {error}",
                tr(
                    "无法切换窗口置顶状态，Windows 错误码",
                    "Cannot change the always-on-top state; Windows error"
                )
            ));
        }
    }

    pub(super) unsafe fn sync_language_selection(&self) {
        let index = match self.settings.language {
            Language::Chinese => 0,
            Language::English => 1,
        };
        SendMessageW(self.control(ID_LANGUAGE), CB_SETCURSEL, index, 0);
    }

    pub(super) unsafe fn change_language(&mut self, language: Language) {
        if self.settings.language == language {
            self.sync_language_selection();
            return;
        }
        let mut settings = self.settings.clone();
        settings.language = language;
        settings.self_transparency = self.self_transparency;
        if let Err(error) = settings.save() {
            self.sync_language_selection();
            self.report_error(&error);
            return;
        }
        self.settings = settings;
        set_language(language);
        self.apply_language_text();
        self.sync_autostart(None);
        // 只有无标题窗口的占位文字会随语言变化
        if !self.settings.privacy_mode {
            let list = self.control(ID_CHANGED_LIST);
            for (index, row) in self.changed_windows.iter().enumerate() {
                if row.window.title.trim().is_empty()
                    && !set_list_cell(list, index, 0, &display_title(&row.window))
                {
                    self.changed_list_dirty = true;
                    break;
                }
            }
        }
        if self.changed_list_dirty {
            self.refresh_changed_list(false);
        }
        if let Some(window) = &self.selected {
            set_text(self.control(ID_TARGET), &display_title(window));
        }
        self.layout_size = None;
        self.layout();
    }

    pub(super) fn saved_window_geometry(
        &self,
        mini: bool,
        horizontal: bool,
    ) -> Option<WindowGeometry> {
        if !mini {
            self.last_main_window
        } else if horizontal {
            self.last_mini_horizontal_window
        } else {
            self.last_mini_window
        }
    }

    pub(super) unsafe fn remember_main_window_geometry(&mut self) {
        if let Some(geometry) = main_window_geometry(self.hwnd) {
            if self.mini_mode && self.mini_horizontal {
                self.last_mini_horizontal_window = Some(geometry);
            } else if self.mini_mode {
                self.last_mini_window = Some(geometry);
                self.mini_geometry_vertical = true;
            } else {
                self.last_main_window = Some(geometry);
            }
        }
    }

    pub(super) unsafe fn save_current_settings(&mut self) -> Result<(), String> {
        self.remember_main_window_geometry();
        let mini_mode = self.mini_mode || self.settings_from_mini;
        if self.settings.self_transparency == self.self_transparency
            && self.settings.main_window == self.last_main_window
            && self.settings.mini_window == self.last_mini_window
            && self.settings.mini_horizontal_window == self.last_mini_horizontal_window
            && self.settings.mini_mode == mini_mode
            && self.settings.mini_horizontal == self.mini_horizontal
            && self.settings.mini_vertical_layout == self.mini_geometry_vertical
        {
            return Ok(());
        }
        let mut settings = self.settings.clone();
        settings.self_transparency = self.self_transparency;
        settings.main_window = self.last_main_window;
        settings.mini_window = self.last_mini_window;
        settings.mini_horizontal_window = self.last_mini_horizontal_window;
        settings.mini_mode = mini_mode;
        settings.mini_horizontal = self.mini_horizontal;
        settings.mini_vertical_layout = self.mini_geometry_vertical;
        settings.save()?;
        self.settings = settings;
        Ok(())
    }

    pub(super) unsafe fn set_checked(&self, id: i32, checked: bool) {
        SendMessageW(
            self.control(id),
            BM_SETCHECK,
            if checked { BST_CHECKED } else { BST_UNCHECKED } as usize,
            0,
        );
    }

    pub(super) unsafe fn checked(&self, id: i32) -> bool {
        SendMessageW(self.control(id), BM_GETCHECK, 0, 0) == BST_CHECKED as isize
    }

    pub(super) unsafe fn hide_path_tooltip(&self) -> bool {
        self.path_tooltip.as_ref().is_some_and(|tip| tip.hide())
    }

    pub(super) unsafe fn sync_autostart(&mut self, requested: Option<bool>) {
        // 切换语言或变更旧路径状态后重新测量标题
        self.autostart_width = None;
        self.layout_size = None;
        let control = self.control(ID_AUTOSTART);
        // 隔离实例使用单独的配置目录，但登录启动项仍由同一 Windows 用户共享
        if self.smoke {
            EnableWindow(control, 0);
            return;
        }
        // 变更后以 Windows 登记状态为准，失败时也回读，避免勾选状态失真
        let change = requested.map(autostart::set_enabled).transpose();
        let state = match autostart::state() {
            Ok(state) => state,
            Err(error) => {
                self.set_checked(ID_AUTOSTART, false);
                EnableWindow(control, 0);
                self.report_error(&error);
                return;
            }
        };
        let caption = if state == autostart::State::OtherLocation {
            tr("开机自启（旧路径）", "Start with Windows (old path)")
        } else {
            control_caption(ID_AUTOSTART).unwrap()
        };
        set_text(control, caption);
        self.set_checked(ID_AUTOSTART, state != autostart::State::Disabled);
        EnableWindow(control, 1);
        if let Err(error) = change {
            self.report_error(&error);
        }
    }

    pub(super) unsafe fn set_display_option(&mut self, id: i32) {
        let mut settings = self.settings.clone();
        match id {
            ID_SHOW_ICONS => settings.show_icons = self.checked(id),
            ID_SHOW_WINDOW_NAME => settings.show_window_name = !self.settings.show_window_name,
            ID_PRIVACY => settings.privacy_mode = self.checked(id),
            _ => return,
        }
        settings.self_transparency = self.self_transparency;
        if let Err(error) = settings.save() {
            if id == ID_SHOW_WINDOW_NAME {
                self.sync_name_button();
            } else {
                self.set_checked(
                    id,
                    match id {
                        ID_SHOW_ICONS => self.settings.show_icons,
                        _ => self.settings.privacy_mode,
                    },
                );
            }
            self.report_error(&error);
            return;
        }
        self.settings = settings;
        if id == ID_SHOW_WINDOW_NAME {
            self.sync_name_button();
            self.update_page_visibility();
            RedrawWindow(
                self.hwnd,
                null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_ERASE,
            );
            return;
        }
        self.refresh_changed_list(true);
    }

    pub(super) unsafe fn set_default_container(&mut self) {
        let mut settings = self.settings.clone();
        settings.default_container = self.checked(ID_DEFAULT_CONTAINER);
        settings.self_transparency = self.self_transparency;
        if let Err(error) = settings.save() {
            self.set_checked(ID_DEFAULT_CONTAINER, self.settings.default_container);
            self.report_error(&error);
            return;
        }
        self.settings = settings;
    }

    pub(super) unsafe fn load_preset_controls(&self) {
        for (index, value) in self.settings.preset_levels.iter().enumerate() {
            set_text(
                self.control(ID_PRESET_INPUT + index as i32),
                &value.to_string(),
            );
        }
    }

    pub(super) unsafe fn save_preset_levels(&mut self) {
        let mut levels = [0_u8; 5];
        for (index, level) in levels.iter_mut().enumerate() {
            let input = self.control(ID_PRESET_INPUT + index as i32);
            let text = read_text(input);
            let text = text.trim();
            let value = (!text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()))
                .then(|| text.parse::<u8>().ok())
                .flatten()
                .filter(|value| *value <= 100);
            let Some(value) = value else {
                self.report_error(&format!(
                    "{} {} {}",
                    tr("预设档位", "Preset"),
                    index + 1,
                    tr(
                        "必须为 0 到 100 的整数",
                        "must be an integer between 0 and 100"
                    )
                ));
                SetFocus(input);
                SendMessageW(input, EM_SETSEL, 0, -1);
                return;
            };
            *level = value;
        }
        let mut settings = self.settings.clone();
        settings.preset_levels = levels;
        settings.self_transparency = self.self_transparency;
        if let Err(error) = settings.save() {
            self.report_error(&error);
            return;
        }
        self.settings = settings;
        self.load_preset_controls();
        for (index, value) in self.settings.preset_levels.iter().enumerate() {
            set_text(self.control(ID_PRESET + index as i32), &format!("{value}%"));
        }
        self.update_enabled();
    }

    pub(super) unsafe fn load_hotkey_controls(&self) {
        let hotkey = self.settings.restore_hotkey;
        self.set_checked(ID_HOTKEY_ENABLED, hotkey.is_some());
        let value = hotkey.map(|key| key.to_control().unwrap_or(0)).unwrap_or(0);
        SendMessageW(
            self.control(ID_HOTKEY_INPUT),
            HKM_SETHOTKEY,
            value as usize,
            0,
        );
        self.enable_hotkey_controls();
    }

    pub(super) unsafe fn enable_hotkey_controls(&self) {
        let enabled = self.checked(ID_HOTKEY_ENABLED);
        EnableWindow(self.control(ID_HOTKEY_INPUT), enabled as i32);
    }

    pub(super) unsafe fn save_hotkey(&mut self) {
        let requested = if self.checked(ID_HOTKEY_ENABLED) {
            let value = SendMessageW(self.control(ID_HOTKEY_INPUT), HKM_GETHOTKEY, 0, 0) as u16;
            match Hotkey::from_control(value) {
                Ok(Some(key)) => Some(key),
                Ok(None) => {
                    self.report_error(tr(
                        "请按下要使用的快捷键，或取消启用后保存",
                        "Press the shortcut you want to use, or turn off Enabled and save",
                    ));
                    return;
                }
                Err(error) => {
                    self.report_error(&error);
                    return;
                }
            }
        } else {
            None
        };
        let previous = self.settings.restore_hotkey;
        let mut settings = self.settings.clone();
        settings.restore_hotkey = requested;
        settings.self_transparency = self.self_transparency;
        // 保存时先验证系统能注册该键，再按当前焦点决定是否暂停
        let saved = set_restore_binding(self.hwnd, requested, null_mut())
            .and_then(|_| set_restore_binding(self.hwnd, requested, GetFocus()))
            .and_then(|_| settings.save());
        match saved {
            Ok(()) => {
                self.settings = settings;
                self.load_hotkey_controls();
            }
            Err(error) => {
                let rollback = set_restore_binding(self.hwnd, previous, GetFocus());
                self.load_hotkey_controls();
                self.report_error(&error);
                if let Err(error) = rollback {
                    self.report_error(&error);
                }
            }
        }
    }

    unsafe fn sync_settings_transparency(&self, keep_draft: bool) {
        sync_slider_position(self.control(ID_SETTINGS_SLIDER), self.self_transparency);
        if keep_draft {
            return;
        }
        let input = self.control(ID_SETTINGS_PERCENT);
        let mut digits = percent_text(self.self_transparency);
        // 百分号由输入框边缘绘制，原生编辑区只保留数字
        let count = if self.self_transparency < 10 { 1 } else { 2 };
        let mut current = [0u16; 4];
        if GetWindowTextW(input, current.as_mut_ptr(), current.len() as i32) as usize != count
            || current[..count] != digits[..count]
        {
            digits[count] = 0;
            SetWindowTextW(input, digits.as_ptr());
        }
    }

    pub(super) unsafe fn apply_settings_percent(&mut self, commit: bool) {
        let input = self.control(ID_SETTINGS_PERCENT);
        let value = read_text(input).parse::<u16>().ok();
        let max = u16::from(MAX_SELF_TRANSPARENCY);
        let percent = match value {
            Some(value) if value <= max => value as u8,
            Some(_) if commit => MAX_SELF_TRANSPARENCY,
            None if commit => self.self_transparency,
            _ => return,
        };
        self.update_self_transparency(percent, commit, !commit);
    }

    pub(super) unsafe fn set_self_transparency(&mut self, percent: u8, save: bool) {
        self.update_self_transparency(percent, save, false);
    }

    unsafe fn update_self_transparency(&mut self, percent: u8, save: bool, editing: bool) {
        let percent = percent.min(MAX_SELF_TRANSPARENCY);
        if percent != self.self_transparency {
            match apply_self_transparency(self.hwnd, percent, self.self_transparency) {
                Ok(()) => {
                    self.self_transparency = percent;
                    SetWindowTextW(self.control(ID_SELF_LABEL), percent_text(percent).as_ptr());
                }
                Err(error) => self.report_error(&error),
            }
        }
        sync_slider_position(self.control(ID_SELF_SLIDER), self.self_transparency);
        if self.settings_page {
            // 有效输入实时预览，保留光标、选区及前导零
            self.sync_settings_transparency(editing && percent == self.self_transparency);
        }
        if save && self.settings.self_transparency != self.self_transparency {
            if let Err(error) = self.save_current_settings() {
                self.report_error(&format!(
                    "{error}\n{}",
                    tr("本次透明度已应用，重新启动后仍使用上次保存的值", "The current transparency was applied; restarting will use the previously saved value")
                ));
            }
        }
    }

    pub(super) unsafe fn sync_tray_options(&self) {
        self.set_checked(ID_CLOSE_TO_TRAY, self.settings.close_to_tray);
        self.set_checked(ID_HIDE_FROM_TASKBAR, self.settings.hide_from_taskbar);
        EnableWindow(
            self.control(ID_HIDE_FROM_TASKBAR),
            self.settings.close_to_tray as i32,
        );
    }

    pub(super) unsafe fn save_tray_options(&mut self) -> Result<(), String> {
        let mut settings = self.settings.clone();
        settings.close_to_tray = self.checked(ID_CLOSE_TO_TRAY);
        settings.hide_from_taskbar = settings.close_to_tray && self.checked(ID_HIDE_FROM_TASKBAR);
        settings.self_transparency = self.self_transparency;

        // 托盘入口已就绪才能隐藏主窗口的任务栏按钮，其他受管窗口不参与
        if settings.hide_from_taskbar {
            self.ensure_tray()?;
        }
        let changed = settings.hide_from_taskbar != self.settings.hide_from_taskbar;
        let taskbar = if changed
            && IsWindowVisible(self.hwnd) != 0
            && self.tray.as_ref().is_some_and(TrayIcon::is_added)
        {
            let taskbar = TaskbarList::new()?;
            taskbar.set_hidden(self.hwnd, settings.hide_from_taskbar)?;
            Some(taskbar)
        } else {
            None
        };
        if let Err(error) = settings.save() {
            if let Some(taskbar) = taskbar {
                if let Err(rollback) =
                    taskbar.set_hidden(self.hwnd, self.settings.hide_from_taskbar)
                {
                    return Err(format!("{error}\n{rollback}"));
                }
            }
            return Err(error);
        }
        self.settings = settings;
        self.taskbar_hide_failed = false;
        Ok(())
    }

    pub(super) unsafe fn reapply_main_taskbar(&mut self) {
        if !self.settings.hide_from_taskbar
            || !self.tray.as_ref().is_some_and(TrayIcon::is_added)
            || IsWindowVisible(self.hwnd) == 0
        {
            return;
        }
        // 只在窗口重新显示或 Explorer 重建按钮时处理，不轮询任务栏
        match TaskbarList::new().and_then(|bar| bar.set_hidden(self.hwnd, true)) {
            Ok(()) => self.taskbar_hide_failed = false,
            Err(error) if !self.taskbar_hide_failed => {
                self.taskbar_hide_failed = true;
                self.report_error(&error);
            }
            Err(_) => {}
        }
    }
}
