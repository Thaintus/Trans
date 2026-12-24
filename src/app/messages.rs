use super::actions::show_popup;
use super::controls::{draw_chrome, paint_chrome};
use super::layout::{
    fit_list_columns, header_column_resize, main_resize_hit, minimum_client_height,
    minimum_client_width, queue_list_column_resize, resize_list_column, screen_point,
};
use super::*;

pub(super) unsafe extern "system" fn list_theme_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if message == LIST_COLUMN_RESIZE {
        if let Some((index, width)) = LIST_COLUMN_REQUEST.with(|request| request.take()) {
            resize_list_column(hwnd, index, width);
        }
        return 0;
    }
    if message == WM_NOTIFY && lparam != 0 {
        let header = &*(lparam as *const NMHDR);
        if header.hwndFrom == SendMessageW(hwnd, LVM_GETHEADER, 0, 0) as HWND {
            match header.code {
                NM_CUSTOMDRAW => {
                    return theme::draw_header(&*(lparam as *const NMCUSTOMDRAW));
                }
                HDN_BEGINTRACKA | HDN_BEGINTRACKW => {
                    let index = (*(lparam as *const NMHEADERW)).iItem;
                    return (!(0..2).contains(&index)) as LRESULT;
                }
                HDN_TRACKA | HDN_TRACKW | HDN_ENDTRACKA | HDN_ENDTRACKW => {
                    if let Some((index, width)) = header_column_resize(lparam) {
                        queue_list_column_resize(hwnd, index, width);
                    }
                    return 0;
                }
                HDN_ITEMCHANGINGA | HDN_ITEMCHANGINGW
                    if !LIST_COLUMNS_SIZING.with(Cell::get)
                        && !crate::ui::list_layout::is_preparing(hwnd) =>
                {
                    if let Some((index, width)) = header_column_resize(lparam) {
                        // 先拒绝单列默认改宽，退出原生通知后再联动修改相邻列
                        queue_list_column_resize(hwnd, index, width);
                        return 1;
                    }
                }
                HDN_DIVIDERDBLCLICKA | HDN_DIVIDERDBLCLICKW => {
                    return 1;
                }
                _ => {}
            }
        }
    }
    if message == WM_NCDESTROY {
        LIST_COLUMN_REQUEST.with(|request| request.set(None));
        RemoveWindowSubclass(hwnd, Some(list_theme_proc), 5);
    }
    let result = DefSubclassProc(hwnd, message, wparam, lparam);
    if matches!(
        message,
        WM_SIZE | WM_DPICHANGED_AFTERPARENT | WM_SETFONT | LVM_SETIMAGELIST
    ) && !LAYOUT_IN_PROGRESS.with(Cell::get)
    {
        fit_list_columns(hwnd);
    }
    result
}

pub(super) unsafe extern "system" fn search_edit_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    parent: usize,
) -> LRESULT {
    let parent = parent as HWND;
    update_hotkey_focus(hwnd, parent, message, wparam);
    if (message == WM_KEYDOWN || message == WM_IME_KEYDOWN)
        && wparam == VK_ESCAPE as usize
        && !search_composing()
    {
        queue_window_search(parent, false, false, None);
    }
    if message == WM_IME_STARTCOMPOSITION {
        follow_hotkey_focus(parent, GetFocus());
        SEARCH_COMPOSING.with(|composing| composing.set(true));
        SEARCH_COMPOSITION_VERSION.with(|version| version.set(search_version()));
    }
    if message == WM_GETDLGCODE && lparam != 0 {
        let key = &*(lparam as *const MSG);
        if key.message == WM_KEYDOWN
            && (key.wParam == VK_RETURN as usize || key.wParam == VK_ESCAPE as usize)
            && search_composing()
        {
            return DefSubclassProc(hwnd, message, wparam, lparam) | DLGC_WANTMESSAGE as isize;
        }
    }
    if message == WM_NCDESTROY {
        RemoveWindowSubclass(hwnd, Some(search_edit_proc), 3);
    }
    let result = DefSubclassProc(hwnd, message, wparam, lparam);
    if message == WM_LBUTTONUP
        && !combo_updating()
        && !search_composing()
        && SendMessageW(GetParent(hwnd), CB_GETDROPPEDSTATE, 0, 0) == 0
    {
        // 原生输入框先完成点击和文本选区，再展开窗口候选
        queue_window_search(parent, true, true, None);
    }
    if message == WM_IME_ENDCOMPOSITION {
        SEARCH_COMPOSING.with(|composing| composing.set(false));
        if !combo_updating() {
            let valid = SEARCH_COMPOSITION_VERSION.with(Cell::get) == search_version();
            // 组合输入期间清空或取消后，不再回填旧查询或展开候选框
            queue_window_search(parent, valid, false, valid.then(|| read_text(hwnd)));
        }
    }
    if message == WM_KILLFOCUS || message == WM_NCDESTROY {
        SEARCH_COMPOSING.with(|composing| composing.set(false));
    }
    result
}

pub(super) unsafe extern "system" fn background_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    parent: usize,
) -> LRESULT {
    if message == WM_LBUTTONDOWN && GetCapture().is_null() {
        let parent = parent as HWND;
        let mut point = screen_point(lparam as usize);
        let preserve = ClientToScreen(hwnd, &mut point) != 0
            && ScreenToClient(parent, &mut point) != 0
            && in_transparency_controls(parent, point);
        if !preserve {
            post(parent, EVENT_CLEAR_SELECTION, next_interaction() as isize);
        }
    }
    if message == WM_NCDESTROY {
        RemoveWindowSubclass(hwnd, Some(background_proc), 4);
    }
    DefSubclassProc(hwnd, message, wparam, lparam)
}

pub(super) unsafe extern "system" fn hotkey_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    parent: usize,
) -> LRESULT {
    update_hotkey_focus(hwnd, parent as HWND, message, wparam);
    if message == WM_NCDESTROY {
        RemoveWindowSubclass(hwnd, Some(hotkey_proc), 2);
    }
    DefSubclassProc(hwnd, message, wparam, lparam)
}

pub(super) unsafe extern "system" fn picker_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    parent: usize,
) -> LRESULT {
    if message == WM_LBUTTONDOWN {
        let parent = parent as HWND;
        next_interaction();
        let revision = next_picker_version();
        PICKER_CAPTURE.with(|capture| capture.set(revision));
        SetCapture(parent);
        if owns_picker_capture(parent) {
            post(parent, EVENT_PICK_START, revision as isize);
        } else {
            PICKER_CAPTURE.with(|capture| capture.set(0));
            post(parent, EVENT_PICK_CANCEL, revision as isize);
        }
        return 0;
    }
    if message == WM_NCDESTROY {
        RemoveWindowSubclass(hwnd, Some(picker_proc), 1);
    }
    DefSubclassProc(hwnd, message, wparam, lparam)
}

pub(super) unsafe fn set_restore_binding(
    hwnd: HWND,
    key: Option<Hotkey>,
    focus: HWND,
) -> Result<(), String> {
    let requested = if let Some(key) = key {
        key.validate()?;
        // 搜索编辑框获得裸 Esc 时让输入法及原生编辑控件处理按键
        let paused = GetForegroundWindow() == hwnd
            && IsChild(hwnd, focus) != 0
            && (GetDlgCtrlID(focus) == ID_HOTKEY_INPUT
                || (key == PLAIN_ESCAPE && GetDlgCtrlID(GetParent(focus)) == ID_WINDOWS));
        Some(if paused {
            RestoreBinding::Paused(key)
        } else {
            RestoreBinding::Active(key)
        })
    } else {
        None
    };
    let current = RESTORE_BINDING.get();
    if current == requested {
        return Ok(());
    }
    if matches!(current, Some(RestoreBinding::Active(_))) {
        SetLastError(0);
        if UnregisterHotKey(hwnd, HOTKEY_RESTORE) == 0 {
            let code = GetLastError();
            if code != ERROR_HOTKEY_NOT_REGISTERED {
                return Err(format!(
                    "{} {code}",
                    tr(
                        "无法停用当前快捷键，Windows 错误码",
                        "Cannot disable the current shortcut; Windows error"
                    )
                ));
            }
        }
        RESTORE_BINDING.set(None);
    }
    if let Some(RestoreBinding::Active(key)) = requested {
        if RegisterHotKey(hwnd, HOTKEY_RESTORE, key.modifiers | MOD_NOREPEAT, key.key) == 0 {
            let code = GetLastError();
            // 此时实际没有注册，提示框的焦点切换不再重复尝试同一失败绑定
            RESTORE_BINDING.set(None);
            return Err(format!(
                "{} {key}{} {}{}",
                tr("无法启用快捷键", "Cannot enable shortcut"),
                tr(
                    "，可能已被占用（Windows 错误码",
                    "; it may already be in use (Windows error"
                ),
                code,
                tr("）", ")")
            ));
        }
    }
    RESTORE_BINDING.set(requested);
    Ok(())
}

unsafe fn update_hotkey_focus(edit: HWND, hwnd: HWND, message: u32, wparam: WPARAM) {
    let focus = match message {
        WM_SETFOCUS => edit,
        WM_KILLFOCUS => wparam as HWND,
        _ => return,
    };
    follow_hotkey_focus(hwnd, focus);
}

unsafe fn follow_hotkey_focus(hwnd: HWND, focus: HWND) {
    if let Some(RestoreBinding::Active(key) | RestoreBinding::Paused(key)) = RESTORE_BINDING.get() {
        if set_restore_binding(hwnd, Some(key), focus).is_err() {
            // 焦点变动中不弹窗，恢复绑定失败时用保存的配置重试并报告结果
            post(hwnd, EVENT_HOTKEY_FOCUS, 0);
        }
    }
}

// 在接收消息时决定操作，重入队列只延迟该操作，不重新解释前台窗口
unsafe fn restore_hotkey_event(hwnd: HWND, value: LPARAM) -> Option<usize> {
    let hotkey = Hotkey {
        key: (value as u32) >> 16,
        modifiers: (value as u32) & 0xffff,
    };
    let foreground = GetForegroundWindow();
    let focus = GetFocus();
    let editing =
        foreground == hwnd && IsChild(hwnd, focus) != 0 && GetDlgCtrlID(focus) == ID_HOTKEY_INPUT;
    let binding = RESTORE_BINDING.get();
    if binding != Some(RestoreBinding::Active(hotkey))
        && !(editing && binding == Some(RestoreBinding::Paused(hotkey)))
    {
        return None;
    }
    let plain_escape = hotkey == PLAIN_ESCAPE;
    if plain_escape {
        const DIALOG_CLASS_ATOM: u32 = 32770;
        if !foreground.is_null()
            && IsWindowEnabled(hwnd) == 0
            && GetWindow(foreground, GW_OWNER) == hwnd
            && GetWindowThreadProcessId(foreground, null_mut()) == GetCurrentThreadId()
            && GetClassLongW(foreground, GCW_ATOM) == DIALOG_CLASS_ATOM
        {
            PostMessageW(foreground, WM_CLOSE, 0, 0);
            return None;
        }
        // 托盘菜单的所有者可以是隐藏的主窗
        if POPUP_OPEN.get() {
            EndMenu();
            return None;
        }
        if foreground.is_null() {
            return None;
        }
    }
    if EXIT_PENDING.get() {
        return None;
    }
    if editing {
        // 焦点切换前已截获的按键仍可录入草稿
        if let Ok(value) = hotkey.to_control() {
            SendMessageW(focus, HKM_SETHOTKEY, usize::from(value), 0);
        }
        return None;
    }
    if foreground == hwnd && plain_escape {
        return Some(EVENT_ESCAPE);
    }
    Some(EVENT_RESTORE_HOTKEY)
}

pub(super) unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // 只投递通知，在退出 Explorer 的同步调用后再操作任务栏
    if message >= 0xc000 {
        if message == TASKBAR_CREATED.get() {
            post(hwnd, EVENT_TRAY_READD, 0);
            return 0;
        }
        if message == TASKBAR_BUTTON_CREATED.get() {
            queue_main_taskbar_hide(hwnd);
            return 0;
        }
    }
    // 活动通知直接进入已有事件处理路径，减少一次排队并保留重入保护
    let (message, wparam, lparam) = match message {
        WM_HOTKEY if wparam == HOTKEY_RESTORE as usize => {
            let Some(event) = restore_hotkey_event(hwnd, lparam) else {
                return 0;
            };
            (APP_EVENT, event, 0)
        }
        TARGET_ACTIVITY_MESSAGE => (APP_EVENT, EVENT_TARGET_ACTIVITY, 0),
        WM_TIMER if wparam == TIMER_TARGET_ACTIVITY => {
            KillTimer(hwnd, TIMER_TARGET_ACTIVITY);
            (APP_EVENT, EVENT_TARGET_ACTIVITY, 0)
        }
        _ => (message, wparam, lparam),
    };
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<App>;
    let _deferred_flush = DeferredEventFlush {
        hwnd,
        state,
        // 绘制与文本查询回调不启动整窗补绘，避免重入原生按钮的 WM_PAINT
        flush_redraw: !(message == APP_EVENT && matches!(wparam, EVENT_LAYOUT | EVENT_REDRAW))
            && matches!(
                message,
                APP_EVENT
                    | WM_SIZE
                    | WM_WINDOWPOSCHANGED
                    | WM_DPICHANGED
                    | WM_EXITSIZEMOVE
                    | WM_CANCELMODE
                    | WM_SHOWWINDOW
            ),
    };
    if message == APP_EVENT && !state.is_null() && (*state).try_borrow_mut().is_err() {
        // COM 可能嵌套调度消息，状态释放后再投递，避免丢事件或立即重投形成忙循环
        DEFERRED_EVENTS.with_borrow_mut(|events| events.push((hwnd, wparam, lparam)));
        return 0;
    }
    // 提前恢复交互状态，避免标题栏或选窗逻辑消费取消消息后遗漏收尾
    match message {
        WM_CANCELMODE => MAIN_REDRAW.with(WindowRedraw::end_resize),
        WM_SHOWWINDOW if wparam == 0 => MAIN_REDRAW.with(WindowRedraw::end_resize),
        WM_DESTROY => MAIN_REDRAW.with(WindowRedraw::clear),
        _ => {}
    }
    if message == WM_NCHITTEST {
        if let Some(hit) = main_resize_hit(hwnd, screen_point(lparam as usize)) {
            return hit;
        }
    }
    if matches!(message, WM_THEMECHANGED | WM_DWMCOMPOSITIONCHANGED) {
        apply_main_window_corners(hwnd);
    }
    if message == WM_THEMECHANGED {
        invalidate_main_layout(hwnd);
    }
    // 标题栏状态独立于 App，绘制和鼠标捕获不依赖可重入的状态借用
    if message != WM_GETMINMAXINFO {
        let result = if MINI_MODE.with(Cell::get) {
            MINI_FRAME.with(|frame| frame.process(hwnd, message, wparam, lparam))
        } else {
            MAIN_FRAME.with(|frame| frame.process(hwnd, message, wparam, lparam))
        };
        if let Some(result) = result {
            return result;
        }
    }
    match message {
        WM_NCCREATE => {
            let create = &*(lparam as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
        }
        WM_DESTROY => {
            if !state.is_null() {
                if let Ok(mut app) = (*state).try_borrow_mut() {
                    app.window_events = None;
                }
            }
            KillTimer(hwnd, TIMER_TARGET_ACTIVITY);
            PostQuitMessage(0);
            return 0;
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        }
        WM_CLOSE => {
            post(hwnd, EVENT_CLOSE, 0);
            return 0;
        }
        WM_QUERYENDSESSION => {
            // 查询时尚未确认结束会话，取消关机不能清除已管理的窗口状态
            return 1;
        }
        WM_SYSCOMMAND if wparam as u32 & 0xfff0 == SC_MAXIMIZE => {
            return 0;
        }
        WM_PAINT => {
            paint_chrome(hwnd);
            return 0;
        }
        WM_ERASEBKGND => {
            if MAIN_REDRAW.with(WindowRedraw::is_resizing) {
                // 原生缩放提供的 DC 可覆盖新增区域，先补齐父窗底色再提交控件布局
                let dc = wparam as HDC;
                let mut client: RECT = zeroed();
                if !dc.is_null() && GetClientRect(hwnd, &mut client) != 0 {
                    draw_chrome(hwnd, dc, &client);
                }
            }
            // 普通绘制由 WM_PAINT 完整填底，避免重复擦底
            return 1;
        }
        WM_MEASUREITEM if lparam != 0 => {
            let item = &mut *(lparam as *mut MEASUREITEMSTRUCT);
            if compact_menu::measure_item(item) {
                return 1;
            }
            if item.CtlType == ODT_COMBOBOX && matches!(item.CtlID as i32, ID_WINDOWS | ID_LANGUAGE)
            {
                item.itemHeight = pixel(26, GetDpiForWindow(hwnd).max(96)) as u32;
                return 1;
            }
        }
        WM_DRAWITEM if lparam != 0 => {
            let item = &*(lparam as *const DRAWITEMSTRUCT);
            if compact_menu::draw_item(item) {
                return 1;
            }
            if item.CtlType == ODT_STATIC && item.CtlID == ID_SETTINGS_TITLE as u32 {
                theme::draw_settings_title(item);
                return 1;
            }
            if item.CtlType == ODT_COMBOBOX && matches!(item.CtlID as i32, ID_WINDOWS | ID_LANGUAGE)
            {
                theme::draw_combo_item(item);
                return 1;
            }
            if item.CtlType == ODT_BUTTON {
                let style = match item.CtlID as i32 {
                    ID_PICK => ButtonStyle::Picker,
                    ID_REFRESH => ButtonStyle::Refresh,
                    ID_SHOW_WINDOW_NAME => ButtonStyle::NameVisibility,
                    ID_TOPMOST => ButtonStyle::Topmost,
                    ID_MINI_MODE => ButtonStyle::MiniMode,
                    ID_MINI_ORIENTATION => ButtonStyle::MiniOrientation,
                    ID_SETTINGS => ButtonStyle::Icon,
                    ID_AUTOSTART_INFO => ButtonStyle::Info,
                    ID_HOTKEY_SAVE | ID_PRESETS_SAVE => ButtonStyle::Save,
                    ID_SETTINGS_BACK | ID_MINI_BACK => ButtonStyle::Back,
                    ID_MINI_OPEN => ButtonStyle::OpenWindow,
                    ID_EXIT => ButtonStyle::Primary,
                    _ => ButtonStyle::Secondary,
                };
                let selected = if item.CtlID as i32 == ID_TOPMOST {
                    // 每次绘制以主窗实际置顶状态为准，不依赖按钮焦点或属性缓存
                    GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
                } else {
                    !GetPropW(item.hwndItem, BUTTON_SELECTED_PROP).is_null()
                };
                theme::draw_button(item, style, selected);
                return 1;
            }
        }
        WM_COMMAND => {
            let id = (wparam & 0xffff) as i32;
            let notification = ((wparam >> 16) & 0xffff) as u32;
            if id == ID_SETTINGS_PERCENT {
                // 设置页同步数值时也会收到 EN_CHANGE，忽略持有可变借用时的回写通知
                if notification == EN_KILLFOCUS
                    || (notification == EN_CHANGE
                        && !state.is_null()
                        && (*state).try_borrow().is_ok_and(|app| {
                            app.settings_page && lparam as HWND == app.control(id)
                        }))
                {
                    post(hwnd, EVENT_COMMAND, wparam as isize);
                }
                return 0;
            }
            if id == ID_AUTOSTART_INFO {
                // 自绘按钮由系统识别双击，第一次单击不触碰剪贴板
                if notification == BN_DBLCLK {
                    post(hwnd, EVENT_COPY_PATH, 0);
                }
                return 0;
            }
            if id == ID_MINI_OPEN {
                if notification == BN_CLICKED && !state.is_null() {
                    if let Ok(mut app) = (*state).try_borrow_mut() {
                        if lparam as HWND == app.control(ID_MINI_OPEN) {
                            app.queue_mini_activation();
                        }
                    }
                }
                return 0;
            }
            if id == ID_WINDOWS {
                if !combo_updating() && !state.is_null() {
                    match notification {
                        CBN_SETFOCUS
                            if GetKeyState(VK_LBUTTON as i32) >= 0
                                && WINDOW_OPTIONS.with_borrow(Vec::is_empty) =>
                        {
                            // 鼠标点击由松开和展开通知刷新，Tab 聚焦也要支持方向键选窗
                            queue_window_search(hwnd, false, true, None);
                        }
                        CBN_EDITCHANGE if !search_composing() => {
                            queue_window_search(hwnd, true, false, Some(read_text(lparam as HWND)));
                        }
                        CBN_SELENDOK => queue_window_choice(hwnd, lparam as HWND, false),
                        CBN_DROPDOWN => queue_window_search(hwnd, false, true, None),
                        CBN_CLOSEUP => queue_window_search(hwnd, false, false, None),
                        _ => {}
                    }
                }
                return 0;
            }
            if id == ID_LANGUAGE {
                if notification == CBN_SELENDOK && !state.is_null() {
                    let index = SendMessageW(lparam as HWND, CB_GETCURSEL, 0, 0);
                    post(hwnd, EVENT_LANGUAGE_CHANGE, index);
                }
                return 0;
            }
            post(hwnd, EVENT_COMMAND, wparam as isize);
            return 0;
        }
        WM_HSCROLL | WM_VSCROLL if lparam != 0 => {
            let percent = SendMessageW(lparam as HWND, TBM_GETPOS, 0, 0);
            let id = GetDlgCtrlID(lparam as HWND);
            match id {
                ID_SLIDER | ID_MINI_SLIDER if IsWindowVisible(lparam as HWND) != 0 => {
                    let mini = MINI_MODE.with(Cell::get);
                    if id != target_slider_id() {
                        return 0;
                    }
                    let value = percent.clamp(0, 100);
                    let value = if id == ID_MINI_SLIDER {
                        100 - value
                    } else {
                        value
                    };
                    let tracking = (wparam as u32 & 0xffff) == TB_THUMBTRACK;
                    let parameter =
                        (interaction_version() << 9) | ((tracking as usize) << 8) | value as usize;
                    let event = if mini {
                        EVENT_MINI_SLIDER
                    } else {
                        EVENT_SLIDER
                    };
                    post(hwnd, event, parameter as isize);
                    if !mini && (wparam as u32 & 0xffff) == TB_ENDTRACK {
                        // 捕获期间延期的端点对齐在拖动结束后重试，已有效的布局由缓存跳过
                        queue_layout(hwnd);
                    }
                }
                ID_SELF_SLIDER | ID_SETTINGS_SLIDER if IsWindowVisible(lparam as HWND) != 0 => {
                    // 拖动时实时预览，松开或键盘调整结束后才写入配置
                    let save = (wparam as u32 & 0xffff) != TB_THUMBTRACK;
                    let parameter = percent.clamp(0, MAX_SELF_TRANSPARENCY as isize)
                        | if save { 0x100 } else { 0 };
                    post(hwnd, EVENT_SELF_SLIDER, parameter);
                }
                _ => {}
            }
            return 0;
        }
        WM_NOTIFY if lparam != 0 => {
            let header = &*(lparam as *const NMHDR);
            if header.idFrom == ID_PROJECT_LINK as usize
                && matches!(header.code, NM_CLICK | NM_RETURN)
            {
                if !state.is_null() {
                    if let Ok(app) = (*state).try_borrow() {
                        let link = &*(lparam as *const NMLINK);
                        if header.hwndFrom == app.control(header.idFrom as i32)
                            && app.settings_page
                            && link.item.iLink == 0
                        {
                            post(hwnd, EVENT_ABOUT_LINK, header.idFrom as isize);
                        }
                    }
                }
                return 0;
            }
            if header.code == NM_CUSTOMDRAW {
                match header.idFrom as i32 {
                    ID_CHANGED_LIST | ID_MINI_LIST => {
                        let mini_min_width =
                            (header.idFrom == ID_MINI_LIST as usize).then_some(MINI_MIN_WIDTH);
                        return theme::draw_list(
                            &mut *(lparam as *mut NMLVCUSTOMDRAW),
                            mini_min_width,
                        );
                    }
                    _ => {}
                }
            }
            if header.idFrom == ID_MINI_LIST as usize
                && matches!(header.code, NM_DBLCLK | NM_RETURN)
            {
                let index = if header.code == NM_DBLCLK {
                    let notification = &*(lparam as *const NMITEMACTIVATE);
                    let mut hit = LVHITTESTINFO {
                        pt: notification.ptAction,
                        ..zeroed()
                    };
                    SendMessageW(
                        header.hwndFrom,
                        LVM_SUBITEMHITTEST,
                        0,
                        &mut hit as *mut LVHITTESTINFO as isize,
                    )
                } else {
                    SendMessageW(
                        header.hwndFrom,
                        LVM_GETNEXTITEM,
                        usize::MAX,
                        LVNI_SELECTED as isize,
                    )
                };
                if !state.is_null() {
                    if let Ok(mut app) = (*state).try_borrow_mut() {
                        app.queue_mini_selection(index as i32);
                    }
                }
                return 0;
            }
            if header.idFrom == ID_CHANGED_LIST as usize && header.code == LVN_ITEMCHANGED {
                let notification = &*(lparam as *const NMLISTVIEW);
                if notification.iItem >= 0
                    && notification.uChanged & LVIF_STATE != 0
                    && notification.uNewState & LVIS_SELECTED != 0
                    && notification.uOldState & LVIS_SELECTED == 0
                {
                    let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<App>;
                    if !pointer.is_null() {
                        // 内部刷新持有状态借用，忽略由程序更新产生的同步选择通知
                        if let Ok(mut app) = (*pointer).try_borrow_mut() {
                            if !app.picking && !app.settings_page && !app.changed_list_dirty {
                                app.pending_changed_selection = app
                                    .changed_windows
                                    .get(notification.iItem as usize)
                                    .map(|row| row.window.clone());
                                if app.pending_changed_selection.is_some() {
                                    post(hwnd, EVENT_CHANGED_SELECT, next_interaction() as isize);
                                }
                            }
                        }
                    }
                }
            }
            if header.idFrom == ID_CHANGED_LIST as usize && header.code == NM_CLICK {
                let notification = &*(lparam as *const NMITEMACTIVATE);
                let mut hit = LVHITTESTINFO {
                    pt: notification.ptAction,
                    ..zeroed()
                };
                let index = SendMessageW(
                    header.hwndFrom,
                    LVM_SUBITEMHITTEST,
                    0,
                    &mut hit as *mut LVHITTESTINFO as isize,
                );
                if index < 0 && GetCapture().is_null() {
                    post(hwnd, EVENT_CLEAR_SELECTION, next_interaction() as isize);
                }
            }
            if matches!(header.idFrom as i32, ID_CHANGED_LIST | ID_MINI_LIST)
                && header.code == NM_RCLICK
            {
                let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<App>;
                if !pointer.is_null() {
                    if let Ok(mut app) = (*pointer).try_borrow_mut() {
                        app.queue_window_menu(header.hwndFrom, GetMessagePos() as isize);
                    }
                }
            }
            if header.idFrom == ID_CHANGED_LIST as usize && header.code == NM_DBLCLK {
                let notification = &*(lparam as *const NMITEMACTIVATE);
                if notification.iItem >= 0 {
                    let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<App>;
                    if !pointer.is_null() {
                        if let Ok(mut app) = (*pointer).try_borrow_mut() {
                            if !app.picking && !app.settings_page && !app.changed_list_dirty {
                                // 双击时保存窗口身份，异步处理不能重新按行号查找
                                app.pending_changed_activation = app
                                    .changed_windows
                                    .get(notification.iItem as usize)
                                    .map(|row| row.window.clone());
                                if app.pending_changed_activation.is_some() {
                                    post(hwnd, EVENT_CHANGED_ACTIVATE, 0);
                                }
                            }
                        }
                    }
                }
            }
            return 0;
        }
        WM_MOUSEMOVE if owns_picker_capture(hwnd) => {
            post(hwnd, EVENT_PICK_MOVE, picker_version() as isize);
            return 0;
        }
        WM_LBUTTONDOWN if GetCapture().is_null() => {
            if !in_transparency_controls(hwnd, screen_point(lparam as usize)) {
                post(hwnd, EVENT_CLEAR_SELECTION, next_interaction() as isize);
            }
            return 0;
        }
        WM_ACTIVATE if wparam as u16 == WA_INACTIVE as u16 => {
            post(hwnd, EVENT_DISMISS_PATH, 0);
        }
        WM_ACTIVATEAPP => {
            if wparam == 0 {
                // 即使隐藏主窗口后原控件暂时保留焦点，外部应用也能使用恢复键
                follow_hotkey_focus(hwnd, null_mut());
                post(hwnd, EVENT_DEACTIVATE, interaction_version() as isize);
            } else {
                follow_hotkey_focus(hwnd, GetFocus());
                post(hwnd, EVENT_WINDOW_REFRESH, 0);
            }
        }
        WM_LBUTTONUP if owns_picker_capture(hwnd) => {
            // 使用这条鼠标消息的释放点，避免排队期间光标移动改变选择
            let position = GetMessagePos();
            let point = POINT {
                x: position as u16 as i16 as i32,
                y: (position >> 16) as u16 as i16 as i32,
            };
            let target = control::picker_target(GetAncestor(WindowFromPoint(point), GA_ROOT));
            let revision = picker_version();
            PICK_FINISH.set(target.map(|identity| (identity, revision)));
            post(hwnd, EVENT_PICK_FINISH, revision as isize);
            return 0;
        }
        WM_CAPTURECHANGED => {
            let revision = PICKER_CAPTURE.with(|capture| capture.replace(0));
            if revision != 0 {
                post(hwnd, EVENT_PICK_CANCEL, revision as isize);
                return 0;
            }
        }
        WM_CANCELMODE if owns_picker_capture(hwnd) => {
            post(hwnd, EVENT_PICK_CANCEL, picker_version() as isize);
            return 0;
        }
        WM_WINDOWPOSCHANGED if lparam != 0 => {
            let flags = (*(lparam as *const WINDOWPOS)).flags;
            // 默认处理会同步发送 WM_SIZE，整轮尺寸与控件更新完成后才补绘
            let result = MAIN_REDRAW
                .with(|redraw| redraw.defer(|| DefWindowProcW(hwnd, message, wparam, lparam)));
            if !state.is_null() && GetWindowLongPtrW(hwnd, GWLP_USERDATA) == state as isize {
                // 首次显示、托盘还原和第二次启动唤起主窗口都经过这里
                if flags & SWP_SHOWWINDOW != 0 {
                    queue_main_taskbar_hide(hwnd);
                }
                if let Ok(mut app) = (*state).try_borrow_mut() {
                    if flags & SWP_NOMOVE == 0 || flags & SWP_HIDEWINDOW != 0 {
                        app.hide_path_tooltip();
                    }
                    app.remember_main_window_geometry();
                    if flags & SWP_NOZORDER == 0 {
                        app.sync_topmost_button();
                    }
                } else if flags & SWP_NOZORDER == 0 {
                    // 嵌套通知等待 App 状态释放后再同步图标和提示
                    post(hwnd, EVENT_TOPMOST_SYNC, 0);
                }
                if position_affects_surface(flags) && IsIconic(hwnd) == 0 {
                    layout_for_window_size(hwnd, state);
                }
            }
            return result;
        }
        WM_SIZE => {
            if wparam != SIZE_MINIMIZED as usize {
                layout_for_window_size(hwnd, state);
            } else {
                post(hwnd, EVENT_DISMISS_PATH, 0);
                MAIN_REDRAW.with(WindowRedraw::end_resize);
            }
            return 0;
        }
        WM_ENTERSIZEMOVE => {
            MAIN_REDRAW.with(WindowRedraw::begin_resize);
            return 0;
        }
        WM_EXITSIZEMOVE => {
            MAIN_REDRAW.with(WindowRedraw::end_resize);
            // 拖动结束后完整刷新一次，清理边框及子控件的最终画面
            layout_window(hwnd, state);
            return 0;
        }
        crate::ui::settings_panel::SCROLL_CHANGED => {
            post(hwnd, EVENT_SETTINGS_SCROLL, 0);
            return 0;
        }
        WM_DPICHANGED => {
            let rect = &*(lparam as *const RECT);
            MAIN_REDRAW.with(|redraw| {
                redraw.defer(|| {
                    SetWindowPos(
                        hwnd,
                        null_mut(),
                        rect.left,
                        rect.top,
                        rect.right - rect.left,
                        rect.bottom - rect.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    layout_window(hwnd, state);
                });
            });
            return 0;
        }
        WM_GETMINMAXINFO => {
            let dpi = GetDpiForWindow(hwnd).max(96);
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: minimum_client_width(dpi),
                bottom: minimum_client_height(hwnd, dpi),
            };
            crate::window::container_frame::expand_client(&mut rect, dpi);
            let info = &mut *(lparam as *mut MINMAXINFO);
            info.ptMinTrackSize = POINT {
                x: rect.right - rect.left,
                y: rect.bottom - rect.top,
            };
            return 0;
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC
            if GetDlgCtrlID(lparam as HWND) == ID_SETTINGS_PERCENT =>
        {
            let hdc = wparam as HDC;
            SetTextColor(
                hdc,
                if IsWindowEnabled(lparam as HWND) != 0 {
                    ACCENT
                } else {
                    theme::DISABLED_TEXT
                },
            );
            SetBkColor(hdc, theme::ACCENT_SOFT);
            SetDCBrushColor(hdc, theme::ACCENT_SOFT);
            return GetStockObject(DC_BRUSH) as isize;
        }
        WM_CTLCOLOREDIT
            if GetDlgCtrlID(lparam as HWND) == ID_HOTKEY_INPUT
                || (ID_PRESET_INPUT..ID_PRESET_INPUT + 5)
                    .contains(&GetDlgCtrlID(lparam as HWND)) =>
        {
            let hdc = wparam as HDC;
            SetTextColor(
                hdc,
                if IsWindowEnabled(lparam as HWND) == 0 {
                    theme::DISABLED_TEXT
                } else {
                    TEXT
                },
            );
            SetBkColor(hdc, theme::SURFACE);
            return GetStockObject(WHITE_BRUSH) as isize;
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let id = GetDlgCtrlID(lparam as HWND);
            let color = match id {
                ID_VALUE => ACCENT,
                ID_PROJECT_LINK => ACCENT,
                ID_VERSION => TEXT,
                id if (ID_PRESET_LABEL..ID_PRESET_LABEL + 5).contains(&id) => theme::SETTINGS_LABEL,
                ID_LANGUAGE_LABEL | ID_HOTKEY_LABEL | ID_PROJECT_LABEL | ID_VERSION_LABEL => {
                    theme::SETTINGS_LABEL
                }
                id if id == ID_HOTKEY_INPUT
                    || (ID_PRESET_INPUT..ID_PRESET_INPUT + 5).contains(&id) =>
                {
                    if IsWindowEnabled(lparam as HWND) == 0 {
                        theme::DISABLED_TEXT
                    } else {
                        TEXT
                    }
                }
                ID_TARGET
                | ID_CHANGED_TITLE
                | ID_SETTINGS_TITLE
                | ID_BASIC_TITLE
                | ID_MINI_TITLE
                | ID_TRANSPARENCY_TITLE
                | ID_HOTKEY_TITLE
                | ID_PRESETS_TITLE
                | ID_VERSION_TITLE => TEXT,
                _ => MUTED,
            };
            SetTextColor(hdc, color);
            SetBkColor(hdc, 0x00ffffff);
            return GetStockObject(WHITE_BRUSH) as isize;
        }
        WM_SETCURSOR if owns_picker_capture(hwnd) => {
            SetCursor(LoadCursorW(null_mut(), IDC_CROSS));
            return 1;
        }
        APP_EVENT if wparam == EVENT_DESTROY => {
            DestroyWindow(hwnd);
            return 0;
        }
        APP_EVENT if wparam == EVENT_LAYOUT => {
            LAYOUT_PENDING.with(|pending| pending.set(false));
            if lparam != 0 && !state.is_null() {
                if let Ok(mut app) = (*state).try_borrow_mut() {
                    app.layout_size = None;
                }
            }
            layout_window(hwnd, state);
            // 排队布局已离开父窗原生尺寸处理，同一轮提交完整控件画面
            flush_main_redraw_impl(hwnd, state, true);
            return 0;
        }
        APP_EVENT if wparam == EVENT_REDRAW => {
            // 通过状态借用保护后才消费通知，不让本事件再次排队自身
            MAIN_REDRAW.with(WindowRedraw::finish_notification);
            flush_main_redraw_impl(hwnd, state, true);
            return 0;
        }
        _ => {}
    }

    let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<App>;
    if !pointer.is_null() {
        if message == APP_EVENT && wparam == EVENT_SHOW_ERROR {
            let error = (*pointer)
                .try_borrow_mut()
                .ok()
                .and_then(|mut app| app.pending_error.take());
            if let Some(error) = error {
                // 显示模态窗口前释放状态借用，让嵌套消息循环正常处理事件
                ShowWindow(hwnd, SW_RESTORE);
                SetForegroundWindow(hwnd);
                MessageBoxW(
                    hwnd,
                    wide(&error).as_ptr(),
                    wide(tr("Trans · 提示", "Trans · Notice")).as_ptr(),
                    MB_OK | MB_ICONWARNING,
                );
            }
            return 0;
        }
        if message == APP_EVENT && wparam == EVENT_SHOW_MENU {
            let request = (*pointer).try_borrow_mut().ok().and_then(|mut app| {
                if POPUP_OPEN.get() || app.exiting {
                    return None;
                }
                let request = app.pending_menu.take()?;
                POPUP_OPEN.set(true);
                Some(request)
            });
            if let Some(request) = request {
                // 菜单会运行嵌套消息循环，必须释放状态借用后再显示
                let command = show_popup(hwnd, &request);
                POPUP_OPEN.set(false);
                if let Ok(mut app) = (*pointer).try_borrow_mut() {
                    if IsWindow(hwnd) != 0 {
                        match command {
                            Ok(command) => app.menu_command(request, command),
                            Err(error) => app.report_error(&error),
                        }
                    }
                }
            }
            return 0;
        }
        // 控件可能同步回调父窗口，嵌套消息不重复借用应用状态
        if let Ok(mut app) = (*pointer).try_borrow_mut() {
            match message {
                WM_CREATE => {
                    if let Err(error) = app.initialize(hwnd) {
                        app.initialization_error = Some(error);
                        return -1;
                    }
                    return 0;
                }
                APP_EVENT => {
                    app.event(wparam, lparam);
                    return 0;
                }
                WM_CONTEXTMENU
                    if wparam as HWND == app.control(ID_CHANGED_LIST)
                        || wparam as HWND == app.control(ID_MINI_LIST) =>
                {
                    app.queue_window_menu(wparam as HWND, lparam);
                    return 0;
                }
                tray::CALLBACK_MESSAGE => {
                    let event = lparam as u32 & 0xffff;
                    let icon = (lparam as u32 >> 16) & 0xffff;
                    if icon == tray::TRAY_ID {
                        if event == NIN_SELECT
                            || event == (NIN_SELECT | NINF_KEY)
                            || event == WM_LBUTTONUP
                            || event == WM_LBUTTONDBLCLK
                        {
                            post(hwnd, EVENT_SHOW_MAIN, 0);
                        } else if event == WM_CONTEXTMENU || event == WM_RBUTTONUP {
                            let mut point = screen_point(wparam);
                            if point.x == -1 && point.y == -1 {
                                GetCursorPos(&mut point);
                            }
                            app.queue_menu(PopupRequest::Tray { point });
                        }
                    }
                    return 0;
                }
                WM_ENDSESSION if wparam != 0 => {
                    let _ = app.save_current_settings();
                    app.window_events = None;
                    KillTimer(hwnd, TIMER_TARGET_ACTIVITY);
                    app.exiting = true;
                    app.controller.restore_all();
                    return 0;
                }
                _ => {}
            }
        }
    }
    DefWindowProcW(hwnd, message, wparam, lparam)
}
