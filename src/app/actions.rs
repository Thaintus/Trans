use super::layout::screen_point;
use super::messages::set_restore_binding;
use super::*;

impl HostingMode {
    pub(super) fn icon(self) -> theme::WindowActionIcon {
        match self {
            Self::Embedded => theme::WindowActionIcon::Container,
            Self::Linked => theme::WindowActionIcon::Linked,
        }
    }

    fn menu_caption(self, active: bool) -> &'static str {
        match (self, active) {
            (Self::Embedded, false) => tr("启用容器", "Enable independent container"),
            (Self::Embedded, true) => tr("取消容器", "Disable independent container"),
            (Self::Linked, false) => tr("启用兼容联动", "Enable linked mode"),
            (Self::Linked, true) => tr("取消兼容联动", "Disable linked mode"),
        }
    }
}

pub(super) unsafe fn show_popup(hwnd: HWND, request: &PopupRequest) -> Result<u32, String> {
    let (items, point) = match request {
        PopupRequest::Window {
            point,
            taskbar_hidden,
            container_mode,
            container_active,
            topmost,
            ..
        } => (
            vec![
                (
                    if *container_active {
                        MENU_DISABLE_CONTAINER
                    } else {
                        MENU_ENABLE_CONTAINER
                    },
                    container_mode
                        .unwrap_or(HostingMode::Embedded)
                        .menu_caption(*container_active),
                ),
                if *topmost == Some(true) {
                    (MENU_CANCEL_TOPMOST, tr("取消置顶", "Cancel always on top"))
                } else {
                    (MENU_TOPMOST_WINDOW, tr("置顶", "Keep window on top"))
                },
                if *taskbar_hidden {
                    (MENU_SHOW_TASKBAR, tr("取消隐藏", "Unhide"))
                } else {
                    (MENU_HIDE_TASKBAR, tr("隐藏", "Hide"))
                },
                (MENU_RESTORE_WINDOW, tr("移除", "Remove")),
            ],
            *point,
        ),
        PopupRequest::Tray { point } => (
            vec![
                (MENU_OPEN, tr("打开", "Open")),
                (MENU_TOGGLE_MODE, tr("切换", "Switch")),
                (MENU_SETTINGS, tr("设置", "Settings")),
                (MENU_EXIT, tr("退出", "Exit")),
            ],
            *point,
        ),
    };
    if let PopupRequest::Window {
        container_mode,
        topmost,
        ..
    } = request
    {
        let mut disabled = Vec::new();
        if container_mode.is_none() {
            disabled.push(MENU_ENABLE_CONTAINER);
        }
        if topmost.is_none() {
            disabled.extend([MENU_TOPMOST_WINDOW, MENU_CANCEL_TOPMOST]);
        }
        use theme::WindowActionIcon;
        let mode_icon = container_mode.unwrap_or(HostingMode::Embedded).icon();
        let icons = [
            (MENU_ENABLE_CONTAINER, mode_icon),
            (MENU_DISABLE_CONTAINER, mode_icon),
            (MENU_TOPMOST_WINDOW, WindowActionIcon::Topmost),
            (MENU_CANCEL_TOPMOST, WindowActionIcon::Topmost),
            (MENU_HIDE_TASKBAR, WindowActionIcon::Hidden),
            (MENU_SHOW_TASKBAR, WindowActionIcon::Hidden),
            (MENU_RESTORE_WINDOW, WindowActionIcon::Remove),
        ];
        return compact_menu::show(hwnd, &items, point, &disabled, &icons);
    }
    compact_menu::show(hwnd, &items, point, &[], &[])
}

impl App {
    unsafe fn show_window_mode(&mut self, mini: bool) {
        // 先还原最小化窗口，再按指定模式恢复各自的窗口几何
        ShowWindow(self.hwnd, SW_RESTORE);
        SetForegroundWindow(self.hwnd);
        if self.set_mini_mode(mini) {
            self.show_page(false);
        }
    }

    unsafe fn show_window(&mut self, settings: bool) {
        ShowWindow(self.hwnd, SW_RESTORE);
        SetForegroundWindow(self.hwnd);
        self.show_page(settings);
    }

    pub(super) unsafe fn ensure_tray(&mut self) -> Result<(), String> {
        if TASKBAR_CREATED.get() == 0 {
            return Err(tr(
                "无法注册托盘恢复消息，请重新打开 Trans",
                "Cannot register the tray recovery message; reopen Trans",
            )
            .into());
        }
        let icon = self
            .tray
            .as_mut()
            .ok_or(tr("托盘尚未初始化", "The tray has not been initialized"))?;
        if !icon.is_added() {
            icon.add()?;
        }
        Ok(())
    }

    unsafe fn rebuild_tray(&mut self) {
        let Some(tray) = &mut self.tray else {
            return;
        };
        if let Err(error) = tray.add() {
            if self.settings.hide_from_taskbar && IsWindowVisible(self.hwnd) != 0 {
                // 重建托盘失败时优先恢复任务栏入口，保留用户下次启动的选择
                if let Err(restore) =
                    TaskbarList::new().and_then(|bar| bar.set_hidden(self.hwnd, false))
                {
                    self.report_error(&restore);
                }
            }
            self.show_window(self.settings_page);
            self.report_error(&format!(
                "{error}\n{}",
                tr(
                    "已重新显示主窗口，可稍后关闭到托盘",
                    "The main window is visible again; you can close it to the tray later"
                )
            ));
        } else if self.settings.hide_from_taskbar {
            queue_main_taskbar_hide(self.hwnd);
        }
    }

    unsafe fn handle_escape(&mut self) {
        if self.exiting {
            return;
        }
        if POPUP_OPEN.get() {
            EndMenu();
            return;
        }
        if !main_window_active(self.hwnd) {
            return;
        }
        if self.picking || owns_picker_capture(self.hwnd) {
            self.cancel_picker();
            return;
        }
        if GetFocus() == self.combo_edit && search_composing() {
            return;
        }
        for id in [ID_WINDOWS, ID_LANGUAGE] {
            let combo = self.control(id);
            if IsWindowVisible(combo) != 0 && SendMessageW(combo, CB_GETDROPPEDSTATE, 0, 0) != 0 {
                if id == ID_WINDOWS {
                    // 取消尚未处理的展开请求，防止关闭下拉后被异步重新展开
                    queue_window_search(self.hwnd, false, false, None);
                }
                SendMessageW(combo, CB_SHOWDROPDOWN, 0, 0);
                return;
            }
        }
        let mut gui = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..zeroed()
        };
        if GetGUIThreadInfo(0, &mut gui) != 0
            && gui.flags
                & (GUI_INMENUMODE | GUI_POPUPMENUMODE | GUI_SYSTEMMENUMODE | GUI_INMOVESIZE)
                != 0
        {
            if gui.flags & (GUI_INMENUMODE | GUI_POPUPMENUMODE | GUI_SYSTEMMENUMODE) != 0 {
                EndMenu();
            }
            return;
        }
        if self.hide_path_tooltip() {
            return;
        }
        if self.settings_page {
            self.show_page(false);
        } else if self.mini_mode && self.mini_detail.is_some() {
            self.show_mini_list();
        } else {
            self.close(false);
        }
    }

    unsafe fn close(&mut self, exit: bool) {
        if self.exiting || EXIT_PENDING.get() {
            return;
        }
        let close_to_tray = !exit && self.settings.close_to_tray;
        EXIT_PENDING.set(!close_to_tray);
        self.cancel_picker();
        if let Err(error) = self.save_current_settings() {
            // 配置写入失败不能阻止用户通过明确的退出入口关闭应用
            if close_to_tray {
                self.show_window(self.settings_page);
                self.report_error(&error);
                return;
            }
        }
        if close_to_tray {
            match self.ensure_tray() {
                Ok(()) => {
                    self.hide_path_tooltip();
                    for tooltip in [
                        self.topmost_tooltip.as_ref(),
                        self.picker_tooltip.as_ref(),
                        self.name_tooltip.as_ref(),
                        self.refresh_tooltip.as_ref(),
                        self.mini_tooltip.as_ref(),
                        self.mini_open_tooltip.as_ref(),
                        self.mini_orientation_tooltip.as_ref(),
                    ]
                    .into_iter()
                    .flatten()
                    {
                        tooltip.set_active(false);
                    }
                    ShowWindow(self.hwnd, SW_HIDE);
                    self.discard_window_options();
                }
                Err(error) => {
                    self.show_window(self.settings_page);
                    self.report_error(&format!("{error}\n{}", tr("主窗口会保持可见，可在设置页选择退出", "The main window will remain visible; use Exit in Settings to close Trans")));
                }
            }
        } else {
            if self.restore_all() {
                if !crate::window::topmost::has_pending_requests() {
                    self.finish_exit();
                    return;
                }
                self.pending_menu = None;
                if POPUP_OPEN.get() {
                    EndMenu();
                }
            } else {
                EXIT_PENDING.set(false);
            }
            self.update_enabled();
            self.show_window(false);
        }
    }

    unsafe fn finish_exit(&mut self) {
        self.window_events = None;
        KillTimer(self.hwnd, TIMER_TARGET_ACTIVITY);
        self.exiting = true;
        post(self.hwnd, EVENT_DESTROY, 0);
    }

    unsafe fn finish_topmost_requests(&mut self) -> bool {
        for error in self.controller.finish_topmost_requests() {
            self.report_error(&error);
        }
        if EXIT_PENDING.get() && !crate::window::topmost::has_pending_requests() {
            // 失败记录留给用户重试，完成通知不能重新发起一轮恢复
            if !self.controller.has_changed_windows() {
                // 等待后台恢复期间窗口仍可移动或缩放
                let _ = self.save_current_settings();
                self.finish_exit();
                return true;
            }
            EXIT_PENDING.set(false);
            self.update_enabled();
        }
        false
    }

    pub(super) unsafe fn queue_menu(&mut self, request: PopupRequest) {
        if POPUP_OPEN.get()
            || self.pending_menu.is_some()
            || self.exiting
            || EXIT_PENDING.get()
            || self.finish_topmost_requests()
        {
            return;
        }
        self.pending_menu = Some(request);
        post(self.hwnd, EVENT_SHOW_MENU, 0);
    }

    pub(super) unsafe fn queue_window_menu(&mut self, source: HWND, coordinates: isize) {
        if self.settings_page
            || self.picking
            || self.changed_list_dirty
            || POPUP_OPEN.get()
            || self.pending_menu.is_some()
        {
            return;
        }
        let mini_list =
            source == self.control(ID_MINI_LIST) && self.mini_mode && self.mini_detail.is_none();
        if (!mini_list && (self.mini_mode || source != self.control(ID_CHANGED_LIST)))
            || IsWindowVisible(source) == 0
        {
            return;
        }
        let list = source;
        let mut point = screen_point(coordinates as usize);
        let index = if coordinates == -1 {
            let selected = SendMessageW(list, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as isize);
            let index = if selected < 0 {
                SendMessageW(list, LVM_GETNEXTITEM, usize::MAX, LVNI_FOCUSED as isize)
            } else {
                selected
            };
            if index < 0 {
                return;
            }
            let mut rect = RECT {
                left: LVIR_BOUNDS as i32,
                ..zeroed()
            };
            if SendMessageW(
                list,
                LVM_GETITEMRECT,
                index as usize,
                &mut rect as *mut RECT as isize,
            ) == 0
            {
                return;
            }
            point = POINT {
                x: rect.left + pixel(8, self.dpi),
                y: rect.bottom,
            };
            if ClientToScreen(list, &mut point) == 0 {
                return;
            }
            index
        } else {
            let mut client = point;
            if ScreenToClient(list, &mut client) == 0 {
                return;
            }
            let mut hit = LVHITTESTINFO {
                pt: client,
                ..zeroed()
            };
            SendMessageW(
                list,
                LVM_SUBITEMHITTEST,
                0,
                &mut hit as *mut LVHITTESTINFO as isize,
            )
        };
        if index < 0 {
            return;
        }
        let window = if mini_list {
            self.mini_row(index as usize).map(|row| row.window.clone())
        } else {
            self.changed_windows
                .get(index as usize)
                .map(|row| row.window.clone())
        };
        if let Some(window) = window {
            if mini_list {
                // 右击保持在列表页，取消尚未消费的左击或回车选择
                self.pending_mini_selection = None;
                next_interaction();
            }
            let active = self.controller.container_mode(&window);
            let container_mode = active.or_else(|| self.controller.available_mode(&window).ok());
            // 弹出菜单前保存完整窗口身份，刷新和行索引变化不能改变操作目标
            self.queue_menu(PopupRequest::Window {
                taskbar_hidden: self.controller.is_taskbar_hidden(&window),
                container_mode,
                container_active: active.is_some(),
                topmost: self.controller.is_topmost(&window).ok(),
                window,
                point,
            });
        }
    }

    pub(super) unsafe fn menu_command(&mut self, request: PopupRequest, command: u32) {
        if self.exiting || EXIT_PENDING.get() {
            return;
        }
        match (request, command) {
            (PopupRequest::Window { window, .. }, MENU_RESTORE_WINDOW) => {
                let current = self
                    .selected
                    .as_ref()
                    .is_some_and(|selected| same_window(selected, &window));
                let restored = self.controller.restore(&window);
                if restored.is_ok()
                    && self
                        .pending_changed_selection
                        .as_ref()
                        .is_some_and(|pending| same_window(pending, &window))
                {
                    self.pending_changed_selection = None;
                }
                self.refresh_changed_list(false);
                match restored {
                    Ok(()) => {
                        if current {
                            self.select(Some(window), false);
                        }
                    }
                    Err(error) => self.report_error(&error),
                }
                self.update_enabled();
            }
            (
                PopupRequest::Window {
                    window,
                    container_mode: Some(mode),
                    container_active,
                    ..
                },
                command,
            ) if (command == MENU_ENABLE_CONTAINER && !container_active)
                || (command == MENU_DISABLE_CONTAINER && container_active) =>
            {
                let selected = self.selected.clone();
                let requested = (!container_active).then_some(mode);
                if let Err(error) = self.set_container_mode(&window, requested) {
                    self.report_error(&error);
                }
                self.refresh_changed_list(false);
                self.select(selected, false);
            }
            (PopupRequest::Window { window, .. }, command)
                if command == MENU_TOPMOST_WINDOW || command == MENU_CANCEL_TOPMOST =>
            {
                if let Err(error) = self
                    .controller
                    .set_topmost(&window, command == MENU_TOPMOST_WINDOW)
                {
                    self.report_error(&error);
                }
                self.refresh_changed_list(false);
                self.update_enabled();
            }
            (PopupRequest::Window { window, .. }, command)
                if command == MENU_HIDE_TASKBAR || command == MENU_SHOW_TASKBAR =>
            {
                let hidden = command == MENU_HIDE_TASKBAR;
                match self.controller.set_taskbar_hidden(&window, hidden) {
                    Ok(()) => {}
                    Err(error) => self.report_error(&error),
                }
                self.refresh_changed_list(false);
                self.update_enabled();
            }
            (PopupRequest::Tray { .. }, MENU_OPEN) => self.show_window_mode(false),
            (PopupRequest::Tray { .. }, MENU_TOGGLE_MODE) => self.show_window_mode(!self.mini_mode),
            (PopupRequest::Tray { .. }, MENU_SETTINGS) => self.show_window(true),
            (PopupRequest::Tray { .. }, MENU_EXIT) => self.close(true),
            _ => {}
        }
    }

    pub(super) unsafe fn event(&mut self, event: usize, parameter: isize) {
        if event == EVENT_HIDE_FROM_TASKBAR {
            TASKBAR_HIDE_PENDING.set(false);
        }
        if self.exiting {
            return;
        }
        // 完成通知即使被消息队列延迟，也可在下一次用户事件中收敛恢复状态
        let was_exit_pending = EXIT_PENDING.get();
        if self.finish_topmost_requests() {
            return;
        }
        // 等待退出时继续处理后台通知，忽略禁用控件前已排队的用户操作
        if was_exit_pending
            && !matches!(
                event,
                EVENT_TARGET_ACTIVITY
                    | EVENT_WINDOW_REFRESH
                    | EVENT_TOPMOST_COMPLETED
                    | EVENT_TRAY_READD
                    | EVENT_HOTKEY_FOCUS
                    | EVENT_TOPMOST_SYNC
                    | EVENT_SHOW_MAIN
            )
        {
            return;
        }
        match event {
            EVENT_ABOUT_LINK if self.settings_page && !self.picking => {
                // 仅打开本程序定义的地址，不直接使用通知携带的 URL
                let url = match parameter as i32 {
                    ID_PROJECT_LINK => PROJECT_URL,
                    _ => return,
                };
                let result = ShellExecuteW(
                    self.hwnd,
                    wide("open").as_ptr(),
                    wide(url).as_ptr(),
                    null(),
                    null(),
                    SW_SHOWNORMAL,
                ) as isize;
                if result <= 32 {
                    self.report_error(&format!(
                        "{} {result}",
                        tr(
                            "无法打开链接，系统错误码",
                            "Cannot open the link; system error"
                        )
                    ));
                }
            }
            EVENT_DISMISS_PATH => {
                self.hide_path_tooltip();
            }
            EVENT_COPY_PATH if self.settings_page => {
                if let Some(tooltip) = &self.path_tooltip {
                    tooltip.copy_path();
                }
            }
            EVENT_SETTINGS_SCROLL => {
                let mut client: RECT = zeroed();
                let layout_current = GetClientRect(self.hwnd, &mut client) != 0
                    && self.layout_size
                        == Some((
                            client.right,
                            client.bottom,
                            GetDpiForWindow(self.hwnd).max(96),
                        ));
                if layout_current
                    && self
                        .settings_panel
                        .as_ref()
                        .is_some_and(|panel| panel.layout_is_current())
                {
                    return;
                }
                self.layout_size = None;
                self.layout();
            }
            EVENT_WINDOW_SEARCH
                if parameter as usize == search_version()
                    && !search_composing()
                    && !self.settings_page
                    && !self.mini_mode =>
            {
                if let Some(request) = SEARCH_REQUEST.with(|request| request.borrow_mut().take()) {
                    let load =
                        request.refresh || (self.windows.is_none() && request.query.is_some());
                    if let Some(query) = request.query {
                        self.window_query = query;
                    }
                    if load {
                        self.windows = Some(control::enumerate_windows());
                    }
                    self.rebuild_window_options(request.open);
                }
            }
            EVENT_WINDOW_CHOOSE
                if parameter as usize == interaction_version()
                    && !self.picking
                    && !self.settings_page =>
            {
                if let Some(requested) = WINDOW_CHOICE.take() {
                    invalidate_window_search();
                    let current = self
                        .changed_windows
                        .iter()
                        .find(|row| row.window.identity() == requested)
                        .map(|row| row.window.clone())
                        .or_else(|| {
                            control::describe_window(requested.hwnd)
                                .filter(|current| current.identity() == requested)
                        });
                    self.window_query.clear();
                    set_combo_updating(true);
                    SendMessageW(self.control(ID_WINDOWS), CB_SHOWDROPDOWN, 0, 0);
                    set_combo_updating(false);
                    self.windows = None;
                    self.select(current, true);
                    self.refresh_window_options();
                }
            }
            EVENT_CLEAR_SELECTION
                if parameter as usize == interaction_version()
                    && !self.picking
                    && !POPUP_OPEN.get() =>
            {
                self.clear_current_selection()
            }
            EVENT_DEACTIVATE if parameter as usize == interaction_version() => {
                let foreground = GetForegroundWindow();
                let mut process_id = 0;
                GetWindowThreadProcessId(foreground, &mut process_id);
                if !foreground.is_null() && process_id != GetCurrentProcessId() {
                    self.cancel_picker();
                    if !self.mini_mode {
                        self.discard_window_options();
                        self.clear_current_selection();
                    }
                }
            }
            EVENT_HOTKEY_FOCUS => {
                if let Err(error) =
                    set_restore_binding(self.hwnd, self.settings.restore_hotkey, GetFocus())
                {
                    self.report_error(&error);
                }
            }
            EVENT_SHOW_MAIN => self.show_window(false),
            EVENT_HIDE_FROM_TASKBAR => self.reapply_main_taskbar(),
            EVENT_TRAY_READD => {
                self.rebuild_tray();
                self.maintain_taskbar_state();
            }
            EVENT_WINDOW_REFRESH => self.refresh_managed_windows(),
            EVENT_TARGET_ACTIVITY => self.process_target_activity(),
            EVENT_TOPMOST_COMPLETED => {
                self.refresh_changed_list_display(false);
                self.update_enabled();
            }
            EVENT_CHANGED_SELECT
                if parameter as usize == interaction_version()
                    && !self.picking
                    && !self.settings_page =>
            {
                if let Some(requested) = self.pending_changed_selection.take() {
                    self.refresh_changed_list(false);
                    let selected = self
                        .changed_windows
                        .iter()
                        .find(|row| same_window(&row.window, &requested))
                        .map(|row| row.window.clone());
                    if let Some(selected) = selected {
                        self.select(Some(selected), true);
                    }
                }
            }
            EVENT_MINI_SELECT
                if parameter as usize == interaction_version()
                    && self.mini_mode
                    && self.mini_detail.is_none()
                    && !self.picking
                    && !self.settings_page =>
            {
                if let Some((requested, token)) = self.pending_mini_selection.take() {
                    self.refresh_changed_list(false);
                    if let Some(index) = self.changed_index(&requested, token) {
                        let window = self.changed_windows[index].window.clone();
                        self.select(Some(window), true);
                        self.show_mini_detail(&requested, token);
                    }
                }
            }
            EVENT_CHANGED_ACTIVATE if !self.picking && !self.settings_page => {
                if let Some(window) = self.pending_changed_activation.take() {
                    match self.controller.activate(&window) {
                        Ok(_) => {}
                        Err(error) => self.report_error(&error),
                    }
                    self.refresh_changed_list(false);
                }
            }
            EVENT_MINI_ACTIVATE if parameter as usize == interaction_version() => {
                if let Some((window, token)) = self.pending_mini_activation.take() {
                    let current = self.mini_mode
                        && !self.settings_page
                        && !self.picking
                        && self.selected_valid
                        && self
                            .selected
                            .as_ref()
                            .is_some_and(|selected| same_window(selected, &window))
                        && self
                            .mini_detail
                            .as_ref()
                            .is_some_and(|(detail, detail_token)| {
                                *detail_token == token && same_window(detail, &window)
                            })
                        && self.changed_index(&window, token).is_some();
                    if current {
                        if let Err(error) = self.controller.activate(&window) {
                            self.report_error(&error);
                        }
                        self.refresh_changed_list(false);
                    }
                }
            }
            EVENT_PICK_START
                if !self.settings_page
                    && parameter as usize == picker_version()
                    && owns_picker_capture(self.hwnd) =>
            {
                invalidate_window_search();
                self.pending_changed_selection = None;
                self.pending_changed_activation = None;
                self.pending_mini_selection = None;
                self.pending_mini_activation = None;
                WINDOW_CHOICE.set(None);
                self.picker_warning = None;
                self.picking = true;
                if self.picker_overlay.is_none() {
                    match PickerOverlay::new(self.hwnd) {
                        Ok(overlay) => self.picker_overlay = Some(overlay),
                        Err(error) => self.picker_warning = Some(error),
                    }
                }
                SetFocus(self.hwnd);
                SetCursor(LoadCursorW(null_mut(), IDC_CROSS));
                self.update_enabled();
                post(self.hwnd, EVENT_PICK_MOVE, parameter);
            }
            EVENT_PICK_MOVE
                if self.picking
                    && parameter as usize == picker_version()
                    && owns_picker_capture(self.hwnd) =>
            {
                SetCursor(LoadCursorW(null_mut(), IDC_CROSS));
                if let Some(overlay) = &mut self.picker_overlay {
                    let mut point: POINT = zeroed();
                    let target = if GetCursorPos(&mut point) != 0 {
                        control::picker_target(GetAncestor(WindowFromPoint(point), GA_ROOT))
                    } else {
                        None
                    };
                    if let Err(error) = overlay.show(target) {
                        self.picker_warning.get_or_insert(error);
                    }
                }
            }
            EVENT_PICK_FINISH
                if self.picking
                    && parameter as usize == picker_version()
                    && owns_picker_capture(self.hwnd) =>
            {
                let target = PICK_FINISH
                    .take()
                    .filter(|(_, revision)| *revision == parameter as usize)
                    .and_then(|(requested, _)| {
                        control::describe_window(requested.hwnd)
                            .filter(|current| current.identity() == requested)
                    });
                self.picker_overlay = None;
                self.picking = false;
                release_picker_capture(self.hwnd);
                SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
                if let Some(window) = target {
                    if self.mini_mode {
                        invalidate_window_search();
                        self.window_query.clear();
                    }
                    let had_options = self.windows.take().is_some();
                    self.select(Some(window.clone()), true);
                    if had_options {
                        self.refresh_window_options();
                    }
                    if self.mini_mode {
                        if let Some(token) = self
                            .changed_windows
                            .iter()
                            .find(|row| same_window(&row.window, &window))
                            .map(|row| row.token)
                        {
                            self.show_mini_detail(&window, token);
                        }
                    }
                } else {
                    self.update_enabled();
                }
                if self.pending_window_refresh {
                    self.refresh_managed_windows_with_sync(false);
                }
                if let Some(error) = self.picker_warning.take() {
                    self.report_error(&error);
                }
            }
            EVENT_PICK_CANCEL if parameter as usize == picker_version() => self.cancel_picker(),
            EVENT_SLIDER | EVENT_MINI_SLIDER
                if (event == EVENT_MINI_SLIDER) == self.mini_mode
                    && !self.settings_page
                    && (parameter as usize >> 9) == (interaction_version() & (usize::MAX >> 9)) =>
            {
                if self.mini_mode && self.mini_detail_index().is_none() {
                    self.update_mini_view();
                } else {
                    self.apply_percent(
                        (parameter as usize & 0xff).min(100) as u8,
                        parameter & 0x100 != 0,
                    );
                }
            }
            EVENT_SELF_SLIDER => self.set_self_transparency(
                (parameter as u32 & 0xff) as u8,
                parameter as u32 & 0x100 != 0,
            ),
            EVENT_SETTINGS_PERCENT_KEY if self.settings_page => {
                let current = self.self_transparency;
                match parameter as u16 {
                    VK_UP => self.set_self_transparency(current.saturating_add(1), false),
                    VK_DOWN => self.set_self_transparency(current.saturating_sub(1), false),
                    VK_RETURN => self.apply_settings_percent(true),
                    _ => return,
                }
                SendMessageW(self.control(ID_SETTINGS_PERCENT), EM_SETSEL, 0, -1);
            }
            EVENT_COMMAND => {
                let id = parameter as u32 & 0xffff;
                match id as i32 {
                    ID_MINI_MODE
                        if self.mini_mode_button_visible(self.current_mini_visibility().0)
                            && !self.picking
                            && (parameter as u32 >> 16) == BN_CLICKED =>
                    {
                        self.set_mini_mode(!self.mini_mode);
                    }
                    ID_MINI_BACK => self.show_mini_list(),
                    ID_MINI_ORIENTATION
                        if self.mini_mode
                            && !self.picking
                            && self.current_mini_visibility().0 >= 1
                            && (parameter as u32 >> 16) == BN_CLICKED =>
                    {
                        self.switch_window_layout(true, !self.mini_horizontal);
                    }
                    ID_SETTINGS => self.show_page(!self.settings_page),
                    ID_SETTINGS_BACK => self.show_page(false),
                    ID_SETTINGS_PERCENT => {
                        let commit = (parameter as u32 >> 16) == EN_KILLFOCUS;
                        if self.settings_page || commit {
                            self.apply_settings_percent(commit);
                        }
                    }
                    ID_AUTOSTART
                        if self.settings_page
                            && (parameter as u32 >> 16) == BN_CLICKED
                            && IsWindowEnabled(self.control(ID_AUTOSTART)) != 0 =>
                    {
                        self.sync_autostart(Some(self.checked(ID_AUTOSTART)));
                        self.layout();
                    }
                    ID_CLOSE_TO_TRAY | ID_HIDE_FROM_TASKBAR
                        if self.settings_page
                            && (parameter as u32 >> 16) == BN_CLICKED
                            && IsWindowEnabled(self.control(id as i32)) != 0 =>
                    {
                        let was_close_to_tray = self.settings.close_to_tray;
                        let result = self.save_tray_options();
                        self.sync_tray_options();
                        if self.settings.close_to_tray != was_close_to_tray {
                            self.layout_size = None;
                            self.layout();
                            self.update_page_visibility();
                        }
                        if let Err(error) = result {
                            self.report_error(&error);
                        }
                    }
                    ID_DEFAULT_CONTAINER => self.set_default_container(),
                    ID_SHOW_ICONS | ID_PRIVACY | ID_SHOW_WINDOW_NAME => {
                        self.set_display_option(id as i32)
                    }
                    ID_HOTKEY_ENABLED => self.enable_hotkey_controls(),
                    ID_HOTKEY_SAVE => self.save_hotkey(),
                    ID_PRESETS_SAVE => self.save_preset_levels(),
                    ID_EXIT => self.close(true),
                    ID_REFRESH => {
                        self.refresh();
                    }
                    ID_RESTORE => {
                        if let Some(window) = self.selected.clone() {
                            match self.controller.restore(&window) {
                                Ok(()) => {
                                    self.select(Some(window), false);
                                }
                                Err(message) => self.report_error(&message),
                            }
                            self.refresh_changed_list(false);
                            self.update_enabled();
                        }
                    }
                    ID_RESTORE_ALL => {
                        self.cancel_picker();
                        self.restore_all();
                    }
                    ID_TOPMOST => self.toggle_topmost(),
                    id if (ID_PRESET..ID_PRESET + 5).contains(&id) => self.apply_percent(
                        self.settings.preset_levels[(id - ID_PRESET) as usize],
                        false,
                    ),
                    _ => {}
                }
            }
            EVENT_TOPMOST_SYNC => self.sync_topmost_button(),
            EVENT_LANGUAGE_CHANGE => match parameter {
                0 => self.change_language(Language::Chinese),
                1 => self.change_language(Language::English),
                _ => self.sync_language_selection(),
            },
            EVENT_ESCAPE => self.handle_escape(),
            EVENT_RESTORE_HOTKEY => {
                self.cancel_picker();
                self.restore_all();
            }
            EVENT_CLOSE => self.close(false),
            EVENT_EXIT => self.close(true),
            _ => {}
        }
    }
}
