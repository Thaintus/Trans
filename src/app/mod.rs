use std::cell::{Cell, RefCell};
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::rc::Rc;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY,
};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemServices::{
    SS_CENTER, SS_CENTERIMAGE, SS_ENDELLIPSIS, SS_LEFT, SS_NOPREFIX, SS_OWNERDRAW, SS_RIGHT,
};
use windows_sys::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcessId, GetCurrentThreadId,
};
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::{
    DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass, ShellExecuteW, NINF_KEY, NIN_SELECT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::config::hotkey::Hotkey;
use crate::config::localization::{set_language, tr, Language};
use crate::config::settings::{Settings, WindowGeometry, MAX_SELF_TRANSPARENCY};
use crate::platform::autostart;
use crate::platform::taskbar::TaskbarList;
use crate::platform::tray::{self, TrayIcon};
use crate::ui::compact_menu;
use crate::ui::list_layout::{percent_text, set_list_cell, set_list_percent};
use crate::ui::path_tooltip::PathTooltip;
use crate::ui::picker_overlay::PickerOverlay;
use crate::ui::redraw::{position_affects_surface, WindowRedraw};
use crate::ui::settings_panel::{SettingsPanel, HEADER_HEIGHT, MAX_GENERAL_ROWS, OPTION_PITCH};
use crate::ui::theme::{self, ButtonStyle, ACCENT, MUTED, TEXT};
use crate::window::container::HostingMode;
use crate::window::control::{
    self, same_window, ChangedWindowInfo, WindowController, WindowIdentity, WindowInfo,
};
use crate::window::events::WindowEvents;
use crate::window::presentation::{IconList, PrivacyNames};
use crate::window::search::{display_title, filter_windows};

mod actions;
mod controls;
mod layout;
mod messages;
mod mini;
mod preferences;
#[cfg(test)]
mod resize_tests;
mod startup;
mod targets;

pub(crate) use startup::{run, show_startup_error};

const CLASS_NAME: &str = "Trans.MainWindow.1";
const SMOKE_CLASS_NAME: &str = "Trans.Smoke.MainWindow.1";
const APP_EVENT: u32 = WM_APP + 1;
const LIST_COLUMN_RESIZE: u32 = WM_APP + 3;
const TARGET_ACTIVITY_MESSAGE: u32 = WM_APP + 5;
const EVENT_LAYOUT: usize = 1;
const EVENT_PICK_START: usize = 2;
const EVENT_PICK_MOVE: usize = 3;
const EVENT_PICK_FINISH: usize = 4;
const EVENT_PICK_CANCEL: usize = 5;
const EVENT_SLIDER: usize = 6;
const EVENT_CLOSE: usize = 7;
const EVENT_DESTROY: usize = 8;
const EVENT_COMMAND: usize = 9;
const EVENT_SHOW_ERROR: usize = 10;
const EVENT_CHANGED_SELECT: usize = 11;
const EVENT_WINDOW_REFRESH: usize = 12;
const EVENT_SELF_SLIDER: usize = 13;
const EVENT_SHOW_MENU: usize = 14;
const EVENT_SHOW_MAIN: usize = 15;
const EVENT_TRAY_READD: usize = 16;
const EVENT_EXIT: usize = 17;
const EVENT_CHANGED_ACTIVATE: usize = 18;
const EVENT_HOTKEY_FOCUS: usize = 19;
const EVENT_RESTORE_HOTKEY: usize = 20;
const EVENT_WINDOW_SEARCH: usize = 21;
const EVENT_WINDOW_CHOOSE: usize = 22;
const EVENT_CLEAR_SELECTION: usize = 23;
const EVENT_DEACTIVATE: usize = 24;
const EVENT_SETTINGS_SCROLL: usize = 25;
const EVENT_LANGUAGE_CHANGE: usize = 26;
const EVENT_TARGET_ACTIVITY: usize = 27;
const EVENT_ESCAPE: usize = 28;
const EVENT_TOPMOST_COMPLETED: usize = 29;
const EVENT_ABOUT_LINK: usize = 30;
const EVENT_MINI_SELECT: usize = 31;
const EVENT_MINI_SLIDER: usize = 32;
const EVENT_MINI_ACTIVATE: usize = 33;
const EVENT_REDRAW: usize = 34;
const EVENT_TOPMOST_SYNC: usize = 35;
const EVENT_DISMISS_PATH: usize = 36;
const EVENT_HIDE_FROM_TASKBAR: usize = 37;
const EVENT_COPY_PATH: usize = 38;
const EVENT_SETTINGS_PERCENT_KEY: usize = 39;
const HOTKEY_RESTORE: i32 = 1;
const PLAIN_ESCAPE: Hotkey = Hotkey {
    modifiers: 0,
    key: VK_ESCAPE as u32,
};
const TIMER_TARGET_ACTIVITY: usize = 2;
const ICON_RESOURCE: usize = 101;
const ID_PICK: i32 = 100;
const ID_WINDOWS: i32 = 101;
const ID_REFRESH: i32 = 102;
const ID_TARGET: i32 = 103;
const ID_VALUE: i32 = 105;
const ID_SLIDER: i32 = 106;
const ID_MINI_SLIDER: i32 = 107;
const ID_PRESET: i32 = 110;
const ID_RESTORE: i32 = 120;
const ID_RESTORE_ALL: i32 = 121;
const ID_TOPMOST: i32 = 122;
const ID_SHOW_WINDOW_NAME: i32 = 123;
const ID_CHANGED_TITLE: i32 = 126;
const ID_CHANGED_LIST: i32 = 128;
const ID_SETTINGS: i32 = 130;
const ID_SELF_LABEL: i32 = 131;
const ID_SELF_SLIDER: i32 = 132;
const ID_MINI_MODE: i32 = 133;
const ID_MINI_LIST: i32 = 134;
const ID_MINI_BACK: i32 = 135;
const ID_MINI_TITLE: i32 = 136;
const ID_MINI_OPEN: i32 = 137;
const ID_MINI_ORIENTATION: i32 = 138;
const ID_SETTINGS_TITLE: i32 = 140;
const ID_SETTINGS_BACK: i32 = 141;
const ID_CLOSE_TO_TRAY: i32 = 142;
const ID_SHOW_ICONS: i32 = 143;
const ID_PRIVACY: i32 = 144;
const ID_HOTKEY_TITLE: i32 = 145;
const ID_EXIT: i32 = 146;
const ID_HOTKEY_LABEL: i32 = 147;
const ID_HOTKEY_INPUT: i32 = 148;
const ID_HOTKEY_SAVE: i32 = 149;
const ID_HOTKEY_ENABLED: i32 = 150;
const ID_BASIC_TITLE: i32 = 151;
const ID_LANGUAGE_LABEL: i32 = 152;
const ID_LANGUAGE: i32 = 153;
const ID_DEFAULT_CONTAINER: i32 = 154;
const ID_VERSION: i32 = 155;
const ID_VERSION_TITLE: i32 = 156;
const ID_VERSION_LABEL: i32 = 157;
const ID_AUTOSTART: i32 = 158;
const ID_AUTOSTART_INFO: i32 = 159;
const ID_PRESETS_TITLE: i32 = 160;
const ID_PRESETS_SAVE: i32 = 161;
const ID_HIDE_FROM_TASKBAR: i32 = 162;
const ID_PROJECT_LABEL: i32 = 164;
const ID_PROJECT_LINK: i32 = 165;
const ID_TRANSPARENCY_TITLE: i32 = 166;
const ID_SETTINGS_SLIDER: i32 = 167;
const ID_SETTINGS_PERCENT: i32 = 168;
const PROJECT_URL: &str = "https://github.com/Thaintus/Trans";
const ID_PRESET_LABEL: i32 = 170;
const ID_PRESET_INPUT: i32 = 180;
const GENERAL_OPTIONS: [i32; MAX_GENERAL_ROWS] = [
    ID_DEFAULT_CONTAINER,
    ID_CLOSE_TO_TRAY,
    ID_HIDE_FROM_TASKBAR,
    ID_PRIVACY,
    ID_SHOW_ICONS,
    ID_AUTOSTART,
];
const MENU_RESTORE_WINDOW: u32 = 200;
const MENU_OPEN: u32 = 201;
const MENU_SETTINGS: u32 = 203;
const MENU_EXIT: u32 = 204;
const MENU_HIDE_TASKBAR: u32 = 205;
const MENU_SHOW_TASKBAR: u32 = 206;
const MENU_ENABLE_CONTAINER: u32 = 207;
const MENU_DISABLE_CONTAINER: u32 = 208;
const MENU_TOPMOST_WINDOW: u32 = 209;
const MENU_CANCEL_TOPMOST: u32 = 210;
const MENU_TOGGLE_MODE: u32 = 211;
// windows-sys 未导出该别名，Windows SDK 将 TBM_GETPOS 定义为 WM_USER
const TBM_GETPOS: u32 = WM_USER;
const WIDTH: i32 = 340;
const HEIGHT: i32 = 364;
const MIN_WIDTH: i32 = 300;
const MINI_WIDTH: i32 = 168;
const MINI_MIN_WIDTH: i32 = 35;
const MINI_HEIGHT: i32 = 340;
const MINI_MIN_HEIGHT: i32 = 150;
const MINI_HORIZONTAL_WIDTH: i32 = 340;
const MINI_HORIZONTAL_HEIGHT: i32 = 84;
const MINI_HORIZONTAL_MIN_WIDTH: i32 = 150;
const MINI_HORIZONTAL_MIN_HEIGHT: i32 = 35;
const MINI_DETAIL_TITLE_MIN_HEIGHT: i32 = 190;
const MINI_DETAIL_TITLE_MIN_WIDTH: i32 = 100;
const SELF_SLIDER_WIDTH: i32 = 88;
const PICKER_BUTTON_SIZE: i32 = 32;
const MINI_ACTION_BUTTON_SIZE: i32 = 24;
const MIN_MAIN_BODY_HEIGHT: i32 = 262;
const DEFAULT_HEADER_HEIGHT: i32 = 18;
const MAIN_STYLE: u32 = (WS_OVERLAPPEDWINDOW & !WS_MAXIMIZEBOX) | WS_CLIPCHILDREN;
const BUTTON_SELECTED_PROP: *const u16 = windows_sys::core::w!("Trans.Ui.Selected");

thread_local! {
    static MAIN_FRAME: crate::window::container_frame::ContainerFrame = const { crate::window::container_frame::ContainerFrame::without_maximize() };
    static MINI_FRAME: crate::window::container_frame::ContainerFrame = const { crate::window::container_frame::ContainerFrame::close_only() };
    // 同步窗口消息可在 App 已借用时读取模式，避免尺寸切换重入
    static MINI_MODE: Cell<bool> = const { Cell::new(false) };
    static MINI_HORIZONTAL_ACTIVE: Cell<bool> = const { Cell::new(false) };
    // 消息循环重入时也能按接收瞬间的菜单和快捷键状态分派
    static POPUP_OPEN: Cell<bool> = const { Cell::new(false) };
    static EXIT_PENDING: Cell<bool> = const { Cell::new(false) };
    // Explorer 可在 COM 调用期间同步通知，登记消息独立于 App 借用
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static TASKBAR_BUTTON_CREATED: Cell<u32> = const { Cell::new(0) };
    static TASKBAR_HIDE_PENDING: Cell<bool> = const { Cell::new(false) };
    static RESTORE_BINDING: Cell<Option<RestoreBinding>> = const { Cell::new(None) };
    static DEFERRED_EVENTS: RefCell<Vec<(HWND, usize, isize)>> = const { RefCell::new(Vec::new()) };
    static INTERACTION_VERSION: Cell<usize> = const { Cell::new(0) };
    static PICKER_VERSION: Cell<usize> = const { Cell::new(0) };
    static PICKER_CAPTURE: Cell<usize> = const { Cell::new(0) };
    static PICK_FINISH: Cell<Option<(WindowIdentity, usize)>> = const { Cell::new(None) };
    static SEARCH_VERSION: Cell<usize> = const { Cell::new(0) };
    static SEARCH_COMPOSING: Cell<bool> = const { Cell::new(false) };
    static SEARCH_COMPOSITION_VERSION: Cell<usize> = const { Cell::new(0) };
    static COMBO_UPDATING: Cell<bool> = const { Cell::new(false) };
    static LAYOUT_PENDING: Cell<bool> = const { Cell::new(false) };
    static LAYOUT_IN_PROGRESS: Cell<bool> = const { Cell::new(false) };
    static MAIN_REDRAW: WindowRedraw = const { WindowRedraw::new() };
    static LIST_COLUMNS_SIZING: Cell<bool> = const { Cell::new(false) };
    static LIST_COLUMN_WEIGHTS: Cell<[u32; 3]> = const { Cell::new([3, 1, 1]) };
    static LIST_COLUMN_REQUEST: Cell<Option<(usize, i32)>> = const { Cell::new(None) };
    static SEARCH_REQUEST: RefCell<Option<SearchRequest>> = const { RefCell::new(None) };
    static WINDOW_OPTIONS: RefCell<Vec<WindowIdentity>> = const { RefCell::new(Vec::new()) };
    static WINDOW_CHOICE: Cell<Option<WindowIdentity>> = const { Cell::new(None) };
}

struct SearchRequest {
    query: Option<String>,
    open: bool,
    refresh: bool,
}

fn search_version() -> usize {
    SEARCH_VERSION.with(Cell::get)
}

fn search_composing() -> bool {
    SEARCH_COMPOSING.with(Cell::get)
}

fn combo_updating() -> bool {
    COMBO_UPDATING.with(Cell::get)
}

fn set_combo_updating(value: bool) {
    COMBO_UPDATING.with(|updating| updating.set(value));
}

fn invalidate_window_search() {
    SEARCH_VERSION.with(|version| version.set(version.get().wrapping_add(1).max(1)));
    SEARCH_REQUEST.with(|request| {
        request.borrow_mut().take();
    });
}

unsafe fn queue_window_search(hwnd: HWND, open: bool, refresh: bool, query: Option<String>) {
    let previous = SEARCH_REQUEST.with(|request| request.borrow_mut().take());
    let refresh = refresh || previous.as_ref().is_some_and(|request| request.refresh);
    invalidate_window_search();
    SEARCH_REQUEST.with(|request| {
        *request.borrow_mut() = Some(SearchRequest {
            query: query.or_else(|| previous.and_then(|request| request.query)),
            open,
            refresh,
        });
    });
    post(hwnd, EVENT_WINDOW_SEARCH, search_version() as isize);
}

unsafe fn queue_window_choice(hwnd: HWND, combo: HWND, first_match: bool) {
    if combo_updating() || search_composing() {
        return;
    }
    let index = SendMessageW(combo, CB_GETCURSEL, 0, 0);
    if index < 0 && !first_match {
        return;
    }
    let index = index.max(0) as usize;
    let choice = WINDOW_OPTIONS.with(|options| options.borrow().get(index).copied());
    if choice.is_some() {
        WINDOW_CHOICE.set(choice);
        invalidate_window_search();
        post(hwnd, EVENT_WINDOW_CHOOSE, next_interaction() as isize);
    }
}

fn interaction_version() -> usize {
    INTERACTION_VERSION.with(Cell::get)
}

fn next_interaction() -> usize {
    INTERACTION_VERSION.with(|version| {
        let next = version.get().wrapping_add(1).max(1);
        version.set(next);
        next
    })
}

fn picker_version() -> usize {
    PICKER_VERSION.with(Cell::get)
}

fn next_picker_version() -> usize {
    PICKER_VERSION.with(|version| {
        let next = version.get().wrapping_add(1).max(1);
        version.set(next);
        next
    })
}

unsafe fn owns_picker_capture(hwnd: HWND) -> bool {
    // 标题栏移动和边框缩放也会捕获主窗，只有准星拖动可标记为选窗捕获
    PICKER_CAPTURE.with(|capture| capture.get() != 0 && capture.get() == picker_version())
        && GetCapture() == hwnd
}

unsafe fn release_picker_capture(hwnd: HWND) {
    let owned = owns_picker_capture(hwnd);
    // 先撤销选窗标记，避免释放产生的同步通知误取消下一次拖动
    PICKER_CAPTURE.with(|capture| capture.set(0));
    if owned {
        ReleaseCapture();
    }
}

struct DeferredEventFlush {
    hwnd: HWND,
    state: *const RefCell<App>,
    flush_redraw: bool,
}

struct LayoutScope(bool);

impl LayoutScope {
    fn new() -> Self {
        Self(LAYOUT_IN_PROGRESS.with(|active| active.replace(true)))
    }
}

impl Drop for LayoutScope {
    fn drop(&mut self) {
        LAYOUT_IN_PROGRESS.with(|active| active.set(self.0));
    }
}

impl Drop for DeferredEventFlush {
    fn drop(&mut self) {
        // 普通消息没有延迟事件或待补绘区域时，无需再次查询原生窗口
        if self.state.is_null()
            || (DEFERRED_EVENTS.with_borrow(Vec::is_empty)
                && !(self.flush_redraw && MAIN_REDRAW.with(WindowRedraw::pending)))
        {
            return;
        }
        unsafe {
            if (*self.state).try_borrow_mut().is_err() {
                return;
            }
            let valid = IsWindow(self.hwnd) != 0
                && GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) == self.state as isize;
            let mut notification_post_failed = false;
            DEFERRED_EVENTS.with_borrow_mut(|events| {
                events.retain(|&(hwnd, event, parameter)| {
                    if hwnd != self.hwnd {
                        return true;
                    }
                    if valid && PostMessageW(hwnd, APP_EVENT, event, parameter) == 0 {
                        match event {
                            EVENT_HIDE_FROM_TASKBAR => TASKBAR_HIDE_PENDING.set(false),
                            EVENT_TARGET_ACTIVITY => {
                                WindowEvents::notification_failed(hwnd, TARGET_ACTIVITY_MESSAGE)
                            }
                            EVENT_LAYOUT => {
                                // 失败通知不占住布局队列，保留失效状态供后续真实事件重试
                                LAYOUT_PENDING.with(|pending| pending.set(false));
                                MAIN_REDRAW.with(WindowRedraw::request);
                                notification_post_failed = true;
                            }
                            EVENT_REDRAW => {
                                MAIN_REDRAW.with(WindowRedraw::finish_notification);
                                notification_post_failed = true;
                            }
                            _ => {}
                        }
                    }
                    false
                });
            });
            // 重投队列后再补绘，绘制回调不能重入队列或应用状态借用
            if valid && self.flush_redraw && !notification_post_failed {
                flush_main_redraw(self.hwnd, self.state);
            }
        }
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

unsafe fn read_text(hwnd: HWND) -> String {
    let length = GetWindowTextLengthW(hwnd).max(0) as usize;
    let mut buffer = vec![0u16; length + 1];
    let length = GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32).max(0) as usize;
    String::from_utf16_lossy(&buffer[..length])
}

fn pixel(value: i32, dpi: u32) -> i32 {
    (value * dpi as i32 + 48) / 96
}

unsafe fn main_window_active(hwnd: HWND) -> bool {
    IsWindowVisible(hwnd) != 0 && IsWindowEnabled(hwnd) != 0 && GetForegroundWindow() == hwnd
}

pub(crate) fn mini_horizontal_active() -> bool {
    MINI_HORIZONTAL_ACTIVE.with(Cell::get)
}

fn set_window_mode_flags(mini: bool, horizontal: bool) {
    MINI_MODE.with(|mode| mode.set(mini));
    MINI_HORIZONTAL_ACTIVE.with(|active| active.set(mini && horizontal));
}

fn target_slider_id() -> i32 {
    if MINI_MODE.with(Cell::get) && !mini_horizontal_active() {
        ID_MINI_SLIDER
    } else {
        ID_SLIDER
    }
}

unsafe fn sync_slider_position(slider: HWND, position: u8) {
    if SendMessageW(slider, TBM_GETPOS, 0, 0) != position as isize {
        // 隐藏时也要更新原生手柄矩形，否则重新显示时数值和圆球位置不一致
        SendMessageW(slider, TBM_SETPOS, 1, position as isize);
    }
}

unsafe fn in_transparency_controls(parent: HWND, point: POINT) -> bool {
    let padding = pixel(4, GetDpiForWindow(parent).max(96));
    let self_slider = GetDlgItem(parent, ID_SELF_SLIDER);
    let mut bounds: RECT = zeroed();
    if IsWindowVisible(self_slider) != 0 && GetWindowRect(self_slider, &mut bounds) != 0 {
        let mut origin = POINT {
            x: bounds.left,
            y: bounds.top,
        };
        if ScreenToClient(parent, &mut origin) != 0
            && point.x >= origin.x - padding
            && point.x < origin.x + bounds.right - bounds.left + padding
            && point.y >= origin.y - padding
            && point.y < origin.y + bounds.bottom - bounds.top + padding
        {
            return true;
        }
    }
    if MINI_MODE.with(Cell::get) {
        let slider = GetDlgItem(parent, target_slider_id());
        let mut bounds: RECT = zeroed();
        if IsWindowVisible(slider) == 0 || GetWindowRect(slider, &mut bounds) == 0 {
            return false;
        }
        let mut origin = POINT {
            x: bounds.left,
            y: bounds.top,
        };
        if ScreenToClient(parent, &mut origin) == 0 {
            return false;
        }
        if mini_horizontal_active() {
            return point.x >= origin.x - padding
                && point.x < origin.x + bounds.right - bounds.left + padding;
        }
        return point.y >= origin.y - padding
            && point.y < origin.y + bounds.bottom - bounds.top + padding;
    }
    let value = GetDlgItem(parent, ID_VALUE);
    let restore = GetDlgItem(parent, ID_RESTORE_ALL);
    if value.is_null()
        || restore.is_null()
        || IsWindowVisible(value) == 0
        || IsWindowVisible(restore) == 0
    {
        return false;
    }
    let mut value_rect: RECT = zeroed();
    let mut restore_rect: RECT = zeroed();
    let mut client: RECT = zeroed();
    if GetWindowRect(value, &mut value_rect) == 0
        || GetWindowRect(restore, &mut restore_rect) == 0
        || GetClientRect(parent, &mut client) == 0
    {
        return false;
    }
    let mut top = POINT {
        x: value_rect.left,
        y: value_rect.top,
    };
    let mut bottom = POINT {
        x: restore_rect.right,
        y: restore_rect.bottom,
    };
    if ScreenToClient(parent, &mut top) == 0 || ScreenToClient(parent, &mut bottom) == 0 {
        return false;
    }
    // 以实际控件边界保护整个透明度操作区，留白点击也保留当前选择
    let padding = pixel(4, GetDpiForWindow(parent).max(96));
    point.x >= client.left
        && point.x < client.right
        && point.y >= top.y - padding
        && point.y < bottom.y + padding
}

enum PopupRequest {
    Window {
        window: WindowInfo,
        taskbar_hidden: bool,
        container_mode: Option<HostingMode>,
        container_active: bool,
        topmost: Option<bool>,
        point: POINT,
    },
    Tray {
        point: POINT,
    },
}

unsafe fn post(hwnd: HWND, event: usize, parameter: isize) {
    PostMessageW(hwnd, APP_EVENT, event, parameter);
}

// 窗口显示和任务栏按钮创建可能在同一轮发生，合并尚未处理的请求
unsafe fn queue_main_taskbar_hide(hwnd: HWND) {
    if !TASKBAR_HIDE_PENDING.replace(true)
        && PostMessageW(hwnd, APP_EVENT, EVENT_HIDE_FROM_TASKBAR, 0) == 0
    {
        TASKBAR_HIDE_PENDING.set(false);
    }
}

unsafe fn queue_layout(hwnd: HWND) {
    if !LAYOUT_PENDING.with(|pending| pending.replace(true))
        && PostMessageW(hwnd, APP_EVENT, EVENT_LAYOUT, 0) == 0
    {
        LAYOUT_PENDING.with(|pending| pending.set(false));
    }
}

pub(crate) unsafe fn invalidate_main_layout(hwnd: HWND) {
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<App>;
    if state.is_null() {
        return;
    }
    if let Ok(mut app) = (*state).try_borrow_mut() {
        app.layout_size = None;
        drop(app);
        queue_layout(hwnd);
    } else {
        // 嵌套通知等状态释放后再失效布局，确保原生滑条尺寸变化可以重新对齐
        post(hwnd, EVENT_LAYOUT, 1);
    }
}

unsafe fn layout_for_window_size(hwnd: HWND, state: *const RefCell<App>) {
    if MAIN_REDRAW.with(WindowRedraw::is_resizing) {
        // 父窗原生尺寸提交后再按最新客户区定位控件
        queue_layout(hwnd);
    } else {
        layout_window(hwnd, state);
    }
}

unsafe fn layout_window(hwnd: HWND, state: *const RefCell<App>) {
    if !state.is_null() {
        if let Ok(mut app) = (*state).try_borrow_mut() {
            if app.exiting {
                return;
            }
            app.layout();
            // 即使尺寸缓存命中，窗口表面仍可能因边框变化而失效
            MAIN_REDRAW.with(WindowRedraw::request);
            return;
        }
    }
    queue_layout(hwnd);
}

unsafe fn flush_main_redraw(hwnd: HWND, state: *const RefCell<App>) {
    flush_main_redraw_impl(hwnd, state, false);
}

unsafe fn flush_main_redraw_impl(hwnd: HWND, state: *const RefCell<App>, notified: bool) {
    if hwnd.is_null()
        || state.is_null()
        || LAYOUT_PENDING.with(Cell::get)
        || LAYOUT_IN_PROGRESS.with(Cell::get)
    {
        return;
    }
    let Ok(app) = (*state).try_borrow() else {
        return;
    };
    let exiting = app.exiting;
    drop(app);
    if exiting {
        MAIN_REDRAW.with(WindowRedraw::clear);
        return;
    }
    if IsIconic(hwnd) != 0 || IsWindowVisible(hwnd) == 0 {
        return;
    }
    MAIN_REDRAW.with(|redraw| {
        let repaint = |flags| RedrawWindow(hwnd, null(), null_mut(), flags) != 0;
        let notify = || PostMessageW(hwnd, APP_EVENT, EVENT_REDRAW, 0) != 0;
        let painted = if notified {
            redraw.flush(repaint)
        } else {
            redraw.dispatch(notify, repaint)
        };
        // 同步绘制期间新增的请求留到下一轮，不递归绘制或在失败时忙重试
        if painted && redraw.pending() {
            redraw.queue(notify);
        }
    });
}

unsafe fn set_extended_style(hwnd: HWND, style: isize) -> Result<(), String> {
    SetLastError(0);
    if SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style) == 0 && GetLastError() != 0 {
        return Err(format!(
            "{} {}",
            tr(
                "无法修改 Trans 窗口样式，Windows 错误码",
                "Cannot change the Trans window style; Windows error"
            ),
            GetLastError()
        ));
    }
    Ok(())
}

unsafe fn apply_main_window_corners(hwnd: HWND) {
    crate::window::container_frame::apply_window_corners(hwnd);
}

unsafe fn apply_self_transparency(hwnd: HWND, percent: u8, previous: u8) -> Result<(), String> {
    let original_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    let layered = WS_EX_LAYERED as isize;
    let style = if percent == 0 {
        original_style & !layered
    } else {
        original_style | layered
    };
    if style != original_style {
        set_extended_style(hwnd, style)?;
    }
    if percent != 0 {
        let alpha = ((100 - percent as u32) * 255 + 50) / 100;
        if SetLayeredWindowAttributes(hwnd, 0, alpha as u8, LWA_ALPHA) == 0 {
            let code = GetLastError();
            let rollback = set_extended_style(hwnd, original_style);
            let alpha_restored = original_style & layered == 0
                || SetLayeredWindowAttributes(
                    hwnd,
                    0,
                    (((100 - previous as u32) * 255 + 50) / 100) as u8,
                    LWA_ALPHA,
                ) != 0;
            return Err(format!(
                "{} {code}{}",
                tr(
                    "无法调整 Trans 自身透明度，Windows 错误码",
                    "Cannot adjust Trans transparency; Windows error"
                ),
                if rollback.is_err() || !alpha_restored {
                    tr(
                        "；请重新打开 Trans 恢复界面",
                        "; reopen Trans to restore the interface",
                    )
                } else {
                    ""
                },
            ));
        }
    }
    if style != original_style {
        apply_main_window_corners(hwnd);
    }
    MAIN_REDRAW.with(WindowRedraw::request);
    Ok(())
}

struct Control {
    hwnd: HWND,
    id: i32,
    bounds: Option<[i32; 4]>,
}

struct ControlTooltip {
    hwnd: HWND,
    _text: Vec<u16>,
    active: Cell<Option<bool>>,
}

impl ControlTooltip {
    unsafe fn new(parent: HWND, button: HWND, caption: &str) -> Option<Self> {
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            TOOLTIPS_CLASSW,
            null(),
            WS_POPUP | TTS_NOPREFIX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            parent,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if hwnd.is_null() {
            return None;
        }
        let mut text = wide(caption);
        let tool = TTTOOLINFOW {
            cbSize: size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_IDISHWND | TTF_SUBCLASS,
            hwnd: parent,
            uId: button as usize,
            lpszText: text.as_mut_ptr(),
            ..zeroed()
        };
        if SendMessageW(hwnd, TTM_ADDTOOLW, 0, &tool as *const TTTOOLINFOW as isize) == 0 {
            DestroyWindow(hwnd);
            return None;
        }
        SendMessageW(hwnd, TTM_SETDELAYTIME, TTDT_INITIAL as usize, 500);
        Some(Self {
            hwnd,
            _text: text,
            active: Cell::new(None),
        })
    }

    unsafe fn set_active(&self, active: bool) {
        if self.active.replace(Some(active)) == Some(active) {
            return;
        }
        if !active {
            SendMessageW(self.hwnd, TTM_POP, 0, 0);
        }
        SendMessageW(self.hwnd, TTM_ACTIVATE, active as usize, 0);
    }

    unsafe fn update_caption(&mut self, parent: HWND, button: HWND, caption: &str) {
        let mut text = wide(caption);
        let tool = TTTOOLINFOW {
            cbSize: size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_IDISHWND | TTF_SUBCLASS,
            hwnd: parent,
            uId: button as usize,
            lpszText: text.as_mut_ptr(),
            ..zeroed()
        };
        SendMessageW(self.hwnd, TTM_POP, 0, 0);
        SendMessageW(
            self.hwnd,
            TTM_UPDATETIPTEXTW,
            0,
            &tool as *const TTTOOLINFOW as isize,
        );
        self._text = text;
    }
}

impl Drop for ControlTooltip {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(self.hwnd) != 0 {
                DestroyWindow(self.hwnd);
            }
        }
    }
}

struct App {
    hwnd: HWND,
    controls: Vec<Control>,
    fonts: [HFONT; 7],
    dpi: u32,
    layout_size: Option<(i32, i32, u32)>,
    windows: Option<Vec<WindowInfo>>,
    window_query: String,
    combo_edit: HWND,
    combo_list: HWND,
    changed_windows: Vec<ChangedWindowInfo>,
    changed_list_dirty: bool,
    pending_window_refresh: bool,
    pending_container_sync: bool,
    pending_changed_selection: Option<WindowInfo>,
    pending_changed_activation: Option<WindowInfo>,
    selected: Option<WindowInfo>,
    selected_valid: bool,
    controller: WindowController,
    window_events: Option<WindowEvents>,
    activity_timer_error: bool,
    picking: bool,
    picker_tooltip: Option<ControlTooltip>,
    container_tooltip: Option<ControlTooltip>,
    refresh_tooltip: Option<ControlTooltip>,
    name_tooltip: Option<ControlTooltip>,
    topmost_tooltip: Option<ControlTooltip>,
    mini_tooltip: Option<ControlTooltip>,
    mini_open_tooltip: Option<ControlTooltip>,
    mini_orientation_tooltip: Option<ControlTooltip>,
    path_tooltip: Option<PathTooltip>,
    autostart_width: Option<i32>,
    picker_overlay: Option<PickerOverlay>,
    picker_warning: Option<String>,
    privacy_names: Option<PrivacyNames>,
    privacy_error_reported: bool,
    icons: Option<IconList>,
    last_percent: u8,
    initialization_error: Option<String>,
    pending_error: Option<String>,
    settings: Settings,
    last_main_window: Option<WindowGeometry>,
    last_mini_window: Option<WindowGeometry>,
    last_mini_horizontal_window: Option<WindowGeometry>,
    mini_geometry_vertical: bool,
    mini_mode: bool,
    mini_horizontal: bool,
    mini_detail: Option<(WindowInfo, usize)>,
    pending_mini_selection: Option<(WindowInfo, usize)>,
    pending_mini_activation: Option<(WindowInfo, usize)>,
    mini_list: Option<crate::ui::mini_list::MiniList>,
    settings_page: bool,
    settings_from_mini: bool,
    smoke: bool,
    settings_panel: Option<SettingsPanel>,
    self_transparency: u8,
    startup_warning: Option<String>,
    tray: Option<TrayIcon>,
    taskbar_hide_failed: bool,
    pending_menu: Option<PopupRequest>,
    exiting: bool,
    last_taskbar_error: Option<String>,
}

impl App {
    fn new(smoke: bool, settings: Result<Settings, String>) -> Self {
        let (settings, startup_warning) = match settings {
            Ok(settings) => (settings, None),
            Err(error) => (Settings::default(), Some(error)),
        };
        set_language(settings.language);
        Self {
            hwnd: null_mut(),
            controls: Vec::new(),
            fonts: [null_mut(); 7],
            dpi: 0,
            layout_size: None,
            windows: None,
            window_query: String::new(),
            combo_edit: null_mut(),
            combo_list: null_mut(),
            changed_windows: Vec::new(),
            changed_list_dirty: true,
            pending_window_refresh: false,
            pending_container_sync: false,
            pending_changed_selection: None,
            pending_changed_activation: None,
            selected: None,
            selected_valid: false,
            controller: WindowController::new(),
            window_events: None,
            activity_timer_error: false,
            picking: false,
            picker_tooltip: None,
            container_tooltip: None,
            refresh_tooltip: None,
            name_tooltip: None,
            topmost_tooltip: None,
            mini_tooltip: None,
            mini_open_tooltip: None,
            mini_orientation_tooltip: None,
            path_tooltip: None,
            autostart_width: None,
            picker_overlay: None,
            picker_warning: None,
            privacy_names: None,
            privacy_error_reported: false,
            icons: None,
            last_percent: 0,
            initialization_error: None,
            pending_error: None,
            last_main_window: settings.main_window,
            last_mini_window: settings.mini_window,
            last_mini_horizontal_window: settings.mini_horizontal_window,
            mini_geometry_vertical: settings.mini_vertical_layout,
            mini_mode: settings.mini_mode,
            mini_horizontal: settings.mini_horizontal,
            mini_detail: None,
            pending_mini_selection: None,
            pending_mini_activation: None,
            mini_list: None,
            settings,
            settings_page: false,
            settings_from_mini: false,
            smoke,
            settings_panel: None,
            self_transparency: 0,
            startup_warning,
            tray: None,
            taskbar_hide_failed: false,
            pending_menu: None,
            exiting: false,
            last_taskbar_error: None,
        }
    }

    fn control_index(&self, id: i32) -> Option<usize> {
        self.controls
            .binary_search_by_key(&id, |control| control.id)
            .ok()
    }

    fn control(&self, id: i32) -> HWND {
        self.control_index(id)
            .map_or(null_mut(), |index| self.controls[index].hwnd)
    }

    unsafe fn report_error(&mut self, message: &str) {
        // 窗口操作诊断使用 PID 和 HWND 标识目标，直接保留错误码和原始提示
        if let Some(pending) = &mut self.pending_error {
            pending.push_str("\n\n");
            pending.push_str(message);
        } else {
            self.pending_error = Some(message.to_owned());
            post(self.hwnd, EVENT_SHOW_ERROR, 0);
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            KillTimer(self.hwnd, TIMER_TARGET_ACTIVITY);
            self.window_events = None;
            self.tray = None;
            self.picker_overlay = None;
            self.picker_tooltip = None;
            self.container_tooltip = None;
            self.refresh_tooltip = None;
            self.name_tooltip = None;
            self.topmost_tooltip = None;
            self.mini_tooltip = None;
            self.mini_open_tooltip = None;
            self.mini_orientation_tooltip = None;
            self.path_tooltip = None;
            self.mini_list = None;
            self.settings_panel = None;
            theme::set_window_badges(std::iter::empty());
            PICK_FINISH.set(None);
            if IsWindow(self.control(ID_CHANGED_LIST)) != 0 {
                SendMessageW(
                    self.control(ID_CHANGED_LIST),
                    LVM_SETIMAGELIST,
                    LVSIL_SMALL as usize,
                    0,
                );
            }
            if IsWindow(self.control(ID_MINI_LIST)) != 0 {
                SendMessageW(
                    self.control(ID_MINI_LIST),
                    LVM_SETIMAGELIST,
                    LVSIL_SMALL as usize,
                    0,
                );
            }
            self.icons = None;
            if matches!(RESTORE_BINDING.take(), Some(RestoreBinding::Active(_))) {
                UnregisterHotKey(self.hwnd, HOTKEY_RESTORE);
            }
            for font in self.fonts {
                if !font.is_null() {
                    DeleteObject(font);
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RestoreBinding {
    Active(Hotkey),
    Paused(Hotkey),
}
