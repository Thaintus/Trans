use super::controls::{set_button_selected, set_text};
use super::layout::fit_list_columns;
use super::*;

impl App {
    pub(super) unsafe fn display_name(&mut self, index: usize) -> Rc<str> {
        let row = &self.changed_windows[index];
        if !self.settings.privacy_mode {
            return display_title(&row.window);
        }
        let name = (|| {
            if self.privacy_names.is_none() {
                self.privacy_names = Some(PrivacyNames::new()?);
            }
            self.privacy_names.as_mut().unwrap().title(&row.window)
        })();
        match name {
            Ok(name) => name,
            Err(error) => {
                if !self.privacy_error_reported {
                    self.privacy_error_reported = true;
                    self.report_error(&format!(
                        "{error}\n{}",
                        tr(
                            "无法生成隐私码的窗口显示为 ???????",
                            "Windows without an available private name are shown as ???????"
                        )
                    ));
                }
                "???????".into()
            }
        }
    }

    pub(super) unsafe fn maintain_taskbar_state(&mut self) {
        let failures = self.controller.reapply_taskbar_hidden();
        self.report_taskbar_failures(failures);
    }

    unsafe fn report_taskbar_failures(&mut self, failures: Vec<String>) {
        if failures.is_empty() {
            self.last_taskbar_error = None;
        } else {
            let error = failures.join("\n");
            if self.last_taskbar_error.as_ref() != Some(&error) {
                self.report_error(&error);
                self.last_taskbar_error = Some(error);
            }
        }
    }

    unsafe fn ensure_window_events(&mut self) -> Result<(), String> {
        if self.window_events.is_none() {
            self.window_events = Some(WindowEvents::new(self.hwnd, TARGET_ACTIVITY_MESSAGE)?);
        }
        Ok(())
    }

    pub(super) unsafe fn set_container_mode(
        &mut self,
        window: &WindowInfo,
        mode: Option<HostingMode>,
    ) -> Result<(), String> {
        if mode.is_some() {
            self.ensure_window_events()?;
            self.window_events
                .as_mut()
                .unwrap()
                .watch_container_locations()?;
        }
        self.controller.set_container_mode(window, mode)
    }

    unsafe fn sync_window_event_targets(&mut self) {
        let Some(events) = &mut self.window_events else {
            return;
        };
        // 以控制器的登记记录为准，容器恢复未完成时仍需监听
        KillTimer(self.hwnd, TIMER_TARGET_ACTIVITY);
        if self.controller.is_empty() {
            self.window_events = None;
            return;
        }
        events.set_targets(self.controller.event_targets());
        self.arm_activity_timer();
    }

    unsafe fn arm_activity_timer(&mut self) {
        let delay = self
            .window_events
            .as_ref()
            .and_then(WindowEvents::next_delay_ms);
        if let Some(delay) = delay {
            if SetTimer(self.hwnd, TIMER_TARGET_ACTIVITY, delay, None) == 0 {
                KillTimer(self.hwnd, TIMER_TARGET_ACTIVITY);
                if !self.activity_timer_error {
                    self.activity_timer_error = true;
                    self.report_error(tr(
                        "无法安排窗口透明度恢复检查",
                        "Could not schedule the window transparency recovery check",
                    ));
                }
            } else {
                self.activity_timer_error = false;
            }
        }
    }

    pub(super) unsafe fn process_target_activity(&mut self) {
        let Some(events) = &mut self.window_events else {
            return;
        };
        let updates = events.take_ready(self.picking);
        let mut refresh = updates.refresh_list || self.changed_list_dirty;
        let mut errors = Vec::new();
        for &(hwnd, token) in &updates.ready {
            refresh |= self.controller.maintain_window(hwnd, token, &mut errors);
        }
        let taskbar_failures = (!updates.taskbar.is_empty()).then(|| {
            self.controller
                .maintain_taskbar_hidden(&updates.taskbar, true)
        });
        let deferred_containers = updates.deferred_containers;
        let renamed = updates.renamed;
        refresh |= !errors.is_empty();
        for error in errors {
            self.report_error(&error);
        }
        if let Some(failures) = taskbar_failures {
            self.report_taskbar_failures(failures);
        }
        // 纯位置变化只同步目标宿主，发生错误或移除失效登记时立即修正列表
        if refresh
            || self.controller.len() != self.changed_windows.len()
            || renamed.is_some_and(|(hwnd, token)| !self.refresh_renamed_row(hwnd, token))
        {
            self.refresh_managed_windows_with_sync(deferred_containers);
        } else {
            // 中间补检只重新安排下一次检查，不遍历全部窗口或重绘列表
            self.arm_activity_timer();
        }
    }

    pub(super) unsafe fn refresh_managed_windows(&mut self) {
        self.refresh_managed_windows_with_sync(true);
    }

    pub(super) unsafe fn refresh_managed_windows_with_sync(&mut self, sync_containers: bool) {
        self.pending_container_sync |= sync_containers;
        if self.picking {
            // 拖动期间合并通知，结束或取消时补齐列表更新
            self.pending_window_refresh = true;
            self.sync_window_event_targets();
            return;
        }
        self.pending_window_refresh = false;
        if std::mem::take(&mut self.pending_container_sync) {
            self.refresh_changed_list(false);
        } else {
            self.refresh_changed_list_display(false);
        }
    }

    unsafe fn sync_changed_selection(&self) {
        let target = self
            .pending_changed_selection
            .as_ref()
            .or(self.selected.as_ref());
        let index = target.and_then(|target| {
            self.changed_windows
                .iter()
                .position(|row| same_window(&row.window, target))
        });
        crate::ui::list_layout::select_row(self.control(ID_CHANGED_LIST), index);
    }

    pub(super) unsafe fn refresh_changed_list(&mut self, force: bool) {
        if !self.picking {
            // 选窗成功也会走完整刷新，无需再消费拖动时合并的通知
            self.pending_window_refresh = false;
            self.pending_container_sync = false;
        }
        for error in self.controller.sync_containers() {
            self.report_error(&error);
        }
        self.refresh_changed_list_display(force);
    }

    // 仅在行身份和令牌已核对后调用，写入失败交给完整刷新重建
    unsafe fn write_row_percent(&mut self, index: usize) -> bool {
        let percent = self.changed_windows[index].transparency;
        if !set_list_percent(self.control(ID_CHANGED_LIST), index, percent) {
            self.changed_list_dirty = true;
            return false;
        }
        if self.mini_mode {
            let synced = self.mini_row(index).is_some()
                && self
                    .mini_list
                    .as_mut()
                    .is_some_and(|list| list.update_percent(index, percent));
            if !synced {
                self.sync_mini_list();
            }
        }
        true
    }

    unsafe fn refresh_renamed_row(&mut self, hwnd: HWND, token: usize) -> bool {
        let Ok(index) = self
            .changed_windows
            .binary_search_by_key(&token, |row| row.token)
        else {
            return false;
        };
        let old = &self.changed_windows[index];
        if old.window.hwnd != hwnd {
            return false;
        }
        let mut row = old.clone();
        if !self.controller.refresh_row(&mut row)
            || row.badges_changed(old)
            || self.selection_invalid()
        {
            return false;
        }
        let previous = std::mem::replace(&mut self.changed_windows[index], row);
        self.update_changed_row(index, &previous)
            && !(self.mini_mode && self.mini_list.as_ref().is_some_and(|list| list.dirty()))
    }

    fn selection_invalid(&self) -> bool {
        self.selected
            .as_ref()
            .is_some_and(|selected| self.controller.validate_selection(selected).is_err())
    }

    unsafe fn update_changed_row(&mut self, index: usize, old: &ChangedWindowInfo) -> bool {
        let percent = self.changed_windows[index].transparency;
        if old.transparency != percent {
            if !self.write_row_percent(index) {
                return false;
            }
            if percent != self.last_percent
                && self
                    .selected
                    .as_ref()
                    .is_some_and(|selected| same_window(selected, &old.window))
                && !self.picking
                && GetCapture() != self.control(target_slider_id())
            {
                self.show_percent(percent);
            }
        }
        if old.window.title != self.changed_windows[index].window.title {
            let title = self.display_name(index);
            if !set_list_cell(self.control(ID_CHANGED_LIST), index, 0, &title) {
                self.changed_list_dirty = true;
                return false;
            }
            if let Some(selected) = self
                .selected
                .as_mut()
                .filter(|w| same_window(w, &old.window))
            {
                selected
                    .title
                    .clone_from(&self.changed_windows[index].window.title);
                let caption = display_title(selected);
                set_text(self.control(ID_TARGET), &caption);
            }
            if self.mini_mode {
                if self.mini_detail_index() == Some(index) {
                    set_text(self.control(ID_MINI_TITLE), &title);
                }
                if let Some(list) = &mut self.mini_list {
                    list.update_title(index, &self.changed_windows[index], title);
                }
            }
        }
        true
    }

    pub(super) unsafe fn refresh_changed_list_display(&mut self, force: bool) {
        let rows = self.controller.changed_windows();
        // 显示刷新不触发容器同步，普通模式补检结束时也不带动容器维护
        self.sync_window_event_targets();
        if self.selection_invalid() {
            // 所有刷新入口都清理失效选择，不依赖关闭通知前的旧列表
            self.selected = None;
            self.selected_valid = false;
            self.controller.clear_selection();
            set_text(self.control(ID_TARGET), tr("未选择窗口", "No selection"));
            self.show_percent(0);
            self.sync_changed_selection();
            self.update_enabled();
            self.update_mini_view();
        }
        let same_order = rows.len() == self.changed_windows.len()
            && rows
                .iter()
                .zip(&self.changed_windows)
                .all(|(left, right)| left.matches(&right.window, right.token));
        let badges_changed = !same_order
            || rows
                .iter()
                .zip(&self.changed_windows)
                .any(|(left, right)| left.badges_changed(right));
        let previous = std::mem::replace(&mut self.changed_windows, rows);
        if badges_changed {
            theme::set_window_badges(self.changed_windows.iter().map(|row| {
                (
                    row.window.hwnd as usize,
                    theme::WindowBadges {
                        hidden: row.taskbar_hidden,
                        topmost: row.topmost,
                        container: row.container_mode.map(HostingMode::icon),
                    },
                )
            }));
        }
        if !force && !self.changed_list_dirty && same_order {
            for (index, old) in previous.iter().enumerate() {
                if !self.update_changed_row(index, old) {
                    break;
                }
            }
            if !self.changed_list_dirty {
                if badges_changed {
                    InvalidateRect(self.control(ID_CHANGED_LIST), null(), 0);
                    if self.mini_mode {
                        InvalidateRect(self.control(ID_MINI_LIST), null(), 0);
                    }
                }
                if self.mini_mode && self.mini_list.as_ref().is_some_and(|list| list.dirty()) {
                    self.sync_mini_list();
                }
                return;
            }
        }
        self.rebuild_changed_list(&previous);
        drop(previous);
        let target = self.control(ID_TARGET);
        if let Some(selected) = &mut self.selected {
            let row = self
                .changed_windows
                .iter()
                .find(|row| same_window(&row.window, selected));
            let percent = if let Some(row) = row {
                selected.title.clone_from(&row.window.title);
                Some(row.transparency)
            } else {
                // 恢复完成会移除管理记录，但当前选择可能仍有效
                self.controller.transparency_of(selected).ok()
            };
            set_text(target, &display_title(selected));
            if let Some(percent) = percent {
                if row.is_none()
                    || (!self.picking
                        && GetCapture() != self.control(ID_SLIDER)
                        && GetCapture() != self.control(ID_MINI_SLIDER))
                {
                    self.show_percent(percent);
                }
            }
        }
        self.update_enabled();
        if self.mini_mode && self.changed_list_dirty {
            // 主列表写入失败时，迷你列表仍可独立重建
            self.sync_mini_list();
        }
        self.update_mini_view();
        if !same_order {
            self.rebuild_window_options(false);
        }
    }

    unsafe fn populate_changed_list(&mut self, list: HWND) -> bool {
        if SendMessageW(list, LVM_DELETEALLITEMS, 0, 0) == 0 {
            return false;
        }
        if let Some(icons) = &mut self.icons {
            icons.sync(
                self.changed_windows
                    .iter()
                    .map(|row| (&row.window, row.token)),
            );
        }
        let mut text = Vec::new();
        let mut mini_entries = self
            .mini_mode
            .then(|| Vec::with_capacity(self.changed_windows.len()));
        for index in 0..self.changed_windows.len() {
            let entry = self.list_entry(index);
            let row = &self.changed_windows[index];
            if !crate::ui::list_layout::insert_row(
                list,
                index,
                row.window.hwnd,
                entry.image,
                &entry.title,
                &mut text,
            ) || !crate::ui::list_layout::set_list_pid(list, index, row.window.process_id)
                || !set_list_percent(list, index, row.transparency)
            {
                return false;
            }
            if let Some(entries) = &mut mini_entries {
                entries.push(entry);
            }
        }
        if let Some(entries) = mini_entries {
            self.apply_mini_entries(entries);
        }
        true
    }

    pub(super) unsafe fn rebuild_changed_list(&mut self, previous: &[ChangedWindowInfo]) {
        let list = self.control(ID_CHANGED_LIST);
        let top = SendMessageW(list, LVM_GETTOPINDEX, 0, 0).max(0) as usize;
        let top_window = previous.get(top);
        let need_icons = self.settings.show_icons && !self.changed_windows.is_empty();
        if self.icons.is_some() && (!need_icons || self.changed_list_dirty) {
            SendMessageW(list, LVM_SETIMAGELIST, LVSIL_SMALL as usize, 0);
            SendMessageW(
                self.control(ID_MINI_LIST),
                LVM_SETIMAGELIST,
                LVSIL_SMALL as usize,
                0,
            );
            self.icons = None;
        }
        if need_icons && self.icons.is_none() {
            match IconList::new(self.dpi.max(96)) {
                Ok(icons) => {
                    SendMessageW(
                        list,
                        LVM_SETIMAGELIST,
                        LVSIL_SMALL as usize,
                        icons.image_list(),
                    );
                    SendMessageW(
                        self.control(ID_MINI_LIST),
                        LVM_SETIMAGELIST,
                        LVSIL_SMALL as usize,
                        icons.image_list(),
                    );
                    self.icons = Some(icons);
                }
                Err(error) => self.report_error(&error),
            }
        }
        // 只暂停可见列表，WM_SETREDRAW(TRUE) 会使隐藏的设置页列表重新可见
        let suspend_redraw = GetWindowLongPtrW(list, GWL_STYLE) as u32 & WS_VISIBLE != 0;
        if suspend_redraw {
            SendMessageW(list, WM_SETREDRAW, 0, 0);
        }
        self.changed_list_dirty = !self.populate_changed_list(list);
        if self.changed_list_dirty {
            // 清除旧行和写入整行均成功后才允许按行操作
            SendMessageW(list, LVM_DELETEALLITEMS, 0, 0);
            self.report_error(tr(
                "无法更新窗口列表，请点击刷新重试",
                "Cannot update the window list; click Refresh to try again",
            ));
        } else {
            self.sync_changed_selection();
            if !self.changed_windows.is_empty() {
                let target_top = top_window
                    .and_then(|anchor| self.changed_index(&anchor.window, anchor.token))
                    .unwrap_or_else(|| top.min(self.changed_windows.len() - 1));
                crate::ui::list_layout::restore_top_row(list, target_top);
            }
        }
        // 先按新行数收敛列宽，避免恢复重绘时原生列表先生成横向滚动条
        fit_list_columns(list);
        if suspend_redraw {
            SendMessageW(list, WM_SETREDRAW, 1, 0);
            fit_list_columns(list);
        }
        set_text(
            self.control(ID_CHANGED_TITLE),
            &format!(
                "{} · {}",
                tr("窗口列表", "Windows"),
                self.changed_windows.len()
            ),
        );
        InvalidateRect(list, null(), 1);
    }

    pub(super) unsafe fn refresh(&mut self) {
        // 即将重新枚举，避免受管窗口变化时先用旧候选重建一遍
        self.windows = None;
        self.refresh_changed_list(false);
        if let Some(selected) = self.selected.clone() {
            let tracked = self
                .changed_windows
                .iter()
                .find(|row| same_window(&row.window, &selected))
                .map(|row| row.window.clone());
            let current = tracked
                .or_else(|| control::describe_window(selected.hwnd))
                .filter(|current| same_window(current, &selected));
            self.select(current, false);
        }
        self.refresh_window_options();
        self.sync_changed_selection();
    }

    // 离开搜索界面后同时释放候选标题、身份列表和原生下拉项
    pub(super) unsafe fn discard_window_options(&mut self) {
        invalidate_window_search();
        WINDOW_CHOICE.set(None);
        if self.windows.take().is_some() {
            WINDOW_OPTIONS.set(Vec::new());
            set_combo_updating(true);
            SendMessageW(self.control(ID_WINDOWS), CB_RESETCONTENT, 0, 0);
            set_combo_updating(false);
        }
    }

    pub(super) unsafe fn refresh_window_options(&mut self) {
        if !self.mini_mode && !self.settings_page {
            self.windows = Some(control::enumerate_windows());
            self.rebuild_window_options(false);
        }
    }

    pub(super) unsafe fn rebuild_window_options(&mut self, open: bool) {
        if self.mini_mode || search_composing() {
            return;
        }
        let Some(windows) = &self.windows else {
            return;
        };
        let candidates = filter_windows(
            windows,
            |identity| self.controller.contains_identity(identity),
            &self.window_query,
            GetCurrentProcessId(),
        );
        let combo = self.control(ID_WINDOWS);
        let dropped = SendMessageW(combo, CB_GETDROPPEDSTATE, 0, 0) != 0;
        let mut start = 0u32;
        let mut end = 0u32;
        SendMessageW(
            combo,
            CB_GETEDITSEL,
            &mut start as *mut u32 as usize,
            &mut end as *mut u32 as isize,
        );
        set_combo_updating(true);
        SendMessageW(combo, CB_RESETCONTENT, 0, 0);
        let mut options = WINDOW_OPTIONS.take();
        options.clear();
        let mut failed = false;
        let mut text = Vec::new();
        for window in candidates {
            text.clear();
            text.extend(display_title(window).encode_utf16());
            text.extend("  ·  PID ".encode_utf16());
            text.extend_from_slice(crate::ui::list_layout::pid_text(
                window.process_id,
                &mut [0; 11],
            ));
            let inserted = SendMessageW(combo, CB_ADDSTRING, 0, text.as_ptr() as isize);
            if inserted != options.len() as isize {
                SendMessageW(combo, CB_RESETCONTENT, 0, 0);
                options.clear();
                failed = true;
                break;
            }
            options.push(window.identity());
        }
        if failed {
            self.report_error(tr(
                "无法更新窗口候选项，请点击刷新重试",
                "Cannot update the available windows; click Refresh to try again",
            ));
        }
        SendMessageW(combo, CB_SETCURSEL, usize::MAX, 0);
        set_text(combo, &self.window_query);
        let has_options = !options.is_empty();
        WINDOW_OPTIONS.set(options);
        let focused = GetFocus() == self.combo_edit || GetFocus() == combo;
        if focused && (open || dropped) && has_options && !self.settings_page && !self.picking {
            SendMessageW(combo, CB_SHOWDROPDOWN, 1, 0);
        }
        if focused {
            let length = self.window_query.encode_utf16().count() as u32;
            let range = start.min(length).min(u16::MAX as u32)
                | (end.min(length).min(u16::MAX as u32) << 16);
            SendMessageW(combo, CB_SETEDITSEL, 0, range as isize);
        }
        set_combo_updating(false);
    }

    pub(super) unsafe fn clear_current_selection(&mut self) {
        next_interaction();
        invalidate_window_search();
        self.pending_changed_selection = None;
        self.pending_changed_activation = None;
        self.pending_mini_activation = None;
        WINDOW_CHOICE.set(None);
        let combo = self.control(ID_WINDOWS);
        let clear_query = !self.window_query.is_empty()
            || GetWindowTextLengthW(combo) > 0
            || SendMessageW(combo, CB_GETCURSEL, 0, 0) >= 0;
        self.window_query.clear();
        set_combo_updating(true);
        SendMessageW(combo, CB_SHOWDROPDOWN, 0, 0);
        set_combo_updating(false);
        if self.selected.is_some() {
            self.select(None, false);
        } else {
            self.sync_changed_selection();
        }
        if clear_query {
            self.rebuild_window_options(false);
        }
    }

    pub(super) unsafe fn select(&mut self, selected: Option<WindowInfo>, track: bool) {
        // 刷新与恢复不能重新标记失效的选择，只有用户主动选窗可建立新的身份
        self.selected = if track {
            selected
        } else {
            selected.filter(|window| self.controller.validate_selection(window).is_ok())
        };
        self.selected_valid = false;
        if let Some(window) = self.selected.clone() {
            let title = display_title(&window);
            set_text(self.control(ID_TARGET), &title);
            let newly_added = track && !self.controller.is_changed(&window);
            let mut watched = if track {
                self.ensure_window_events()
                    .and_then(|_| self.controller.watch_selection(&window))
                    .and_then(|_| self.controller.track(&window))
            } else {
                self.controller.validate_selection(&window)
            };
            if watched.is_ok() && newly_added && self.settings.default_container {
                // 仅首次登记时尝试，失败和手动取消后重新选中都不会自动重试
                // 默认独立容器不代替用户选择兼容联动，不能嵌入时继续使用普通模式
                let enabled = self
                    .controller
                    .available_mode(&window)
                    .and_then(|mode| match mode {
                        HostingMode::Embedded => self.set_container_mode(&window, Some(mode)),
                        HostingMode::Linked => Ok(()),
                    });
                if let Err(error) = enabled {
                    self.report_error(&format!(
                        "{}\n{error}",
                        tr(
                            "默认启用独立容器失败，已保留窗口列表项",
                            "Could not enable the default container; the window remains in the list"
                        )
                    ));
                }
                watched = self.controller.validate_selection(&window);
            }
            let transparency = self.controller.transparency_of(&window);
            match (watched, transparency) {
                (Ok(()), Ok(percent)) => {
                    self.selected_valid = true;
                    self.show_percent(percent);
                }
                (Err(message), Ok(percent)) => {
                    self.show_percent(percent);
                    self.report_error(&message);
                }
                (Err(message), _) | (_, Err(message)) => {
                    self.show_percent(0);
                    self.report_error(&message);
                }
            }
        } else {
            self.controller.clear_selection();
            set_text(self.control(ID_TARGET), tr("未选择窗口", "No selection"));
            self.show_percent(0);
        }
        // 清空选择不改变受管窗口，恢复和手动刷新由调用方统一获取列表
        if track {
            self.refresh_changed_list(false);
        }
        self.sync_changed_selection();
        self.update_enabled();
        self.update_mini_view();
    }

    unsafe fn show_percent(&mut self, percent: u8) {
        for (id, position) in [(ID_SLIDER, percent), (ID_MINI_SLIDER, 100 - percent)] {
            sync_slider_position(self.control(id), position);
        }
        if self.last_percent == percent {
            return;
        }
        let previous = std::mem::replace(&mut self.last_percent, percent);
        SetWindowTextW(self.control(ID_VALUE), percent_text(percent).as_ptr());
        for (index, preset) in self.settings.preset_levels.iter().enumerate() {
            if *preset == previous || *preset == percent {
                set_button_selected(
                    self.control(ID_PRESET + index as i32),
                    self.selected_valid && percent == *preset,
                );
            }
        }
    }

    pub(super) unsafe fn apply_percent(&mut self, percent: u8, tracking: bool) {
        if self.picking || !self.selected_valid {
            return;
        }
        // 恢复最后一个窗口后仍可直接拖动，重新登记前先恢复监听
        if let Err(error) = self.ensure_window_events() {
            self.show_percent(self.last_percent);
            self.report_error(&error);
            return;
        }
        let Some(window) = self.selected.as_ref() else {
            return;
        };
        match self.controller.apply(window, percent) {
            Ok((token, was_maintained)) => {
                // 拖动中只写已登记的同一行，首次启用维护和结束拖动时核对全部窗口
                let preview = tracking
                    && was_maintained
                    && !self.changed_list_dirty
                    && GetCapture() == self.control(target_slider_id());
                let index = if preview {
                    self.changed_index(window, token)
                } else {
                    None
                };
                self.show_percent(percent);
                if let Some(index) = index {
                    if self.changed_windows[index].transparency == percent {
                        return;
                    }
                    self.changed_windows[index].transparency = percent;
                    if self.write_row_percent(index) {
                        return;
                    }
                }
            }
            Err(message) => {
                let previous = self
                    .controller
                    .transparency_of(window)
                    .unwrap_or(self.last_percent);
                self.show_percent(previous);
                self.report_error(&message);
            }
        }
        self.refresh_changed_list(false);
    }

    pub(super) unsafe fn restore_all(&mut self) -> bool {
        let failures = self.controller.restore_all();
        self.refresh_changed_list(false);
        if let Some(window) = self.selected.clone() {
            if let Ok(percent) = self.controller.transparency_of(&window) {
                self.show_percent(percent);
            }
        }
        self.update_enabled();
        if failures.is_empty() {
            true
        } else {
            self.report_error(&failures.join("\n\n"));
            false
        }
    }

    pub(super) unsafe fn cancel_picker(&mut self) {
        release_picker_capture(self.hwnd);
        next_picker_version();
        self.picker_overlay = None;
        self.picker_warning = None;
        PICK_FINISH.set(None);
        if !self.picking {
            if self.pending_window_refresh {
                self.refresh_managed_windows_with_sync(false);
            }
            return;
        }
        self.picking = false;
        SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
        self.update_enabled();
        if self.pending_window_refresh {
            self.refresh_managed_windows_with_sync(false);
        }
    }
}
