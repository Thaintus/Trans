use super::layout::main_content_edges;
use super::messages::{
    background_proc, hotkey_proc, list_theme_proc, picker_proc, search_edit_proc,
    set_restore_binding,
};
use super::*;

pub(super) fn settings_body_control(id: i32) -> bool {
    matches!(
        id,
        ID_BASIC_TITLE
            | ID_DEFAULT_CONTAINER
            | ID_CLOSE_TO_TRAY
            | ID_HIDE_FROM_TASKBAR
            | ID_AUTOSTART
            | ID_AUTOSTART_INFO
            | ID_SHOW_ICONS
            | ID_PRIVACY
            | ID_LANGUAGE_LABEL
            | ID_LANGUAGE
            | ID_TRANSPARENCY_TITLE
            | ID_SETTINGS_SLIDER
            | ID_SETTINGS_PERCENT
            | ID_HOTKEY_TITLE
            | ID_HOTKEY_LABEL
            | ID_HOTKEY_INPUT
            | ID_HOTKEY_SAVE
            | ID_HOTKEY_ENABLED
            | ID_PRESETS_TITLE
            | ID_PRESETS_SAVE
            | ID_VERSION_TITLE
            | ID_VERSION
            | ID_VERSION_LABEL
            | ID_PROJECT_LABEL
            | ID_PROJECT_LINK
    ) || (ID_PRESET_LABEL..ID_PRESET_LABEL + 5).contains(&id)
        || (ID_PRESET_INPUT..ID_PRESET_INPUT + 5).contains(&id)
}

pub(super) fn control_caption(id: i32) -> Option<&'static str> {
    Some(match id {
        ID_PICK => tr("拖动选窗", "Pick a window"),
        ID_REFRESH => tr("刷新", "Refresh"),
        ID_TARGET => tr("未选择窗口", "No selection"),
        ID_TOPMOST => tr("置顶", "On top"),
        ID_SHOW_WINDOW_NAME => tr("显示名称", "Show name"),
        ID_MINI_MODE => tr("迷你模式", "Mini mode"),
        ID_SLIDER => tr("透明度（向右增加）", "Transparency (right to increase)"),
        ID_MINI_SLIDER => tr("透明度（上拉增加）", "Transparency (up to increase)"),
        ID_SELF_SLIDER => tr("Trans 自身透明度", "Trans window transparency"),
        ID_MINI_BACK => tr("返回项目列表", "Back to windows"),
        ID_MINI_OPEN => tr("打开该应用窗口", "Open this app window"),
        5 | ID_TRANSPARENCY_TITLE | ID_SETTINGS_SLIDER => tr("透明度", "Transparency"),
        ID_RESTORE => tr("恢复当前", "Restore current"),
        ID_RESTORE_ALL | ID_HOTKEY_LABEL => tr("恢复全部", "Restore all"),
        ID_SETTINGS | ID_SETTINGS_TITLE => tr("设置", "Settings"),
        ID_SETTINGS_BACK => tr("返回", "Back"),
        ID_BASIC_TITLE => tr("基础配置", "General"),
        ID_DEFAULT_CONTAINER => tr("默认启用独立容器", "Use containers by default"),
        ID_CLOSE_TO_TRAY => tr("关闭至托盘", "Close to tray"),
        ID_HIDE_FROM_TASKBAR => tr("隐藏任务栏", "Hide from taskbar"),
        ID_AUTOSTART => tr("开机自启", "Start with Windows"),
        ID_AUTOSTART_INFO => tr("复制当前程序路径", "Copy current executable path"),
        ID_SHOW_ICONS => tr("展示图标", "Show icons"),
        ID_PRIVACY => tr("隐私模式", "Privacy mode"),
        ID_LANGUAGE_LABEL => tr("语言", "Language"),
        ID_HOTKEY_TITLE => tr("快捷键", "Shortcut"),
        ID_HOTKEY_ENABLED => tr("启用", "Enabled"),
        ID_HOTKEY_SAVE | ID_PRESETS_SAVE => tr("保存", "Save"),
        ID_PRESETS_TITLE => tr("预设档位 (%)", "Presets (%)"),
        ID_EXIT => tr("退出 Trans", "Exit Trans"),
        ID_VERSION_TITLE => tr("关于", "About"),
        ID_PROJECT_LABEL => tr("项目", "Project"),
        ID_VERSION_LABEL => tr("版本", "Version"),
        ID_VERSION => concat!("v.", env!("CARGO_PKG_VERSION")),
        _ => return None,
    })
}

pub(super) unsafe fn set_button_selected(hwnd: HWND, selected: bool) {
    let current = !GetPropW(hwnd, BUTTON_SELECTED_PROP).is_null();
    if current == selected {
        return;
    }
    if selected {
        SetPropW(hwnd, BUTTON_SELECTED_PROP, 1usize as HANDLE);
    } else {
        RemovePropW(hwnd, BUTTON_SELECTED_PROP);
    }
    InvalidateRect(hwnd, null(), 0);
}

pub(super) unsafe fn paint_chrome(hwnd: HWND) {
    let mut paint: PAINTSTRUCT = zeroed();
    let dc = BeginPaint(hwnd, &mut paint);
    if !dc.is_null() && MINI_MODE.get() {
        FillRect(dc, &paint.rcPaint, GetStockObject(WHITE_BRUSH));
    } else if !dc.is_null() {
        let mut rect: RECT = zeroed();
        GetClientRect(hwnd, &mut rect);
        if let Some(buffer) = theme::PaintBuffer::new(dc, paint.rcPaint) {
            draw_chrome(hwnd, buffer.dc(), &rect);
            if !buffer.present(dc) {
                draw_chrome(hwnd, dc, &rect);
            }
        } else {
            draw_chrome(hwnd, dc, &rect);
        }
    }
    EndPaint(hwnd, &paint);
}

pub(super) unsafe fn draw_chrome(hwnd: HWND, dc: HDC, rect: &RECT) {
    FillRect(dc, rect, GetStockObject(WHITE_BRUSH));
    if MINI_MODE.get() {
        return;
    }
    let saved = SaveDC(dc);
    if saved == 0 {
        return;
    }
    let dpi = GetDpiForWindow(hwnd).max(96);
    SelectObject(dc, GetStockObject(DC_PEN));
    SelectObject(dc, GetStockObject(NULL_BRUSH));
    SetDCPenColor(dc, theme::BORDER);
    let footer_line = rect.bottom - pixel(40, dpi);
    let (content_left, content_right) = main_content_edges(*rect, dpi);
    MoveToEx(dc, content_left, footer_line, null_mut());
    LineTo(dc, content_right, footer_line);
    if IsWindowVisible(GetDlgItem(hwnd, ID_SETTINGS_TITLE)) != 0 {
        MoveToEx(dc, content_left, pixel(48, dpi), null_mut());
        LineTo(dc, content_right, pixel(48, dpi));
    } else {
        theme::draw_rounded_surface(
            dc,
            &RECT {
                left: content_left,
                top: pixel(215, dpi),
                right: content_right,
                bottom: rect.bottom - pixel(45, dpi),
            },
            pixel(4, dpi),
            theme::BACKGROUND,
            Some((theme::BORDER, 1)),
        );
    }
    RestoreDC(dc, saved);
}

// 隐藏控件前取消它持有的鼠标捕获，避免离开页面后仍接收拖动或松开消息
pub(super) unsafe fn set_control_visible(hwnd: HWND, visible: bool) {
    let shown = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_VISIBLE != 0;
    if shown != visible {
        if !visible && GetCapture() == hwnd {
            if matches!(GetDlgCtrlID(hwnd), ID_SELF_SLIDER | ID_SETTINGS_SLIDER) {
                // 切换页面或缩窄迷你窗口会打断拖动，保留最后预览的数值
                let percent =
                    SendMessageW(hwnd, TBM_GETPOS, 0, 0).clamp(0, MAX_SELF_TRANSPARENCY as isize);
                post(
                    GetAncestor(hwnd, GA_ROOT),
                    EVENT_SELF_SLIDER,
                    percent | 0x100,
                );
            }
            ReleaseCapture();
        }
        ShowWindow(hwnd, if visible { SW_SHOW } else { SW_HIDE });
    }
}

pub(super) unsafe fn set_text(hwnd: HWND, value: &str) {
    SetWindowTextW(hwnd, wide(value).as_ptr());
}

impl App {
    unsafe fn add(&mut self, class: &str, text: &str, id: i32, style: u32) -> Result<(), String> {
        let text = control_caption(id).unwrap_or(text);
        let parent = if settings_body_control(id) {
            self.settings_panel
                .as_ref()
                .ok_or(tr(
                    "设置滚动区域尚未初始化",
                    "The settings scroll area has not been initialized",
                ))?
                .hwnd()
        } else {
            self.hwnd
        };
        let hwnd = CreateWindowExW(
            0,
            wide(class).as_ptr(),
            wide(text).as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            0,
            0,
            0,
            0,
            parent,
            id as usize as HMENU,
            GetModuleHandleW(null()),
            null(),
        );
        if hwnd.is_null() {
            return Err(format!(
                "{} {id}{} {}",
                tr("无法创建界面控件", "Cannot create UI control"),
                tr("，Windows 错误码", "; Windows error"),
                GetLastError()
            ));
        }
        // 句柄表按 ID 排序，原生窗口仍按创建顺序参与 Tab 导航
        let index = self.controls.partition_point(|item| item.id < id);
        self.controls.insert(
            index,
            Control {
                hwnd,
                id,
                bounds: None,
            },
        );
        if settings_body_control(id) && !self.settings_panel.as_ref().unwrap().install_child(hwnd) {
            return Err(tr(
                "无法初始化设置滚动交互",
                "Cannot initialize settings scrolling",
            )
            .into());
        }
        if class == "BUTTON" {
            match (style & BS_TYPEMASK as u32) as i32 {
                BS_OWNERDRAW if !theme::install_button_hover(hwnd) => {
                    return Err(
                        tr("无法初始化按钮样式", "Cannot initialize the button style").into(),
                    );
                }
                BS_AUTOCHECKBOX if !theme::install_checkbox_theme(hwnd) => {
                    return Err(tr(
                        "无法初始化复选框样式",
                        "Cannot initialize the checkbox style",
                    )
                    .into());
                }
                _ => {}
            }
        }
        if class == "msctls_trackbar32"
            && !theme::install_trackbar_theme(hwnd, id == ID_SELF_SLIDER)
        {
            return Err(tr(
                "无法初始化透明度滑块",
                "Cannot initialize the transparency slider",
            )
            .into());
        }
        Ok(())
    }

    pub(super) unsafe fn initialize(&mut self, hwnd: HWND) -> Result<(), String> {
        self.hwnd = hwnd;
        let policy = DWMNCRP_DISABLED;
        let result = DwmSetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY as u32,
            &policy as *const _ as _,
            size_of::<i32>() as u32,
        );
        if result < 0 {
            return Err(format!(
                "{} (HRESULT 0x{:08X})",
                tr(
                    "无法初始化主窗口标题栏",
                    "Cannot initialize the main window title bar"
                ),
                result as u32
            ));
        }
        apply_main_window_corners(hwnd);
        let menu = GetSystemMenu(hwnd, 0);
        if !menu.is_null() {
            DeleteMenu(menu, SC_MAXIMIZE, MF_BYCOMMAND);
        }
        crate::window::topmost::configure(hwnd, APP_EVENT, EVENT_TOPMOST_COMPLETED);
        self.add(
            "BUTTON",
            "显示名称",
            ID_SHOW_WINDOW_NAME,
            WS_TABSTOP | BS_OWNERDRAW as u32,
        )?;
        self.add(
            "BUTTON",
            "置顶",
            ID_TOPMOST,
            WS_TABSTOP | BS_OWNERDRAW as u32,
        )?;
        self.add(
            "BUTTON",
            "拖动选窗",
            ID_PICK,
            WS_TABSTOP | BS_OWNERDRAW as u32,
        )?;
        self.add(
            "COMBOBOX",
            "",
            ID_WINDOWS,
            WS_TABSTOP
                | WS_VSCROLL
                | CBS_DROPDOWN as u32
                | CBS_AUTOHSCROLL as u32
                | CBS_OWNERDRAWFIXED as u32
                | CBS_HASSTRINGS as u32,
        )?;
        self.add(
            "BUTTON",
            "刷新",
            ID_REFRESH,
            WS_TABSTOP | BS_OWNERDRAW as u32,
        )?;
        self.add(
            "STATIC",
            "未选择窗口",
            ID_TARGET,
            SS_LEFT | SS_CENTERIMAGE | SS_ENDELLIPSIS | SS_NOPREFIX,
        )?;
        self.add("STATIC", "透明度", 5, SS_LEFT)?;
        self.add("STATIC", "0%", ID_VALUE, SS_RIGHT)?;
        self.add(
            "msctls_trackbar32",
            "",
            ID_SLIDER,
            WS_TABSTOP | TBS_NOTICKS | TBS_FIXEDLENGTH,
        )?;
        self.add(
            "msctls_trackbar32",
            "",
            ID_MINI_SLIDER,
            WS_TABSTOP | TBS_VERT | TBS_NOTICKS | TBS_FIXEDLENGTH,
        )?;
        for (index, percent) in self.settings.preset_levels.into_iter().enumerate() {
            self.add(
                "BUTTON",
                &format!("{percent}%"),
                ID_PRESET + index as i32,
                WS_TABSTOP | BS_OWNERDRAW as u32,
            )?;
        }
        self.add(
            "BUTTON",
            "恢复当前",
            ID_RESTORE,
            WS_TABSTOP | BS_OWNERDRAW as u32,
        )?;
        self.add(
            "BUTTON",
            "恢复全部",
            ID_RESTORE_ALL,
            WS_TABSTOP | BS_OWNERDRAW as u32,
        )?;
        self.add("STATIC", "窗口列表", ID_CHANGED_TITLE, SS_LEFT)?;
        self.add(
            "SysListView32",
            "",
            ID_CHANGED_LIST,
            WS_TABSTOP | LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | LVS_SHAREIMAGELISTS,
        )?;
        self.add(
            "BUTTON",
            "设置",
            ID_SETTINGS,
            WS_TABSTOP | BS_OWNERDRAW as u32,
        )?;
        self.add("STATIC", "0%", ID_SELF_LABEL, SS_RIGHT)?;
        self.add(
            "BUTTON",
            "迷你模式",
            ID_MINI_MODE,
            WS_TABSTOP | BS_OWNERDRAW as u32,
        )?;
        self.add("BUTTON", "", ID_MINI_BACK, WS_TABSTOP | BS_OWNERDRAW as u32)?;
        self.add("BUTTON", "", ID_MINI_OPEN, WS_TABSTOP | BS_OWNERDRAW as u32)?;
        self.add(
            "BUTTON",
            "",
            ID_MINI_ORIENTATION,
            WS_TABSTOP | BS_OWNERDRAW as u32,
        )?;
        self.add(
            "STATIC",
            "",
            ID_MINI_TITLE,
            SS_CENTER | SS_CENTERIMAGE | SS_ENDELLIPSIS | SS_NOPREFIX,
        )?;
        self.add(
            "SysListView32",
            "",
            ID_MINI_LIST,
            WS_TABSTOP
                | LVS_REPORT
                | LVS_NOCOLUMNHEADER
                | LVS_SINGLESEL
                | LVS_SHOWSELALWAYS
                | LVS_SHAREIMAGELISTS,
        )?;
        self.mini_list = Some(crate::ui::mini_list::MiniList::new(
            self.control(ID_MINI_LIST),
        )?);
        self.add(
            "msctls_trackbar32",
            "",
            ID_SELF_SLIDER,
            WS_TABSTOP | TBS_NOTICKS,
        )?;
        self.add("STATIC", "设置", ID_SETTINGS_TITLE, SS_OWNERDRAW)?;
        self.add(
            "BUTTON",
            "返回",
            ID_SETTINGS_BACK,
            WS_TABSTOP | BS_OWNERDRAW as u32,
        )?;
        self.settings_panel = Some(SettingsPanel::new(hwnd)?);
        let heading = SS_LEFT | SS_CENTERIMAGE;
        self.add("STATIC", "", ID_BASIC_TITLE, heading)?;
        self.add("STATIC", "", ID_LANGUAGE_LABEL, SS_LEFT | SS_CENTERIMAGE)?;
        self.add(
            "COMBOBOX",
            "",
            ID_LANGUAGE,
            WS_TABSTOP
                | CBS_DROPDOWNLIST as u32
                | CBS_OWNERDRAWFIXED as u32
                | CBS_HASSTRINGS as u32,
        )?;
        for name in ["中文", "English"] {
            if SendMessageW(
                self.control(ID_LANGUAGE),
                CB_ADDSTRING,
                0,
                wide(name).as_ptr() as isize,
            ) < 0
            {
                return Err(tr("无法初始化语言选项", "Cannot initialize language options").into());
            }
        }
        if !theme::install_dropdown_theme(self.control(ID_LANGUAGE)) {
            return Err(tr(
                "无法初始化语言选择框样式",
                "Cannot initialize the language selector style",
            )
            .into());
        }
        for id in GENERAL_OPTIONS {
            self.add("BUTTON", "", id, WS_TABSTOP | BS_AUTOCHECKBOX as u32)?;
        }
        self.add(
            "BUTTON",
            "",
            ID_AUTOSTART_INFO,
            WS_TABSTOP | BS_OWNERDRAW as u32,
        )?;
        self.add("STATIC", "", ID_TRANSPARENCY_TITLE, heading)?;
        self.add(
            "msctls_trackbar32",
            "",
            ID_SETTINGS_SLIDER,
            WS_TABSTOP | TBS_NOTICKS | TBS_FIXEDLENGTH,
        )?;
        self.add(
            "EDIT",
            "0",
            ID_SETTINGS_PERCENT,
            WS_TABSTOP | ES_NUMBER as u32 | ES_RIGHT as u32 | ES_AUTOHSCROLL as u32,
        )?;
        let percent = self.control(ID_SETTINGS_PERCENT);
        SendMessageW(percent, EM_SETLIMITTEXT, 3, 0);
        if !theme::install_percent_input_theme(percent) {
            return Err(tr(
                "无法初始化透明度输入样式",
                "Cannot initialize the transparency input style",
            )
            .into());
        }
        self.add("STATIC", "", ID_HOTKEY_TITLE, heading)?;
        self.add(
            "BUTTON",
            "启用",
            ID_HOTKEY_ENABLED,
            WS_TABSTOP | BS_AUTOCHECKBOX as u32 | BS_RIGHT as u32,
        )?;
        self.add(
            "STATIC",
            "恢复全部",
            ID_HOTKEY_LABEL,
            SS_LEFT | SS_CENTERIMAGE,
        )?;
        self.add("msctls_hotkey32", "", ID_HOTKEY_INPUT, WS_TABSTOP)?;
        if !theme::install_hotkey_theme(self.control(ID_HOTKEY_INPUT)) {
            return Err(tr(
                "无法初始化快捷键输入样式",
                "Cannot initialize the shortcut input style",
            )
            .into());
        }
        self.add(
            "BUTTON",
            "保存",
            ID_HOTKEY_SAVE,
            WS_TABSTOP | BS_OWNERDRAW as u32,
        )?;
        self.add("STATIC", "", ID_PRESETS_TITLE, heading)?;
        for index in 0..5 {
            self.add(
                "STATIC",
                &format!("{}", index + 1),
                ID_PRESET_LABEL + index,
                SS_CENTER | SS_CENTERIMAGE,
            )?;
            self.add(
                "EDIT",
                "",
                ID_PRESET_INPUT + index,
                WS_TABSTOP | ES_NUMBER as u32 | ES_CENTER as u32 | ES_AUTOHSCROLL as u32,
            )?;
            let input = self.control(ID_PRESET_INPUT + index);
            SendMessageW(input, EM_SETLIMITTEXT, 3, 0);
            if !theme::install_input_theme(input) {
                return Err(tr(
                    "无法初始化预设档位输入样式",
                    "Cannot initialize the preset input style",
                )
                .into());
            }
        }
        self.add(
            "BUTTON",
            "保存",
            ID_PRESETS_SAVE,
            WS_TABSTOP | BS_OWNERDRAW as u32,
        )?;
        self.add(
            "BUTTON",
            "退出 Trans",
            ID_EXIT,
            WS_TABSTOP | BS_OWNERDRAW as u32,
        )?;
        self.add("STATIC", "", ID_VERSION_TITLE, heading)?;
        self.add(
            "STATIC",
            "",
            ID_VERSION_LABEL,
            SS_LEFT | SS_CENTERIMAGE | SS_NOPREFIX,
        )?;
        self.add(
            "STATIC",
            "",
            ID_VERSION,
            SS_LEFT | SS_CENTERIMAGE | SS_NOPREFIX,
        )?;
        self.add(
            "STATIC",
            "",
            ID_PROJECT_LABEL,
            SS_LEFT | SS_ENDELLIPSIS | SS_NOPREFIX,
        )?;
        self.add(
            "SysLink",
            &format!("<a href=\"{PROJECT_URL}\">{PROJECT_URL} ↗</a>"),
            ID_PROJECT_LINK,
            WS_TABSTOP | LWS_TRANSPARENT | LWS_NOPREFIX,
        )?;
        let mut combo_info = COMBOBOXINFO {
            cbSize: size_of::<COMBOBOXINFO>() as u32,
            ..zeroed()
        };
        if GetComboBoxInfo(self.control(ID_WINDOWS), &mut combo_info) == 0 {
            return Err(tr(
                "无法初始化窗口搜索框",
                "Cannot initialize the window search box",
            )
            .into());
        }
        self.combo_edit = combo_info.hwndItem;
        self.combo_list = combo_info.hwndList;
        if !theme::install_combo_theme(self.control(ID_WINDOWS), self.combo_edit) {
            return Err(tr(
                "无法初始化窗口搜索框样式",
                "Cannot initialize the window search box style",
            )
            .into());
        }
        if SetWindowSubclass(self.combo_edit, Some(search_edit_proc), 3, hwnd as usize) == 0 {
            return Err(tr(
                "无法初始化窗口搜索输入",
                "Cannot initialize window search input",
            )
            .into());
        }
        SendMessageW(self.control(ID_WINDOWS), CB_LIMITTEXT, 256, 0);
        for item in &self.controls {
            if matches!(
                item.id,
                5 | ID_TARGET | ID_VALUE | ID_CHANGED_TITLE | ID_SELF_LABEL
            ) && SetWindowSubclass(item.hwnd, Some(background_proc), 4, hwnd as usize) == 0
            {
                return Err(tr(
                    "无法初始化界面选择状态",
                    "Cannot initialize the UI selection state",
                )
                .into());
            }
        }
        let list = self.control(ID_CHANGED_LIST);
        if SetWindowSubclass(list, Some(list_theme_proc), 5, 0) == 0 {
            return Err(tr(
                "无法初始化窗口列表样式",
                "Cannot initialize the window list style",
            )
            .into());
        }
        if !crate::ui::list_scrollbar::install(list) {
            return Err(tr(
                "无法初始化窗口列表滚动条样式",
                "Cannot initialize the window list scrollbar style",
            )
            .into());
        }
        SendMessageW(list, LVM_SETBKCOLOR, 0, theme::SURFACE as isize);
        SendMessageW(list, LVM_SETTEXTBKCOLOR, 0, theme::SURFACE as isize);
        SendMessageW(list, LVM_SETTEXTCOLOR, 0, TEXT as isize);
        SendMessageW(
            list,
            LVM_SETEXTENDEDLISTVIEWSTYLE,
            (LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER) as usize,
            (LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER) as isize,
        );
        for (index, name) in [tr("窗口名称", "Window"), tr("透明度", "%"), "PID"]
            .iter()
            .enumerate()
        {
            let mut text = wide(name);
            let column = LVCOLUMNW {
                mask: LVCF_TEXT | LVCF_WIDTH | LVCF_FMT,
                fmt: LVCFMT_LEFT,
                cx: 100,
                pszText: text.as_mut_ptr(),
                ..zeroed()
            };
            if SendMessageW(
                list,
                LVM_INSERTCOLUMNW,
                index,
                &column as *const LVCOLUMNW as isize,
            ) == -1
            {
                return Err(tr(
                    "无法初始化已调整窗口列表",
                    "Cannot initialize the managed window list",
                )
                .to_owned());
            }
        }
        let header = SendMessageW(list, LVM_GETHEADER, 0, 0) as HWND;
        if !header.is_null() {
            let style = GetWindowLongPtrW(header, GWL_STYLE);
            SetWindowLongPtrW(
                header,
                GWL_STYLE,
                (style & !(HDS_NOSIZING as isize)) | HDS_FULLDRAG as isize,
            );
        }
        if SetWindowSubclass(self.control(ID_PICK), Some(picker_proc), 1, hwnd as usize) == 0 {
            return Err(tr(
                "无法初始化拖动选窗，请重新打开应用",
                "Cannot initialize drag-to-select; reopen the application",
            )
            .to_owned());
        }
        self.picker_tooltip = ControlTooltip::new(
            hwnd,
            self.control(ID_PICK),
            tr("按住并拖动，选择窗口", "Hold and drag to pick a window"),
        );
        self.refresh_tooltip = ControlTooltip::new(
            hwnd,
            self.control(ID_REFRESH),
            tr("刷新窗口列表", "Refresh window list"),
        );
        self.name_tooltip = ControlTooltip::new(
            hwnd,
            self.control(ID_SHOW_WINDOW_NAME),
            tr("隐藏顶部窗口名称", "Hide the window name above"),
        );
        self.topmost_tooltip = ControlTooltip::new(
            hwnd,
            self.control(ID_TOPMOST),
            tr("置顶 Trans 窗口", "Keep Trans on top"),
        );
        self.mini_tooltip = ControlTooltip::new(
            hwnd,
            self.control(ID_MINI_MODE),
            tr("切换到迷你模式", "Switch to mini mode"),
        );
        self.mini_open_tooltip = ControlTooltip::new(
            hwnd,
            self.control(ID_MINI_OPEN),
            tr("打开该应用窗口", "Open this app window"),
        );
        self.mini_orientation_tooltip = ControlTooltip::new(
            hwnd,
            self.control(ID_MINI_ORIENTATION),
            self.mini_orientation_caption(),
        );
        self.path_tooltip = Some(PathTooltip::install(self.control(ID_AUTOSTART_INFO))?);
        SendMessageW(self.control(ID_SLIDER), TBM_SETRANGEMIN, 0, 0);
        SendMessageW(self.control(ID_SLIDER), TBM_SETRANGEMAX, 1, 100);
        SendMessageW(self.control(ID_SLIDER), TBM_SETPAGESIZE, 0, 5);
        SendMessageW(self.control(ID_MINI_SLIDER), TBM_SETRANGEMIN, 0, 0);
        SendMessageW(self.control(ID_MINI_SLIDER), TBM_SETRANGEMAX, 1, 100);
        SendMessageW(self.control(ID_MINI_SLIDER), TBM_SETPAGESIZE, 0, 5);
        SendMessageW(self.control(ID_MINI_SLIDER), TBM_SETPOS, 1, 100);
        for id in [ID_SELF_SLIDER, ID_SETTINGS_SLIDER] {
            let slider = self.control(id);
            SendMessageW(slider, TBM_SETRANGEMIN, 0, 0);
            SendMessageW(slider, TBM_SETRANGEMAX, 1, MAX_SELF_TRANSPARENCY as isize);
            SendMessageW(slider, TBM_SETPAGESIZE, 0, 5);
        }
        self.sync_tray_options();
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        self.sync_topmost_button();
        for (id, checked) in [
            (ID_DEFAULT_CONTAINER, self.settings.default_container),
            (ID_SHOW_ICONS, self.settings.show_icons),
            (ID_PRIVACY, self.settings.privacy_mode),
        ] {
            self.set_checked(id, checked);
        }
        self.load_hotkey_controls();
        self.load_preset_controls();
        self.apply_language_text();
        if SetWindowSubclass(
            self.control(ID_HOTKEY_INPUT),
            Some(hotkey_proc),
            2,
            hwnd as usize,
        ) == 0
        {
            return Err(tr("无法初始化快捷键输入", "Cannot initialize shortcut input").into());
        }
        if let Err(error) = set_restore_binding(hwnd, self.settings.restore_hotkey, GetFocus()) {
            self.report_error(&error);
        }
        self.layout();
        // 搜索候选在实际输入、展开或键盘聚焦时加载
        self.refresh_changed_list(false);
        self.update_page_visibility();
        self.set_self_transparency(self.settings.self_transparency, false);
        self.update_enabled();
        self.tray = Some(TrayIcon::new(hwnd));
        TASKBAR_CREATED.set(RegisterWindowMessageW(windows_sys::core::w!(
            "TaskbarCreated"
        )));
        TASKBAR_BUTTON_CREATED.set(RegisterWindowMessageW(windows_sys::core::w!(
            "TaskbarButtonCreated"
        )));
        if let Err(error) = self.ensure_tray() {
            self.report_error(&format!(
                "{error}\n{}",
                tr(
                    "主窗口会保持可见，请稍后重试",
                    "The main window will remain visible; try again later"
                )
            ));
        }
        if let Some(error) = self.startup_warning.take() {
            self.report_error(&format!(
                "{error}\n{}",
                tr(
                    "本次使用默认设置，可在设置页重新保存",
                    "Default settings are being used; save your preferences again in Settings"
                )
            ));
        }
        Ok(())
    }

    pub(super) unsafe fn sync_mini_tooltips(&self, stage: u8) {
        if let Some(tooltip) = &self.mini_tooltip {
            tooltip.set_active(self.mini_mode_button_visible(stage) && !self.picking);
        }
        if let Some(tooltip) = &self.mini_orientation_tooltip {
            tooltip.set_active(stage >= 1 && !self.settings_page && !self.picking);
        }
    }

    unsafe fn sync_tooltip_visibility(&self, stage: u8) {
        self.sync_mini_tooltips(stage);
        let mini_detail = self.mini_mode && self.mini_detail.is_some();
        for (tooltip, visible) in [
            (&self.topmost_tooltip, !mini_detail),
            (&self.picker_tooltip, !mini_detail),
            (&self.name_tooltip, !self.mini_mode),
            (&self.refresh_tooltip, !self.mini_mode),
            (&self.mini_open_tooltip, mini_detail),
        ] {
            if let Some(tooltip) = tooltip {
                tooltip.set_active(visible && !self.settings_page && !self.picking);
            }
        }
    }

    pub(super) unsafe fn update_page_visibility(&self) {
        let (stage, mini_title_visible) = self.current_mini_visibility();
        self.sync_tooltip_visibility(stage);
        for control in &self.controls {
            if control.id == ID_SELF_SLIDER
                || (self.mini_mode
                    && matches!(
                        control.id,
                        ID_MINI_MODE | ID_MINI_ORIENTATION | ID_MINI_BACK | ID_TOPMOST
                    ))
            {
                continue;
            }
            let visible = if self.mini_mode {
                match control.id {
                    ID_PICK => self.mini_detail.is_none(),
                    ID_MINI_LIST => self.mini_detail.is_none() && !self.changed_windows.is_empty(),
                    ID_MINI_TITLE => mini_title_visible,
                    ID_MINI_OPEN => self.mini_detail.is_some(),
                    ID_SLIDER => self.mini_detail.is_some() && mini_horizontal_active(),
                    ID_MINI_SLIDER => self.mini_detail.is_some() && !mini_horizontal_active(),
                    _ => false,
                }
            } else {
                match control.id {
                    ID_MINI_SLIDER | ID_MINI_LIST | ID_MINI_BACK | ID_MINI_TITLE | ID_MINI_OPEN
                    | ID_MINI_ORIENTATION => false,
                    ID_TARGET => !self.settings_page && self.settings.show_window_name,
                    ID_SETTINGS => true,
                    ID_SELF_LABEL => !self.settings_page,
                    ID_SETTINGS_TITLE | ID_SETTINGS_BACK | ID_EXIT => self.settings_page,
                    ID_HIDE_FROM_TASKBAR => self.settings_page && self.settings.close_to_tray,
                    id if settings_body_control(id) => self.settings_page,
                    _ => !self.settings_page,
                }
            };
            set_control_visible(control.hwnd, visible);
        }
        self.update_mini_action_visibility(stage);
        self.update_self_slider_visibility(stage);
        if let Some(panel) = &self.settings_panel {
            panel.show(self.settings_page && !self.mini_mode);
        }
    }

    pub(super) unsafe fn update_enabled(&self) {
        let interactive = !self.picking && !EXIT_PENDING.get();
        for id in [
            ID_MINI_MODE,
            ID_MINI_ORIENTATION,
            ID_MINI_LIST,
            ID_MINI_BACK,
            ID_SHOW_WINDOW_NAME,
            ID_WINDOWS,
            ID_REFRESH,
            ID_CHANGED_LIST,
            ID_SETTINGS,
            ID_SELF_SLIDER,
            ID_SETTINGS_SLIDER,
            ID_SETTINGS_PERCENT,
        ] {
            EnableWindow(self.control(id), interactive as i32);
        }
        for id in [ID_PICK, ID_TOPMOST] {
            EnableWindow(self.control(id), (!EXIT_PENDING.get()) as i32);
        }
        let detaching = self
            .selected
            .as_ref()
            .is_some_and(|window| self.controller.is_detaching(window));
        let available = self.selected_valid && interactive && !detaching;
        EnableWindow(self.control(ID_SLIDER), available as i32);
        EnableWindow(self.control(ID_MINI_SLIDER), available as i32);
        EnableWindow(self.control(ID_MINI_OPEN), available as i32);
        for id in ID_PRESET..ID_PRESET + 5 {
            EnableWindow(self.control(id), available as i32);
        }
        let changed = self
            .selected
            .as_ref()
            .is_some_and(|window| self.controller.is_changed(window));
        EnableWindow(
            self.control(ID_RESTORE),
            (changed && interactive && !detaching) as i32,
        );
        EnableWindow(
            self.control(ID_RESTORE_ALL),
            (!EXIT_PENDING.get() && self.controller.has_changed_windows()) as i32,
        );
        SendMessageW(self.control(ID_PICK), BM_SETSTATE, self.picking as usize, 0);
        self.sync_tooltip_visibility(self.current_mini_visibility().0);
        for (index, percent) in self.settings.preset_levels.iter().enumerate() {
            set_button_selected(
                self.control(ID_PRESET + index as i32),
                self.selected_valid && self.last_percent == *percent,
            );
        }
    }
}
