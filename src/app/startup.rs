use super::layout::{
    default_window_bounds, fit_main_window_geometry, geometry_at, main_window_geometry,
    minimum_client_height, minimum_client_width,
};
use super::messages::window_proc;
use super::*;

pub fn show_startup_error(message: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(message).as_ptr(),
            wide(tr("Trans · 无法启动", "Trans · Startup error")).as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

struct MutexHandle(HANDLE);

impl Drop for MutexHandle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub fn run() -> Result<(), String> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        let smoke = args.iter().any(|arg| arg == "--smoke-test");
        let at_login = args
            .iter()
            .any(|arg| arg == autostart::ARGUMENT || arg == autostart::LEGACY_ARGUMENT);
        if smoke
            && !std::env::var_os("APPDATA")
                .map(std::path::PathBuf::from)
                .is_some_and(|path| {
                    path.is_absolute() && path.join(".trans-smoke-profile").is_file()
                })
        {
            std::process::exit(ERROR_INVALID_PARAMETER as i32);
        }
        let class_name = if smoke { SMOKE_CLASS_NAME } else { CLASS_NAME };
        let name = wide(class_name);
        let mutex_name = wide(&format!("Local\\{class_name}"));
        let mutex = CreateMutexW(null(), 0, mutex_name.as_ptr());
        if mutex.is_null() {
            return Err(format!(
                "{} {}",
                tr(
                    "无法初始化应用，Windows 错误码",
                    "Cannot initialize the application; Windows error"
                ),
                GetLastError()
            ));
        }
        let already_running = GetLastError() == ERROR_ALREADY_EXISTS;
        let _mutex = MutexHandle(mutex);
        if already_running {
            if smoke || args.iter().any(|arg| arg == "--require-new-instance") {
                std::process::exit(ERROR_ALREADY_EXISTS as i32);
            }
            // 登录时若用户已手动打开 Trans，避免重复唤起或切换界面
            if at_login {
                return Ok(());
            }
            let existing = FindWindowW(name.as_ptr(), null());
            if !existing.is_null() {
                ShowWindow(existing, SW_RESTORE);
                SetForegroundWindow(existing);
                post(existing, EVENT_SHOW_MAIN, 0);
            }
            return Ok(());
        }

        let controls = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES
                | ICC_STANDARD_CLASSES
                | ICC_LISTVIEW_CLASSES
                | ICC_HOTKEY_CLASS
                | ICC_LINK_CLASS,
        };
        if InitCommonControlsEx(&controls) == 0 {
            return Err(tr(
                "无法初始化 Windows 界面控件",
                "Cannot initialize Windows UI controls",
            )
            .to_owned());
        }
        // 先于窗口状态创建，确保退出时先释放窗口和绘图对象，再关闭 GDI+
        let _graphics_session = theme::GdiPlusSession::new();
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hIcon: LoadIconW(instance, ICON_RESOURCE as *const u16),
            hIconSm: LoadImageW(
                instance,
                ICON_RESOURCE as *const u16,
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_SHARED,
            ) as HICON,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszClassName: name.as_ptr(),
            ..zeroed()
        };
        if RegisterClassExW(&class) == 0 {
            return Err(format!(
                "{} {}",
                tr(
                    "无法创建窗口类，Windows 错误码",
                    "Cannot create the window class; Windows error"
                ),
                GetLastError()
            ));
        }

        let state = Box::new(RefCell::new(App::new(smoke, Settings::load())));
        let mini = state.borrow().mini_mode;
        let horizontal = state.borrow().mini_horizontal;
        let already_vertical = state.borrow().settings.mini_vertical_layout;
        set_window_mode_flags(mini, horizontal);
        let dpi = GetDpiForSystem().max(96);
        let style = MAIN_STYLE;
        let rect = default_window_bounds(mini, horizontal, dpi);
        let saved_geometry = state.borrow().saved_window_geometry(mini, horizontal);
        // 旧版迷你窗口仅沿用位置，按目标显示器的 DPI 生成默认尺寸
        let use_default_size =
            saved_geometry.is_none() || (mini && !horizontal && !already_vertical);
        let geometry = saved_geometry.and_then(|saved| {
            let initial = if use_default_size {
                geometry_at((saved.x, saved.y), rect)
            } else {
                saved
            };
            fit_main_window_geometry(initial, 1, 1)
        });
        // 自绘边框使用窗口 DC，各控件通过自己的缓冲提交画面
        let hwnd = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            name.as_ptr(),
            wide("Trans").as_ptr(),
            style,
            geometry.map_or(CW_USEDEFAULT, |saved| saved.x),
            geometry.map_or(CW_USEDEFAULT, |saved| saved.y),
            geometry.map_or(rect.right - rect.left, |saved| saved.width),
            geometry.map_or(rect.bottom - rect.top, |saved| saved.height),
            null_mut(),
            null_mut(),
            instance,
            (&*state as *const RefCell<App>).cast(),
        );
        if hwnd.is_null() {
            return Err(state
                .borrow_mut()
                .initialization_error
                .take()
                .unwrap_or_else(|| {
                    format!(
                        "{} {}",
                        tr(
                            "无法创建主窗口，Windows 错误码",
                            "Cannot create the main window; Windows error"
                        ),
                        GetLastError()
                    )
                }));
        }
        if SetWindowPos(
            hwnd,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        ) == 0
        {
            let code = GetLastError();
            DestroyWindow(hwnd);
            return Err(format!(
                "{} {code}",
                tr(
                    "无法更新主窗口标题栏，Windows 错误码",
                    "Cannot update the main window title bar; Windows error"
                )
            ));
        }
        if let Some(saved) = saved_geometry.or_else(|| main_window_geometry(hwnd)) {
            // 创建在目标显示器后按其实际 DPI 校验最小尺寸，再显示窗口
            let dpi = GetDpiForWindow(hwnd).max(96);
            let saved = if use_default_size {
                geometry_at(
                    (saved.x, saved.y),
                    default_window_bounds(mini, horizontal, dpi),
                )
            } else {
                saved
            };
            let mut minimum = RECT {
                right: minimum_client_width(dpi),
                bottom: minimum_client_height(hwnd, dpi),
                ..zeroed()
            };
            crate::window::container_frame::expand_client(&mut minimum, dpi);
            if let Some(saved) = fit_main_window_geometry(
                saved,
                minimum.right - minimum.left,
                minimum.bottom - minimum.top,
            ) {
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    saved.x,
                    saved.y,
                    saved.width,
                    saved.height,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
        state.borrow_mut().remember_main_window_geometry();
        ShowWindow(hwnd, if at_login { SW_SHOWNOACTIVATE } else { SW_SHOW });
        UpdateWindow(hwnd);

        let mut message: MSG = zeroed();
        loop {
            let result = GetMessageW(&mut message, null_mut(), 0, 0);
            if result == 0 {
                break;
            }
            if result == -1 {
                let code = GetLastError();
                DestroyWindow(hwnd);
                return Err(format!(
                    "{} {code}",
                    tr(
                        "消息循环异常，Windows 错误码",
                        "The message loop failed; Windows error"
                    )
                ));
            }
            // 在快捷键和对话框导航消费按键之前记录按钮焦点的输入来源
            theme::update_button_focus_cues(hwnd, &message);
            if message.message == WM_KEYDOWN && message.wParam == VK_ESCAPE as usize {
                let (owned, composing, editing_hotkey, registered_escape) = {
                    let app = state.borrow();
                    let search = message.hwnd == app.combo_edit
                        || message.hwnd == app.combo_list
                        || message.hwnd == app.control(ID_WINDOWS);
                    (
                        message.hwnd == hwnd || IsChild(hwnd, message.hwnd) != 0 || search,
                        search && search_composing() && !app.picking,
                        message.hwnd == app.control(ID_HOTKEY_INPUT) && GetFocus() == message.hwnd,
                        GetFocus() != app.control(ID_HOTKEY_INPUT)
                            && RESTORE_BINDING.get() == Some(RestoreBinding::Active(PLAIN_ESCAPE)),
                    )
                };
                let plain = [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN]
                    .into_iter()
                    .all(|key| GetKeyState(key as i32) >= 0);
                if owned && main_window_active(hwnd) && plain && !composing {
                    if message.lParam & (1 << 30) == 0 {
                        if editing_hotkey {
                            // 录入中的 Esc 只修改快捷键草稿
                            SendMessageW(message.hwnd, HKM_SETHOTKEY, VK_ESCAPE as usize, 0);
                        } else if !registered_escape {
                            post(hwnd, EVENT_ESCAPE, 0);
                        }
                    }
                    continue;
                }
            }
            // 空格键沿用原生按压反馈，仅在松开时按钮仍处于按下状态才复制
            if message.message == WM_KEYUP
                && message.wParam == VK_SPACE as usize
                && message.hwnd == state.borrow().control(ID_AUTOSTART_INFO)
                && SendMessageW(message.hwnd, BM_GETSTATE, 0, 0) as u32 & BST_PUSHED != 0
            {
                post(hwnd, EVENT_COPY_PATH, 0);
            }
            if message.message == WM_KEYDOWN
                && matches!(message.wParam as u16, VK_UP | VK_DOWN | VK_RETURN)
                && message.hwnd == state.borrow().control(ID_SETTINGS_PERCENT)
            {
                if message.wParam != VK_RETURN as usize || message.lParam & (1 << 30) == 0 {
                    post(hwnd, EVENT_SETTINGS_PERCENT_KEY, message.wParam as isize);
                }
                continue;
            }
            if message.message == WM_KEYDOWN && message.wParam == VK_RETURN as usize {
                let mut app = state.borrow_mut();
                if app.settings_page && message.hwnd == app.control(ID_AUTOSTART_INFO) {
                    if message.lParam & (1 << 30) == 0 {
                        post(hwnd, EVENT_COPY_PATH, 0);
                    }
                    continue;
                }
                if message.hwnd == app.control(ID_MINI_LIST) && app.mini_mode {
                    if message.lParam & (1 << 30) == 0 {
                        let index = SendMessageW(
                            app.control(ID_MINI_LIST),
                            LVM_GETNEXTITEM,
                            usize::MAX,
                            LVNI_SELECTED as isize,
                        );
                        app.queue_mini_selection(index as i32);
                    }
                    continue;
                }
                if !search_composing()
                    && (message.hwnd == app.combo_edit
                        || message.hwnd == app.combo_list
                        || message.hwnd == app.control(ID_WINDOWS))
                {
                    let combo = app.control(ID_WINDOWS);
                    if SEARCH_REQUEST.with(|request| {
                        request
                            .borrow()
                            .as_ref()
                            .is_some_and(|request| request.query.is_some() || request.refresh)
                    }) {
                        app.event(EVENT_WINDOW_SEARCH, search_version() as isize);
                    }
                    if app.windows.is_none() {
                        app.refresh_window_options();
                    }
                    drop(app);
                    queue_window_choice(hwnd, combo, true);
                    continue;
                }
            }
            if IsDialogMessageW(hwnd, &message) == 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        Ok(())
    }
}
