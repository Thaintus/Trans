use std::cell::{Cell, RefCell};
use std::fmt::Write;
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

use crate::autostart;
use crate::compact_menu;
use crate::hotkey::Hotkey;
use crate::list_layout::{percent_text, set_list_cell, set_list_percent};
use crate::localization::{set_language, tr, Language};
use crate::path_tooltip::PathTooltip;
use crate::picker_overlay::PickerOverlay;
use crate::presentation::{IconList, PrivacyNames};
use crate::settings::{Settings, WindowGeometry, MAX_SELF_TRANSPARENCY};
use crate::settings_panel::{SettingsPanel, HEADER_HEIGHT, MAX_GENERAL_ROWS, OPTION_PITCH};
use crate::taskbar::TaskbarList;
use crate::tray::{self, TrayIcon};
use crate::ui_theme::{self, ButtonStyle, ACCENT, MUTED, TEXT};
use crate::window_control::{
    self, same_window, ChangedWindowInfo, WindowController, WindowIdentity, WindowInfo,
};
use crate::window_events::WindowEvents;
use crate::window_redraw::{position_affects_surface, WindowRedraw};
use crate::window_search::{display_title, filter_windows};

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
    static MAIN_FRAME: crate::container_frame::ContainerFrame = const { crate::container_frame::ContainerFrame::without_maximize() };
    static MINI_FRAME: crate::container_frame::ContainerFrame = const { crate::container_frame::ContainerFrame::close_only() };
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

fn main_content_edges(client: RECT, dpi: u32) -> (i32, i32) {
    // 统一普通界面各行的可见外缘，按钮窗口另行补偿向内绘制的边框
    let margin = pixel(12, dpi) + pixel(1, dpi);
    (client.left + margin, client.right - margin)
}

fn main_footer_bounds(client: RECT, dpi: u32) -> [(i32, [i32; 4]); 5] {
    // 直接锚定物理客户区，避免先取整逻辑宽高再缩放造成边距跳变
    let (left, right) = main_content_edges(client, dpi);
    let button_inset = pixel(1, dpi);
    let button_side = pixel(32, dpi);
    let button_top = client.bottom - pixel(5, dpi) - button_side;
    let exit_width = pixel(86, dpi);
    let label_width = pixel(22, dpi);
    let label_height = pixel(14, dpi);
    let label_left = right - label_width;
    let slider_width = pixel(SELF_SLIDER_WIDTH, dpi);
    let slider_height = pixel(26, dpi);
    [
        (
            ID_SETTINGS,
            [left - button_inset, button_top, button_side, button_side],
        ),
        (
            ID_MINI_MODE,
            [
                left - button_inset + pixel(38, dpi),
                button_top,
                button_side,
                button_side,
            ],
        ),
        (
            ID_EXIT,
            [
                right + button_inset - exit_width,
                button_top,
                exit_width,
                button_side,
            ],
        ),
        (
            ID_SELF_LABEL,
            [
                label_left,
                client.bottom - pixel(14, dpi) - label_height,
                label_width,
                label_height,
            ],
        ),
        (
            ID_SELF_SLIDER,
            [
                label_left - slider_width,
                client.bottom - pixel(8, dpi) - slider_height,
                slider_width,
                slider_height,
            ],
        ),
    ]
}

const HORIZONTAL_MINI_LIST_SPACE: i32 = 96;

fn mini_action_stage(width: i32, dpi: u32, horizontal: bool) -> u8 {
    let gap = pixel(4, dpi);
    let side = pixel(MINI_ACTION_BUTTON_SIZE, dpi);
    let available = if horizontal {
        width - pixel(PICKER_BUTTON_SIZE, dpi) - pixel(HORIZONTAL_MINI_LIST_SPACE, dpi) - 2 * gap
    } else {
        width
    };
    if available >= 3 * side + pixel(SELF_SLIDER_WIDTH, dpi) + 5 * gap {
        3
    } else if available >= 3 * side + 4 * gap {
        2
    } else if available >= 2 * side + 3 * gap {
        1
    } else {
        0
    }
}

// 列表操作依次为展开、交换、置顶和自身透明度
fn mini_list_action_bounds(client: RECT, dpi: u32, horizontal: bool, stage: u8) -> [[i32; 4]; 4] {
    let width = client.right - client.left;
    let side = pixel(MINI_ACTION_BUTTON_SIZE, dpi);
    let gap = pixel(4, dpi);
    let y = if horizontal {
        client.top + (client.bottom - client.top - side) / 2
    } else {
        client.bottom - gap - side
    };
    let button = |x| [x, y, side, side];
    let step = side + gap;
    if stage == 3 {
        let slider_width = pixel(SELF_SLIDER_WIDTH, dpi);
        let slider_left = client.right - gap - slider_width;
        let pin_left = slider_left - step;
        let expand_left = if horizontal {
            pin_left - 2 * step
        } else {
            client.left + gap
        };
        return [
            button(expand_left),
            button(expand_left + step),
            button(pin_left),
            [slider_left, y, slider_width, side],
        ];
    }
    let group_width = side + i32::from(stage) * step;
    let group_left = if horizontal {
        client.right - gap - group_width
    } else {
        client.left + (width - group_width) / 2
    };
    let pin = group_left + group_width - side;
    [
        if stage >= 2 {
            button(pin - 2 * step)
        } else {
            [0; 4]
        },
        if stage >= 1 {
            button(pin - step)
        } else {
            [0; 4]
        },
        button(pin),
        [0; 4],
    ]
}

fn horizontal_mini_bounds(
    client: RECT,
    dpi: u32,
    show_title: bool,
    detail: bool,
) -> [(i32, [i32; 4]); 10] {
    let gap = pixel(4, dpi);
    let side = pixel(MINI_ACTION_BUTTON_SIZE, dpi);
    let picker = pixel(PICKER_BUTTON_SIZE, dpi);
    let height = client.bottom - client.top;
    let centered = |h| client.top + (height - h) / 2;
    let left = client.left + gap;
    let right = client.right - gap;
    let stage = mini_action_stage(client.right - client.left, dpi, true);
    let [mode, mut orientation, pin, own] = if detail {
        [[0; 4]; 4]
    } else {
        mini_list_action_bounds(client, dpi, true, stage)
    };
    let mut pick = [0; 4];
    let mut list = [0; 4];
    let mut open = [0; 4];
    let mut title = [0; 4];
    let mut slider = [0; 4];
    let mut back = [0; 4];
    if detail {
        open = [left, centered(side), side, side];
        back = [right - side, centered(side), side, side];
        let mut content_left = left + side + gap;
        if stage >= 1 {
            orientation = [content_left, centered(side), side, side];
            content_left += side + gap;
        }
        let content_width = (back[0] - gap - content_left).max(0);
        let title_height = if show_title { pixel(18, dpi) } else { 0 };
        let slider_height = pixel(32, dpi);
        let top = centered(title_height + slider_height);
        if show_title {
            title = [content_left, top, content_width, title_height];
        }
        slider = [
            content_left,
            top + title_height,
            content_width,
            slider_height,
        ];
    } else {
        pick = [left, centered(picker), picker, picker];
        let list_left = left + picker + gap;
        let group_left = match stage {
            0 => pin[0],
            1 => orientation[0],
            _ => mode[0],
        };
        list = [
            list_left,
            client.top + gap,
            (group_left - gap - list_left).max(0),
            (height - 2 * gap).max(0),
        ];
    }
    [
        (ID_PICK, pick),
        (ID_MINI_LIST, list),
        (ID_MINI_MODE, mode),
        (ID_TOPMOST, pin),
        (ID_SELF_SLIDER, own),
        (ID_MINI_OPEN, open),
        (ID_MINI_TITLE, title),
        (ID_SLIDER, slider),
        (ID_MINI_BACK, back),
        (ID_MINI_ORIENTATION, orientation),
    ]
}

unsafe fn main_window_active(hwnd: HWND) -> bool {
    IsWindowVisible(hwnd) != 0 && IsWindowEnabled(hwnd) != 0 && GetForegroundWindow() == hwnd
}

unsafe fn list_header_height(hwnd: HWND, dpi: u32) -> i32 {
    let list = GetDlgItem(hwnd, ID_CHANGED_LIST);
    if !list.is_null() {
        let header = SendMessageW(list, LVM_GETHEADER, 0, 0) as HWND;
        let mut bounds: RECT = zeroed();
        if !header.is_null() && GetWindowRect(header, &mut bounds) != 0 {
            let height = bounds.bottom - bounds.top;
            if height > 0 {
                return height;
            }
        }
    }
    pixel(DEFAULT_HEADER_HEIGHT, dpi)
}

pub(crate) fn mini_horizontal_active() -> bool {
    MINI_HORIZONTAL_ACTIVE.with(Cell::get)
}

fn set_window_mode_flags(mini: bool, horizontal: bool) {
    MINI_MODE.with(|mode| mode.set(mini));
    MINI_HORIZONTAL_ACTIVE.with(|active| active.set(mini && horizontal));
}

unsafe fn default_window_bounds(mini: bool, horizontal: bool, dpi: u32) -> RECT {
    let (width, height) = if !mini {
        (WIDTH, HEIGHT)
    } else if horizontal {
        (MINI_HORIZONTAL_WIDTH, MINI_HORIZONTAL_HEIGHT)
    } else {
        (MINI_WIDTH, MINI_HEIGHT)
    };
    let mut rect = RECT {
        right: pixel(width, dpi),
        bottom: pixel(height, dpi),
        ..zeroed()
    };
    crate::container_frame::expand_client(&mut rect, dpi);
    rect
}

unsafe fn minimum_client_height(hwnd: HWND, dpi: u32) -> i32 {
    if mini_horizontal_active() {
        return pixel(MINI_HORIZONTAL_MIN_HEIGHT, dpi);
    }
    if MINI_MODE.with(Cell::get) {
        return pixel(MINI_MIN_HEIGHT, dpi);
    }
    // 两个页面共用主界面最小尺寸，设置内容在中间区域滚动
    pixel(MIN_MAIN_BODY_HEIGHT, dpi) + list_header_height(hwnd, dpi)
}

fn minimum_client_width(dpi: u32) -> i32 {
    pixel(
        if mini_horizontal_active() {
            MINI_HORIZONTAL_MIN_WIDTH
        } else if MINI_MODE.with(Cell::get) {
            MINI_MIN_WIDTH
        } else {
            MIN_WIDTH
        },
        dpi,
    )
}

fn settings_body_control(id: i32) -> bool {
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

fn control_caption(id: i32) -> Option<&'static str> {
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
        5 => tr("透明度", "Transparency"),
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

unsafe fn set_button_selected(hwnd: HWND, selected: bool) {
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

unsafe fn paint_chrome(hwnd: HWND) {
    let mut paint: PAINTSTRUCT = zeroed();
    let dc = BeginPaint(hwnd, &mut paint);
    if !dc.is_null() && MINI_MODE.get() {
        FillRect(dc, &paint.rcPaint, GetStockObject(WHITE_BRUSH));
    } else if !dc.is_null() {
        let mut rect: RECT = zeroed();
        GetClientRect(hwnd, &mut rect);
        if let Some(buffer) = ui_theme::PaintBuffer::new(dc, paint.rcPaint) {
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

unsafe fn draw_chrome(hwnd: HWND, dc: HDC, rect: &RECT) {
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
    SetDCPenColor(dc, ui_theme::BORDER);
    let footer_line = rect.bottom - pixel(40, dpi);
    let (content_left, content_right) = main_content_edges(*rect, dpi);
    MoveToEx(dc, content_left, footer_line, null_mut());
    LineTo(dc, content_right, footer_line);
    if IsWindowVisible(GetDlgItem(hwnd, ID_SETTINGS_TITLE)) != 0 {
        MoveToEx(dc, content_left, pixel(48, dpi), null_mut());
        LineTo(dc, content_right, pixel(48, dpi));
    } else {
        ui_theme::draw_rounded_surface(
            dc,
            &RECT {
                left: content_left,
                top: pixel(215, dpi),
                right: content_right,
                bottom: rect.bottom - pixel(45, dpi),
            },
            pixel(4, dpi),
            ui_theme::BACKGROUND,
            Some((ui_theme::BORDER, 1)),
        );
    }
    RestoreDC(dc, saved);
}

unsafe fn main_window_geometry(hwnd: HWND) -> Option<WindowGeometry> {
    // 最小化的屏幕坐标不是正常布局，保留此前正常状态的快照
    if IsIconic(hwnd) != 0 || IsZoomed(hwnd) != 0 {
        return None;
    }
    let mut rect: RECT = zeroed();
    if GetWindowRect(hwnd, &mut rect) == 0 {
        return None;
    }
    let geometry = WindowGeometry {
        x: rect.left,
        y: rect.top,
        width: rect.right.checked_sub(rect.left)?,
        height: rect.bottom.checked_sub(rect.top)?,
    };
    geometry.is_valid().then_some(geometry)
}

unsafe fn fit_main_window_geometry(
    geometry: WindowGeometry,
    min_width: i32,
    min_height: i32,
) -> Option<WindowGeometry> {
    if !geometry.is_valid() {
        return None;
    }
    let rect = RECT {
        left: geometry.x,
        top: geometry.y,
        right: geometry.x + geometry.width,
        bottom: geometry.y + geometry.height,
    };
    let monitor = MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST);
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(monitor, &mut info) == 0 {
        return None;
    }
    let work = info.rcWork;
    let work_width = work.right.checked_sub(work.left)?.max(1);
    let work_height = work.bottom.checked_sub(work.top)?.max(1);
    let width = geometry.width.max(min_width).min(work_width);
    let height = geometry.height.max(min_height).min(work_height);
    // 有可操作标题栏时保持原坐标，允许原本就有的少量边缘越界
    let visible_width = width.min(64);
    let visible_caption = height.min(32);
    let caption_reachable = i64::from(geometry.x) + i64::from(width)
        >= i64::from(work.left) + i64::from(visible_width)
        && i64::from(geometry.x) <= i64::from(work.right) - i64::from(visible_width)
        && geometry.y >= work.top
        && i64::from(geometry.y) + i64::from(visible_caption) <= i64::from(work.bottom);
    let (x, y) = if caption_reachable && width == geometry.width && height == geometry.height {
        (geometry.x, geometry.y)
    } else {
        (
            geometry.x.clamp(work.left, work.right - width),
            geometry.y.clamp(work.top, work.bottom - height),
        )
    };
    Some(WindowGeometry {
        x,
        y,
        width,
        height,
    })
}

fn screen_point(value: usize) -> POINT {
    POINT {
        x: value as u16 as i16 as i32,
        y: (value >> 16) as u16 as i16 as i32,
    }
}

unsafe fn main_resize_hit(hwnd: HWND, point: POINT) -> Option<LRESULT> {
    if IsIconic(hwnd) != 0 || IsZoomed(hwnd) != 0 {
        return None;
    }
    let mut bounds: RECT = zeroed();
    if GetWindowRect(hwnd, &mut bounds) == 0
        || point.x < bounds.left
        || point.x >= bounds.right
        || point.y < bounds.top
        || point.y >= bounds.bottom
    {
        return None;
    }
    // 平面细边框保留足够的缩放命中范围，不占用按钮或内容布局
    let edge = pixel(5, GetDpiForWindow(hwnd).max(96));
    let left = point.x < bounds.left + edge;
    let right = point.x >= bounds.right - edge;
    let top = point.y < bounds.top + edge;
    let bottom = point.y >= bounds.bottom - edge;
    let hit = match (left, right, top, bottom) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (true, _, _, _) => HTLEFT,
        (_, true, _, _) => HTRIGHT,
        (_, _, true, _) => HTTOP,
        (_, _, _, true) => HTBOTTOM,
        _ => return None,
    };
    Some(hit as LRESULT)
}

fn geometry_at(position: (i32, i32), bounds: RECT) -> WindowGeometry {
    WindowGeometry {
        x: position.0,
        y: position.1,
        width: bounds.right - bounds.left,
        height: bounds.bottom - bounds.top,
    }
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
        container_mode: bool,
        container_available: bool,
        topmost: Option<bool>,
        point: POINT,
    },
    Tray {
        point: POINT,
    },
}

unsafe fn show_popup(hwnd: HWND, request: &PopupRequest) -> Result<u32, String> {
    let (items, point) = match request {
        PopupRequest::Window {
            point,
            taskbar_hidden,
            container_mode,
            topmost,
            ..
        } => (
            vec![
                if *container_mode {
                    (MENU_DISABLE_CONTAINER, tr("取消容器", "Disable container"))
                } else {
                    (MENU_ENABLE_CONTAINER, tr("启用容器", "Enable container"))
                },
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
        container_available,
        topmost,
        ..
    } = request
    {
        let mut disabled = Vec::new();
        if !*container_available {
            disabled.push(MENU_ENABLE_CONTAINER);
        }
        if topmost.is_none() {
            disabled.extend([MENU_TOPMOST_WINDOW, MENU_CANCEL_TOPMOST]);
        }
        use ui_theme::WindowActionIcon;
        let icons = [
            (MENU_ENABLE_CONTAINER, WindowActionIcon::Container),
            (MENU_DISABLE_CONTAINER, WindowActionIcon::Container),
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

fn minimum_list_columns(width: i32, dpi: u32) -> [i32; 3] {
    let minimums = [pixel(72, dpi), pixel(52, dpi), pixel(54, dpi)];
    let total: i32 = minimums.iter().sum();
    if total <= width {
        minimums
    } else {
        let percent = (width as i64 * minimums[1] as i64 / total as i64) as i32;
        let process = (width as i64 * minimums[2] as i64 / total as i64) as i32;
        [width - percent - process, percent, process]
    }
}

fn proportional_list_columns(width: i32, dpi: u32, weights: [u32; 3]) -> [i32; 3] {
    let total = weights
        .iter()
        .map(|value| *value as i64)
        .sum::<i64>()
        .max(1);
    let percent = (width as i64 * weights[1] as i64 / total) as i32;
    let process = (width as i64 * weights[2] as i64 / total) as i32;
    let mut widths = [width - percent - process, percent, process];
    let minimums = minimum_list_columns(width, dpi);
    for index in 0..3 {
        for donor in 0..3 {
            if index != donor && widths[index] < minimums[index] {
                let amount =
                    (minimums[index] - widths[index]).min((widths[donor] - minimums[donor]).max(0));
                widths[index] += amount;
                widths[donor] -= amount;
            }
        }
    }
    widths
}

unsafe fn queue_list_column_resize(list: HWND, index: usize, width: i32) {
    if index >= 2 || LIST_COLUMNS_SIZING.with(Cell::get) {
        return;
    }
    let previous = LIST_COLUMN_REQUEST.with(|request| request.replace(Some((index, width))));
    if previous.is_none() && PostMessageW(list, LIST_COLUMN_RESIZE, 0, 0) == 0 {
        LIST_COLUMN_REQUEST.with(|request| request.set(None));
    }
}

unsafe fn header_column_resize(lparam: LPARAM) -> Option<(usize, i32)> {
    let header = &*(lparam as *const NMHDR);
    let (index, mask, width) =
        if matches!(header.code, HDN_TRACKA | HDN_ENDTRACKA | HDN_ITEMCHANGINGA) {
            let notice = &*(lparam as *const NMHEADERA);
            let item = notice.pitem.as_ref()?;
            (notice.iItem, item.mask, item.cxy)
        } else {
            let notice = &*(lparam as *const NMHEADERW);
            let item = notice.pitem.as_ref()?;
            (notice.iItem, item.mask, item.cxy)
        };
    (index >= 0 && mask & HDI_WIDTH != 0).then_some((index as usize, width))
}

unsafe fn resize_list_column(list: HWND, index: usize, requested: i32) {
    fit_list_columns(list);
    let mut widths = [0; 3];
    for (index, width) in widths.iter_mut().enumerate() {
        *width = SendMessageW(list, LVM_GETCOLUMNWIDTH, index, 0) as i32;
    }
    let total: i32 = widths.iter().sum();
    if index >= 2 || total <= 0 {
        return;
    }
    let minimums = minimum_list_columns(total, GetDpiForWindow(list).max(96));
    let pair_width = widths[index] + widths[index + 1];
    if pair_width < minimums[index] + minimums[index + 1] {
        return;
    }
    widths[index] = requested.clamp(minimums[index], pair_width - minimums[index + 1]);
    widths[index + 1] = pair_width - widths[index];
    LIST_COLUMN_WEIGHTS.with(|weights| weights.set(widths.map(|width| width as u32)));
    fit_list_columns(list);
}

unsafe fn fit_list_columns(list: HWND) {
    let header = SendMessageW(list, LVM_GETHEADER, 0, 0) as HWND;
    if header.is_null() || SendMessageW(header, HDM_GETITEMCOUNT, 0, 0) != 3 {
        return;
    }
    let dpi = GetDpiForWindow(list).max(96);
    let weights = LIST_COLUMN_WEIGHTS.with(Cell::get);
    LIST_COLUMNS_SIZING.with(|sizing| {
        crate::list_layout::fit_columns(list, sizing, |capacity| {
            proportional_list_columns(capacity, dpi, weights)
        })
    });
}

// 隐藏控件前取消它持有的鼠标捕获，避免离开页面后仍接收拖动或松开消息
unsafe fn set_control_visible(hwnd: HWND, visible: bool) {
    let shown = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_VISIBLE != 0;
    if shown != visible {
        if !visible && GetCapture() == hwnd {
            ReleaseCapture();
        }
        ShowWindow(hwnd, if visible { SW_SHOW } else { SW_HIDE });
    }
}

unsafe fn set_text(hwnd: HWND, value: &str) {
    SetWindowTextW(hwnd, wide(value).as_ptr());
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

unsafe fn position_controls(positions: &[(HWND, [i32; 4])]) -> bool {
    if positions.is_empty() {
        return true;
    }
    // 各父窗口批次完成前禁止中间重绘，统一由主窗同步刷新整棵控件树
    let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW;
    let mut batch = BeginDeferWindowPos(positions.len() as i32);
    if !batch.is_null() {
        for &(hwnd, [x, y, width, height]) in positions {
            batch = DeferWindowPos(batch, hwnd, null_mut(), x, y, width, height, flags);
            if batch.is_null() {
                break;
            }
        }
        if !batch.is_null() && EndDeferWindowPos(batch) != 0 {
            return true;
        }
    }
    // 逐个补齐失败批次，已露出区域也由布局结束后的整窗刷新修复
    let mut complete = true;
    for &(hwnd, [x, y, width, height]) in positions {
        complete &= SetWindowPos(hwnd, null_mut(), x, y, width, height, flags) != 0;
    }
    complete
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
    crate::container_frame::apply_window_corners(hwnd);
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
        let _graphics_session = ui_theme::GdiPlusSession::new();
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
            crate::container_frame::expand_client(&mut minimum, dpi);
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
            ui_theme::update_button_focus_cues(hwnd, &message);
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
    fonts: Vec<HFONT>,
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
    mini_list: Option<crate::mini_list::MiniList>,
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
            fonts: Vec::new(),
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

    fn control(&self, id: i32) -> HWND {
        self.controls
            .iter()
            .find(|item| item.id == id)
            .map_or(null_mut(), |item| item.hwnd)
    }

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
        self.controls.push(Control {
            hwnd,
            id,
            bounds: None,
        });
        if settings_body_control(id) && !self.settings_panel.as_ref().unwrap().install_child(hwnd) {
            return Err(tr(
                "无法初始化设置滚动交互",
                "Cannot initialize settings scrolling",
            )
            .into());
        }
        if class == "BUTTON" {
            match (style & BS_TYPEMASK as u32) as i32 {
                BS_OWNERDRAW if !ui_theme::install_button_hover(hwnd) => {
                    return Err(
                        tr("无法初始化按钮样式", "Cannot initialize the button style").into(),
                    );
                }
                BS_AUTOCHECKBOX if !ui_theme::install_checkbox_theme(hwnd) => {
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
            && !ui_theme::install_trackbar_theme(hwnd, id == ID_SELF_SLIDER)
        {
            return Err(tr(
                "无法初始化透明度滑块",
                "Cannot initialize the transparency slider",
            )
            .into());
        }
        Ok(())
    }

    unsafe fn initialize(&mut self, hwnd: HWND) -> Result<(), String> {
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
        crate::window_topmost::configure(hwnd, APP_EVENT, EVENT_TOPMOST_COMPLETED);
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
        self.mini_list = Some(crate::mini_list::MiniList::new(self.control(ID_MINI_LIST))?);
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
        if !ui_theme::install_dropdown_theme(self.control(ID_LANGUAGE)) {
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
        if !ui_theme::install_hotkey_theme(self.control(ID_HOTKEY_INPUT)) {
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
            if !ui_theme::install_input_theme(input) {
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
        if !ui_theme::install_combo_theme(self.control(ID_WINDOWS), self.combo_edit) {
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
        if !crate::list_scrollbar::install(list) {
            return Err(tr(
                "无法初始化窗口列表滚动条样式",
                "Cannot initialize the window list scrollbar style",
            )
            .into());
        }
        SendMessageW(list, LVM_SETBKCOLOR, 0, ui_theme::SURFACE as isize);
        SendMessageW(list, LVM_SETTEXTBKCOLOR, 0, ui_theme::SURFACE as isize);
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
        SendMessageW(self.control(ID_SELF_SLIDER), TBM_SETRANGEMIN, 0, 0);
        SendMessageW(
            self.control(ID_SELF_SLIDER),
            TBM_SETRANGEMAX,
            1,
            MAX_SELF_TRANSPARENCY as isize,
        );
        SendMessageW(self.control(ID_SELF_SLIDER), TBM_SETPAGESIZE, 0, 5);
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

    unsafe fn layout(&mut self) {
        if self.controls.is_empty() || self.settings_panel.is_none() || IsIconic(self.hwnd) != 0 {
            return;
        }
        let dpi = GetDpiForWindow(self.hwnd).max(96);
        let mut rect: RECT = zeroed();
        if GetClientRect(self.hwnd, &mut rect) == 0 || rect.right <= 0 || rect.bottom <= 0 {
            return;
        }
        let size = (rect.right, rect.bottom, dpi);
        if self.layout_size == Some(size) {
            return;
        }
        self.hide_path_tooltip();
        let _layout_scope = LayoutScope::new();
        let dpi_changed = dpi != self.dpi;
        if dpi_changed {
            self.dpi = dpi;
            let mut fonts = Vec::new();
            for (height, weight, face) in [
                (12, FW_NORMAL, "Microsoft YaHei UI"),
                (20, FW_SEMIBOLD, "Microsoft YaHei UI"),
                (16, FW_NORMAL, "Segoe UI Symbol"),
                (9, FW_NORMAL, "Microsoft YaHei UI"),
                (11, FW_SEMIBOLD, "Microsoft YaHei UI"),
                (11, FW_NORMAL, "Microsoft YaHei UI"),
                (13, FW_SEMIBOLD, "Microsoft YaHei UI"),
            ] {
                fonts.push(CreateFontW(
                    -pixel(height, dpi),
                    0,
                    0,
                    0,
                    weight as i32,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    OUT_TT_ONLY_PRECIS as u32,
                    0,
                    CLEARTYPE_QUALITY as u32,
                    (DEFAULT_PITCH | FF_DONTCARE) as u32,
                    wide(face).as_ptr(),
                ));
            }
            for item in &self.controls {
                let font = match item.id {
                    ID_VALUE | ID_TARGET | ID_SETTINGS_TITLE => fonts[1],
                    ID_SETTINGS => fonts[2],
                    ID_SELF_LABEL => fonts[3],
                    ID_MINI_LIST => fonts[5],
                    5 | ID_CHANGED_TITLE | ID_MINI_TITLE => fonts[4],
                    ID_BASIC_TITLE | ID_HOTKEY_TITLE | ID_PRESETS_TITLE | ID_VERSION_TITLE => {
                        fonts[6]
                    }
                    _ => fonts[0],
                };
                let font = if font.is_null() {
                    GetStockObject(DEFAULT_GUI_FONT) as HFONT
                } else {
                    font
                };
                SendMessageW(item.hwnd, WM_SETFONT, font as usize, 0);
            }
            let tooltip_font = if fonts[0].is_null() {
                GetStockObject(DEFAULT_GUI_FONT) as HFONT
            } else {
                fonts[0]
            };
            for tooltip in [
                self.picker_tooltip.as_ref(),
                self.refresh_tooltip.as_ref(),
                self.name_tooltip.as_ref(),
                self.topmost_tooltip.as_ref(),
                self.mini_tooltip.as_ref(),
                self.mini_open_tooltip.as_ref(),
                self.mini_orientation_tooltip.as_ref(),
            ]
            .into_iter()
            .flatten()
            {
                SendMessageW(tooltip.hwnd, WM_SETFONT, tooltip_font as usize, 0);
            }
            self.autostart_width = None;
            let header = SendMessageW(self.control(ID_CHANGED_LIST), LVM_GETHEADER, 0, 0) as HWND;
            if !header.is_null() {
                let font = if fonts[4].is_null() {
                    GetStockObject(DEFAULT_GUI_FONT)
                } else {
                    fonts[4]
                };
                SendMessageW(header, WM_SETFONT, font as usize, 0);
            }
            for font in self.fonts.drain(..) {
                if !font.is_null() {
                    DeleteObject(font);
                }
            }
            self.fonts = fonts;
            self.changed_list_dirty = true;
            SendMessageW(
                self.control(ID_SLIDER),
                TBM_SETTHUMBLENGTH,
                pixel(32, dpi) as usize,
                0,
            );
            SendMessageW(
                self.control(ID_MINI_SLIDER),
                TBM_SETTHUMBLENGTH,
                pixel(32, dpi) as usize,
                0,
            );
            ui_theme::update_combo_metrics(self.control(ID_WINDOWS), dpi);
            ui_theme::update_combo_metrics(self.control(ID_LANGUAGE), dpi);
        }
        let value_font = self.fonts[if self.mini_mode { 0 } else { 1 }];
        let value_font = if value_font.is_null() {
            GetStockObject(DEFAULT_GUI_FONT)
        } else {
            value_font
        };
        let value = self.control(ID_VALUE);
        if SendMessageW(value, WM_GETFONT, 0, 0) as HFONT != value_font {
            SendMessageW(value, WM_SETFONT, value_font as usize, 0);
        }
        let value_style = GetWindowLongPtrW(value, GWL_STYLE);
        let aligned_style = (value_style & !((SS_CENTER | SS_RIGHT) as isize))
            | if self.mini_mode {
                SS_CENTER as isize
            } else {
                SS_RIGHT as isize
            };
        if value_style != aligned_style {
            SetWindowLongPtrW(value, GWL_STYLE, aligned_style);
        }
        let positioned = if self.mini_mode {
            self.layout_mini(rect, dpi)
        } else if self.settings_page {
            self.layout_settings(rect, dpi)
        } else {
            self.layout_main(rect, dpi)
        };
        if positioned {
            self.layout_size = Some(size);
        } else {
            // 失败的批次可能已移动部分控件，下一次布局重新应用全部尺寸
            self.layout_size = None;
            for control in &mut self.controls {
                control.bounds = None;
            }
        }
        if dpi_changed {
            self.refresh_changed_list(false);
        }
        MAIN_REDRAW.with(WindowRedraw::request);
    }

    // 每批控件属于同一父窗口，缓存请求尺寸以兼容原生下拉框的展开高度
    unsafe fn position_changed_controls(
        &mut self,
        bounds: impl IntoIterator<Item = (i32, [i32; 4])>,
    ) -> bool {
        let positions: Vec<_> = bounds
            .into_iter()
            .filter_map(|(id, bounds)| {
                let control = self.controls.iter().find(|control| control.id == id)?;
                (control.bounds != Some(bounds)).then_some((control.hwnd, bounds))
            })
            .collect();
        if !position_controls(&positions) {
            return false;
        }
        for (hwnd, bounds) in positions {
            if let Some(control) = self
                .controls
                .iter_mut()
                .find(|control| control.hwnd == hwnd)
            {
                let previous = control.bounds.replace(bounds);
                if (control.id == ID_HOTKEY_INPUT
                    || (ID_PRESET_INPUT..ID_PRESET_INPUT + 5).contains(&control.id))
                    && previous.is_none_or(|old| old[2..] != bounds[2..])
                {
                    ui_theme::update_input_metrics(hwnd);
                }
            }
        }
        true
    }

    unsafe fn layout_main(&mut self, rect: RECT, dpi: u32) -> bool {
        let (content_left, content_right) = main_content_edges(rect, dpi);
        let content_width = content_right - content_left;
        let button_inset = pixel(1, dpi);
        let button_left = content_left - button_inset;
        let button_right = content_right + button_inset;
        let picker_width = pixel(PICKER_BUTTON_SIZE, dpi);
        let refresh_width = pixel(32, dpi);
        let refresh_left = button_right - refresh_width;
        let search_left = button_left + picker_width + pixel(8, dpi);
        let search_right = refresh_left - pixel(8, dpi);
        // 仅高度变化时，搜索框宽度和水平滑条的端点都不变
        let width_changed = self
            .layout_size
            .is_none_or(|(width, _, scale)| width != rect.right || scale != dpi);
        if width_changed {
            SendMessageW(
                self.control(ID_WINDOWS),
                CB_SETDROPPEDWIDTH,
                (search_right - search_left) as usize,
                0,
            );
        }
        // 名称显隐和置顶均使用相同尺寸的图标按钮
        let topmost_width = pixel(24, dpi);
        let name_toggle_width = pixel(24, dpi);
        let topmost_left = button_right - topmost_width;
        let name_toggle_left = topmost_left - name_toggle_width - pixel(6, dpi);
        let value_width = pixel(68, dpi);
        let value_left = content_right - value_width;
        let list_top = pixel(215, dpi) + 1;
        let list_bottom = rect.bottom - pixel(45, dpi) - 1;
        let header_only = rect.bottom <= minimum_client_height(self.hwnd, dpi);
        let mut root_bounds = vec![
            (
                ID_PICK,
                [button_left, pixel(8, dpi), picker_width, picker_width],
            ),
            (
                ID_WINDOWS,
                [
                    search_left,
                    pixel(8, dpi),
                    search_right - search_left,
                    pixel(280, dpi),
                ],
            ),
            (
                ID_REFRESH,
                [refresh_left, pixel(8, dpi), refresh_width, pixel(32, dpi)],
            ),
            (
                ID_TARGET,
                [
                    content_left,
                    pixel(42, dpi),
                    name_toggle_left - pixel(8, dpi) - content_left,
                    pixel(32, dpi),
                ],
            ),
            (
                ID_SHOW_WINDOW_NAME,
                [
                    name_toggle_left,
                    pixel(46, dpi),
                    name_toggle_width,
                    pixel(24, dpi),
                ],
            ),
            (
                ID_TOPMOST,
                [topmost_left, pixel(46, dpi), topmost_width, pixel(24, dpi)],
            ),
            (
                5,
                [
                    content_left,
                    pixel(80, dpi),
                    value_left - pixel(8, dpi) - content_left,
                    pixel(18, dpi),
                ],
            ),
            (
                ID_VALUE,
                [value_left, pixel(72, dpi), value_width, pixel(28, dpi)],
            ),
            (
                ID_SLIDER,
                [content_left, pixel(100, dpi), content_width, pixel(32, dpi)],
            ),
            (
                ID_CHANGED_TITLE,
                [content_left, pixel(196, dpi), content_width, pixel(18, dpi)],
            ),
            (
                ID_CHANGED_LIST,
                [
                    content_left + 1,
                    list_top,
                    content_width - 2,
                    if header_only {
                        list_header_height(self.hwnd, dpi)
                    } else {
                        (list_bottom - list_top).max(0)
                    },
                ],
            ),
        ];
        // 按可见边缘和等分端点分配按钮组宽度，处理除法余数并精确贴合右边界
        let button_gap = pixel(8, dpi);
        for (first_id, count, top, height) in [(ID_PRESET, 5, 136, 24), (ID_RESTORE, 2, 166, 26)] {
            let available = content_width - button_gap * (count - 1);
            for index in 0..count {
                let left = content_left + index * button_gap + available * index / count;
                let right = content_left + index * button_gap + available * (index + 1) / count;
                root_bounds.push((
                    first_id + index,
                    [
                        left - button_inset,
                        pixel(top, dpi),
                        right - left + 2 * button_inset,
                        pixel(height, dpi),
                    ],
                ));
            }
        }
        let positioned = self.position_changed_controls(
            root_bounds.into_iter().chain(main_footer_bounds(rect, dpi)),
        );
        let aligned = positioned
            && (!width_changed
                || ui_theme::align_horizontal_trackbar(
                    self.control(ID_SLIDER),
                    content_left,
                    content_right,
                ));
        fit_list_columns(self.control(ID_CHANGED_LIST));
        aligned
    }

    unsafe fn layout_settings(&mut self, rect: RECT, dpi: u32) -> bool {
        let (content_left, content_right) = main_content_edges(rect, dpi);
        let refresh_width = pixel(32, dpi);
        let refresh_left = content_right + pixel(1, dpi) - refresh_width;
        let header = [
            (
                ID_SETTINGS_TITLE,
                [
                    content_left,
                    pixel(8, dpi),
                    refresh_left - pixel(8, dpi) - content_left,
                    pixel(32, dpi),
                ],
            ),
            (
                ID_SETTINGS_BACK,
                [refresh_left, pixel(8, dpi), refresh_width, pixel(32, dpi)],
            ),
        ];
        let root_positioned =
            self.position_changed_controls(header.into_iter().chain(main_footer_bounds(rect, dpi)));
        let width = (rect.right * 96 / dpi as i32).max(MIN_WIDTH);
        let height = (rect.bottom * 96 / dpi as i32).max(MIN_MAIN_BODY_HEIGHT);
        let panel = self.settings_panel.as_ref().unwrap();
        // 用同一组可见选项计算面板高度和控件位置，收起子选项时不留空行
        let general_options = GENERAL_OPTIONS
            .into_iter()
            .filter(|&id| id != ID_HIDE_FROM_TASKBAR || self.settings.close_to_tray);
        let panel_positioned = panel.set_bounds(
            [
                pixel(12, dpi),
                pixel(52, dpi),
                pixel(width - 24, dpi),
                pixel(height - 96, dpi),
            ],
            dpi,
            general_options.clone().count(),
        );
        let body_width = panel.client_width() * 96 / dpi as i32;
        let scroll_offset = panel.scroll_offset();
        let english = self.settings.language == Language::English;
        let about_value_left = if english { 66 } else { 48 };
        let [general, shortcut, presets, about] = panel.sections();
        let inner_width = body_width - 24;
        let field_left = if english { 84 } else { 76 };
        let label_width = field_left - 18;
        let enabled_width = if english { 88 } else { 64 };
        let save_width = 52;
        let save_left = body_width - 12 - save_width;
        // 统一设置页右侧操作的可见边缘，给快捷键输入框保留英文组合键所需宽度
        let settings_action_right =
            pixel(save_left, dpi) + pixel(save_width, dpi) - pixel(1, dpi) - 1;
        let mut positions = vec![
            (
                ID_BASIC_TITLE,
                12,
                general.header,
                inner_width,
                HEADER_HEIGHT,
            ),
            (ID_LANGUAGE_LABEL, 12, general.top + 10, label_width, 32),
            (
                ID_LANGUAGE,
                field_left,
                general.top + 10,
                body_width - field_left - 12,
                120,
            ),
            (
                ID_HOTKEY_TITLE,
                12,
                shortcut.header,
                inner_width - enabled_width - 8,
                HEADER_HEIGHT,
            ),
            (
                ID_HOTKEY_ENABLED,
                body_width - 12 - enabled_width,
                shortcut.header,
                enabled_width,
                HEADER_HEIGHT,
            ),
            (ID_HOTKEY_LABEL, 12, shortcut.top + 12, label_width, 32),
            (
                ID_HOTKEY_INPUT,
                field_left,
                shortcut.top + 12,
                save_left - 8 - field_left,
                32,
            ),
            (ID_HOTKEY_SAVE, save_left, shortcut.top + 12, save_width, 32),
            (
                ID_PRESETS_TITLE,
                12,
                presets.header,
                inner_width - save_width - 8,
                HEADER_HEIGHT,
            ),
            (
                ID_PRESETS_SAVE,
                save_left,
                presets.header,
                save_width,
                HEADER_HEIGHT,
            ),
            (
                ID_VERSION_TITLE,
                12,
                about.header,
                inner_width,
                HEADER_HEIGHT,
            ),
            (
                ID_VERSION_LABEL,
                12,
                about.top + 10,
                about_value_left - 16,
                20,
            ),
            (
                ID_VERSION,
                about_value_left,
                about.top + 10,
                body_width - about_value_left - 12,
                20,
            ),
            (
                ID_PROJECT_LABEL,
                12,
                about.top + 36,
                about_value_left - 16,
                20,
            ),
            (
                ID_PROJECT_LINK,
                about_value_left,
                about.top + 36,
                body_width - about_value_left - 12,
                20,
            ),
        ];
        // Tab 顺序与行顺序使用同一份配置，提示按钮有独立的点击区域
        let row_height = 26;
        let info_gap = pixel(2, dpi);
        let max_width = pixel(inner_width, dpi) - pixel(row_height, dpi) - info_gap;
        if self.autostart_width.is_none() {
            self.autostart_width = ui_theme::checkbox_width(self.control(ID_AUTOSTART), dpi);
        }
        let autostart_width = self.autostart_width.unwrap_or(max_width).min(max_width);
        for (index, id) in general_options.enumerate() {
            let top = general.top + 55 + index as i32 * OPTION_PITCH;
            positions.push((id, 12, top, inner_width, row_height));
            if id == ID_AUTOSTART {
                positions.push((ID_AUTOSTART_INFO, 12, top, row_height, row_height));
            }
        }
        for index in 0..5 {
            let input_left = 12 + index * (inner_width + 8) / 5;
            let input_right = 12 + (index + 1) * (inner_width + 8) / 5 - 8;
            let width = input_right - input_left;
            positions.push((
                ID_PRESET_LABEL + index,
                input_left,
                presets.top + 8,
                width,
                18,
            ));
            positions.push((
                ID_PRESET_INPUT + index,
                input_left,
                presets.top + 30,
                width,
                32,
            ));
        }
        let body_bounds = positions.into_iter().map(|(id, x, y, width, height)| {
            let mut bounds = [
                pixel(x, dpi),
                pixel(y, dpi) - scroll_offset,
                pixel(width, dpi),
                pixel(height, dpi),
            ];
            debug_assert!(settings_body_control(id));
            match id {
                ID_HOTKEY_ENABLED => bounds[0] = settings_action_right - bounds[2],
                ID_AUTOSTART => bounds[2] = autostart_width,
                ID_AUTOSTART_INFO => bounds[0] += autostart_width + info_gap,
                _ => {}
            }
            (id, bounds)
        });
        let body_positioned = self.position_changed_controls(body_bounds);
        if body_positioned {
            self.settings_panel
                .as_ref()
                .unwrap()
                .commit_layout(scroll_offset);
        }
        root_positioned && panel_positioned && body_positioned
    }

    unsafe fn mini_detail_title_visible(&self) -> bool {
        if !self.mini_mode || self.mini_detail.is_none() {
            return false;
        }
        let mut bounds: RECT = zeroed();
        let dpi = GetDpiForWindow(self.hwnd).max(96);
        let min_height = if mini_horizontal_active() {
            64
        } else {
            MINI_DETAIL_TITLE_MIN_HEIGHT
        };
        GetClientRect(self.hwnd, &mut bounds) != 0
            && bounds.bottom - bounds.top >= pixel(min_height, dpi)
            && bounds.right - bounds.left >= pixel(MINI_DETAIL_TITLE_MIN_WIDTH, dpi)
    }

    unsafe fn current_mini_action_stage(&self) -> u8 {
        let mut bounds: RECT = zeroed();
        if GetClientRect(self.hwnd, &mut bounds) == 0 {
            return 0;
        }
        mini_action_stage(
            bounds.right - bounds.left,
            GetDpiForWindow(self.hwnd).max(96),
            self.mini_horizontal,
        )
    }

    unsafe fn mini_mode_button_visible(&self) -> bool {
        !self.settings_page
            && (!self.mini_mode
                || (self.mini_detail.is_none() && self.current_mini_action_stage() >= 2))
    }

    unsafe fn update_mini_action_visibility(&self) {
        if !self.mini_mode {
            return;
        }
        let stage = self.current_mini_action_stage();
        let detail = self.mini_detail.is_some();
        let mut restore_focus = false;
        for (id, visible) in [
            (ID_MINI_MODE, stage >= 2 && !detail),
            (ID_MINI_ORIENTATION, stage >= 1),
            (ID_MINI_BACK, detail),
            (ID_TOPMOST, !detail),
        ] {
            let control = self.control(id);
            restore_focus |= !visible && GetFocus() == control;
            set_control_visible(control, visible);
        }
        if let Some(tooltip) = &self.mini_tooltip {
            tooltip.set_active(stage >= 2 && !detail && !self.picking);
        }
        if let Some(tooltip) = &self.mini_orientation_tooltip {
            tooltip.set_active(stage >= 1 && !self.picking);
        }
        if restore_focus && main_window_active(self.hwnd) {
            SetFocus(self.control(if detail { ID_MINI_BACK } else { ID_TOPMOST }));
        }
    }

    unsafe fn self_slider_visible(&self) -> bool {
        if self.settings_page {
            return false;
        }
        if !self.mini_mode {
            return true;
        }
        self.mini_detail.is_none() && self.current_mini_action_stage() >= 3
    }

    unsafe fn update_self_slider_visibility(&self) {
        let visible = self.self_slider_visible();
        let slider = self.control(ID_SELF_SLIDER);
        let focused = GetFocus() == slider;
        if !visible && GetCapture() == slider {
            let percent =
                SendMessageW(slider, TBM_GETPOS, 0, 0).clamp(0, MAX_SELF_TRANSPARENCY as isize);
            ReleaseCapture();
            post(self.hwnd, EVENT_SELF_SLIDER, percent | 0x100);
        }
        set_control_visible(slider, visible);
        if !visible
            && focused
            && self.mini_mode
            && !self.settings_page
            && main_window_active(self.hwnd)
        {
            SetFocus(self.control(self.mini_focus_control()));
        }
    }

    fn vertical_mini_bounds(
        rect: RECT,
        dpi: u32,
        show_title: bool,
        detail: bool,
    ) -> [(i32, [i32; 4]); 10] {
        let width = rect.right - rect.left;
        let gap = pixel(4, dpi);
        let side = pixel(MINI_ACTION_BUTTON_SIZE, dpi);
        let centered = |w| rect.left + (width - w) / 2;
        let top = rect.top + gap;
        let stage = mini_action_stage(width, dpi, false);
        let footer_top = rect.bottom - gap - side;
        let [mode, mut orientation, pin, own] = if detail {
            [[0; 4]; 4]
        } else {
            mini_list_action_bounds(rect, dpi, false, stage)
        };
        let mut pick = [0; 4];
        let mut list = [0; 4];
        let mut open = [0; 4];
        let mut title = [0; 4];
        let mut slider = [0; 4];
        let mut back = [0; 4];
        if detail {
            let open_left = if stage == 0 {
                centered(side)
            } else {
                centered(2 * side + gap)
            };
            open = [open_left, top, side, side];
            if stage >= 1 {
                orientation = [open_left + side + gap, top, side, side];
            }
            let mut slider_top = top + side;
            if show_title {
                title = [
                    rect.left + gap,
                    slider_top + gap,
                    width - 2 * gap,
                    pixel(18, dpi),
                ];
                slider_top = title[1] + title[3];
            }
            let slider_width = pixel(32, dpi);
            slider = [
                centered(slider_width),
                slider_top,
                slider_width,
                (footer_top - slider_top).max(0),
            ];
            back = [centered(side), footer_top, side, side];
        } else {
            let picker = pixel(PICKER_BUTTON_SIZE, dpi);
            pick = [centered(picker), top, picker, picker];
            let list_top = top + picker + gap;
            list = [
                rect.left + gap,
                list_top,
                (width - 2 * gap).max(0),
                (footer_top - gap - list_top).max(0),
            ];
        }
        [
            (ID_PICK, pick),
            (ID_MINI_LIST, list),
            (ID_MINI_MODE, mode),
            (ID_TOPMOST, pin),
            (ID_SELF_SLIDER, own),
            (ID_MINI_OPEN, open),
            (ID_MINI_TITLE, title),
            (ID_MINI_SLIDER, slider),
            (ID_MINI_BACK, back),
            (ID_MINI_ORIENTATION, orientation),
        ]
    }

    unsafe fn layout_mini(&mut self, rect: RECT, dpi: u32) -> bool {
        let show_title = self.mini_detail_title_visible();
        set_control_visible(self.control(ID_MINI_TITLE), show_title);
        self.update_mini_action_visibility();
        self.update_self_slider_visibility();
        let bounds = if mini_horizontal_active() {
            horizontal_mini_bounds(rect, dpi, show_title, self.mini_detail.is_some())
        } else {
            Self::vertical_mini_bounds(rect, dpi, show_title, self.mini_detail.is_some())
        };
        let positioned = self.position_changed_controls(bounds);
        if let Some(list) = &self.mini_list {
            list.fit_columns();
        }
        positioned
    }

    unsafe fn set_mini_mode(&mut self, mini: bool) -> bool {
        self.switch_window_layout(mini, self.mini_horizontal)
    }

    unsafe fn resize_for_layout(&mut self, mini: bool, horizontal: bool) -> bool {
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
            crate::container_frame::expand_client(&mut minimum, target_dpi);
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

    unsafe fn switch_window_layout(&mut self, mini: bool, horizontal: bool) -> bool {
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
        SetFocus(self.control(
            if previous_mini && mini && self.current_mini_action_stage() >= 1 {
                ID_MINI_ORIENTATION
            } else if mini && (from_settings || self.mini_detail.is_some()) {
                self.mini_focus_control()
            } else if self.mini_mode_button_visible() {
                ID_MINI_MODE
            } else {
                ID_TOPMOST
            },
        ));
        if let Err(error) = self.save_current_settings() {
            self.report_error(&error);
        }
        true
    }

    fn mini_orientation_caption(&self) -> &'static str {
        if self.mini_horizontal {
            tr("切换为竖版", "Switch to vertical layout")
        } else {
            tr("切换为横版", "Switch to horizontal layout")
        }
    }

    unsafe fn sync_mini_button(&mut self) {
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

    fn mini_focus_control(&self) -> i32 {
        if self.mini_detail.is_some() {
            target_slider_id()
        } else if self.changed_windows.is_empty() {
            ID_PICK
        } else {
            ID_MINI_LIST
        }
    }

    unsafe fn list_entry(&mut self, index: usize) -> crate::mini_list::Entry {
        let title = self.display_name(index);
        let row = &self.changed_windows[index];
        let image = self.icons.as_mut().map_or(I_IMAGENONE, |icons| {
            icons.icon_index(&row.window, row.token)
        });
        crate::mini_list::Entry {
            identity: row.window.identity(),
            token: row.token,
            title,
            transparency: row.transparency,
            image,
        }
    }

    unsafe fn sync_mini_list(&mut self) {
        let entries = (0..self.changed_windows.len())
            .map(|index| self.list_entry(index))
            .collect();
        self.apply_mini_entries(entries);
    }

    unsafe fn apply_mini_entries(&mut self, entries: Vec<crate::mini_list::Entry>) {
        if let Some(list) = &mut self.mini_list {
            if let Err(error) = list.sync(entries) {
                self.report_error(&error);
            }
        }
    }

    // 控制器按令牌排序，拖动滑条时可直接定位并再次核对窗口身份
    fn changed_index(&self, window: &WindowInfo, token: usize) -> Option<usize> {
        self.changed_windows
            .binary_search_by_key(&token, |row| row.token)
            .ok()
            .filter(|&index| same_window(&self.changed_windows[index].window, window))
    }

    fn mini_detail_index(&self) -> Option<usize> {
        let (window, token) = self.mini_detail.as_ref()?;
        if !self.selected_valid || !same_window(self.selected.as_ref()?, window) {
            return None;
        }
        self.changed_index(window, *token)
    }

    unsafe fn update_mini_view(&mut self) {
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

    unsafe fn show_mini_list(&mut self) {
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

    unsafe fn show_mini_detail(&mut self, window: &WindowInfo, token: usize) {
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

    fn mini_row(&self, index: usize) -> Option<&ChangedWindowInfo> {
        let entry = self.mini_list.as_ref()?.entry(index)?;
        self.changed_windows
            .get(index)
            .filter(|row| row.token == entry.token && row.window.identity() == entry.identity)
    }

    unsafe fn queue_mini_selection(&mut self, index: i32) {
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

    unsafe fn queue_mini_activation(&mut self) {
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

    unsafe fn sync_tooltip_visibility(&self) {
        let mini_detail = self.mini_mode && self.mini_detail.is_some();
        for (tooltip, visible) in [
            (&self.topmost_tooltip, !mini_detail),
            (&self.picker_tooltip, !mini_detail),
            (&self.name_tooltip, !self.mini_mode),
            (&self.refresh_tooltip, !self.mini_mode),
            (&self.mini_tooltip, self.mini_mode_button_visible()),
            (&self.mini_open_tooltip, mini_detail),
            (
                &self.mini_orientation_tooltip,
                self.mini_mode && self.current_mini_action_stage() >= 1,
            ),
        ] {
            if let Some(tooltip) = tooltip {
                tooltip.set_active(visible && !self.settings_page && !self.picking);
            }
        }
    }

    unsafe fn update_page_visibility(&self) {
        self.sync_tooltip_visibility();
        let mini_title_visible = self.mini_detail_title_visible();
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
        self.update_mini_action_visibility();
        self.update_self_slider_visibility();
        if let Some(panel) = &self.settings_panel {
            panel.show(self.settings_page && !self.mini_mode);
        }
    }

    unsafe fn show_page(&mut self, settings: bool) {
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
        if settings {
            self.sync_autostart(None);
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

    unsafe fn apply_language_text(&mut self) {
        self.hide_path_tooltip();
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

    unsafe fn sync_topmost_button(&mut self) {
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

    unsafe fn toggle_topmost(&mut self) {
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

    unsafe fn sync_language_selection(&self) {
        let index = match self.settings.language {
            Language::Chinese => 0,
            Language::English => 1,
        };
        SendMessageW(self.control(ID_LANGUAGE), CB_SETCURSEL, index, 0);
    }

    unsafe fn change_language(&mut self, language: Language) {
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

    unsafe fn ensure_tray(&mut self) -> Result<(), String> {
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

    fn saved_window_geometry(&self, mini: bool, horizontal: bool) -> Option<WindowGeometry> {
        if !mini {
            self.last_main_window
        } else if horizontal {
            self.last_mini_horizontal_window
        } else {
            self.last_mini_window
        }
    }

    unsafe fn remember_main_window_geometry(&mut self) {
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

    unsafe fn save_current_settings(&mut self) -> Result<(), String> {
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

    unsafe fn display_name(&mut self, index: usize) -> Rc<str> {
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

    unsafe fn set_checked(&self, id: i32, checked: bool) {
        SendMessageW(
            self.control(id),
            BM_SETCHECK,
            if checked { BST_CHECKED } else { BST_UNCHECKED } as usize,
            0,
        );
    }

    unsafe fn checked(&self, id: i32) -> bool {
        SendMessageW(self.control(id), BM_GETCHECK, 0, 0) == BST_CHECKED as isize
    }

    unsafe fn hide_path_tooltip(&self) -> bool {
        self.path_tooltip.as_ref().is_some_and(|tip| tip.hide())
    }

    unsafe fn sync_autostart(&mut self, requested: Option<bool>) {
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

    unsafe fn set_display_option(&mut self, id: i32) {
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

    unsafe fn set_default_container(&mut self) {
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

    unsafe fn load_preset_controls(&self) {
        for (index, value) in self.settings.preset_levels.iter().enumerate() {
            set_text(
                self.control(ID_PRESET_INPUT + index as i32),
                &value.to_string(),
            );
        }
    }

    unsafe fn save_preset_levels(&mut self) {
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

    unsafe fn load_hotkey_controls(&self) {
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

    unsafe fn enable_hotkey_controls(&self) {
        let enabled = self.checked(ID_HOTKEY_ENABLED);
        EnableWindow(self.control(ID_HOTKEY_INPUT), enabled as i32);
    }

    unsafe fn save_hotkey(&mut self) {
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

    unsafe fn set_self_transparency(&mut self, percent: u8, save: bool) {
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
        let slider = self.control(ID_SELF_SLIDER);
        sync_slider_position(slider, self.self_transparency);
        if save && self.settings.self_transparency != self.self_transparency {
            if let Err(error) = self.save_current_settings() {
                self.report_error(&format!(
                    "{error}\n{}",
                    tr("本次透明度已应用，重新启动后仍使用上次保存的值", "The current transparency was applied; restarting will use the previously saved value")
                ));
            }
        }
    }

    unsafe fn sync_tray_options(&self) {
        self.set_checked(ID_CLOSE_TO_TRAY, self.settings.close_to_tray);
        self.set_checked(ID_HIDE_FROM_TASKBAR, self.settings.hide_from_taskbar);
        EnableWindow(
            self.control(ID_HIDE_FROM_TASKBAR),
            self.settings.close_to_tray as i32,
        );
    }

    unsafe fn save_tray_options(&mut self) -> Result<(), String> {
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

    unsafe fn reapply_main_taskbar(&mut self) {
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
                if !crate::window_topmost::has_pending_requests() {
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
        if EXIT_PENDING.get() && !crate::window_topmost::has_pending_requests() {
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

    unsafe fn queue_menu(&mut self, request: PopupRequest) {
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

    unsafe fn queue_window_menu(&mut self, source: HWND, coordinates: isize) {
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
            let container_mode = self.controller.is_container_mode(&window);
            let container_available = container_mode
                || self
                    .controller
                    .check_container_compatibility(&window)
                    .is_ok();
            // 弹出菜单前保存完整窗口身份，刷新和行索引变化不能改变操作目标
            self.queue_menu(PopupRequest::Window {
                taskbar_hidden: self.controller.is_taskbar_hidden(&window),
                container_mode,
                container_available,
                topmost: self.controller.is_topmost(&window).ok(),
                window,
                point,
            });
        }
    }

    unsafe fn menu_command(&mut self, request: PopupRequest, command: u32) {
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
            (PopupRequest::Window { window, .. }, command)
                if command == MENU_ENABLE_CONTAINER || command == MENU_DISABLE_CONTAINER =>
            {
                let selected = self.selected.clone();
                let enabled = command == MENU_ENABLE_CONTAINER;
                if let Err(error) = self.set_container_mode(&window, enabled) {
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

    unsafe fn update_enabled(&self) {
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
        ] {
            EnableWindow(self.control(id), interactive as i32);
        }
        for id in [ID_PICK, ID_TOPMOST] {
            EnableWindow(self.control(id), (!EXIT_PENDING.get()) as i32);
        }
        let available = self.selected_valid && interactive;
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
        EnableWindow(self.control(ID_RESTORE), (changed && interactive) as i32);
        EnableWindow(
            self.control(ID_RESTORE_ALL),
            (!EXIT_PENDING.get() && self.controller.has_changed_windows()) as i32,
        );
        SendMessageW(self.control(ID_PICK), BM_SETSTATE, self.picking as usize, 0);
        self.sync_tooltip_visibility();
        for (index, percent) in self.settings.preset_levels.iter().enumerate() {
            set_button_selected(
                self.control(ID_PRESET + index as i32),
                self.selected_valid && self.last_percent == *percent,
            );
        }
        for id in [ID_SLIDER, ID_MINI_SLIDER, ID_SELF_SLIDER] {
            let slider = self.control(id);
            if IsWindowVisible(slider) != 0 {
                InvalidateRect(slider, null(), 0);
            }
        }
    }

    unsafe fn maintain_taskbar_state(&mut self) {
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

    unsafe fn set_container_mode(
        &mut self,
        window: &WindowInfo,
        enabled: bool,
    ) -> Result<(), String> {
        if enabled {
            self.ensure_window_events()?;
            self.window_events
                .as_mut()
                .unwrap()
                .watch_container_locations()?;
        }
        self.controller.set_container_mode(window, enabled)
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

    unsafe fn process_target_activity(&mut self) {
        let updates = self
            .window_events
            .as_mut()
            .map(|events| events.take_ready(self.picking))
            .unwrap_or_default();
        let mut refresh = updates.refresh_list || self.changed_list_dirty;
        for (hwnd, token) in updates.ready {
            for error in self.controller.maintain_window(hwnd, token) {
                refresh = true;
                self.report_error(&error);
            }
        }
        if !updates.taskbar.is_empty() {
            let taskbar_failures = self
                .controller
                .maintain_taskbar_hidden(updates.taskbar, true);
            self.report_taskbar_failures(taskbar_failures);
        }
        // 纯位置变化只同步目标宿主，发生错误或移除失效登记时立即修正列表
        if refresh || self.controller.len() != self.changed_windows.len() {
            self.refresh_managed_windows_with_sync(updates.deferred_containers);
        } else {
            // 中间补检只重新安排下一次检查，不遍历全部窗口或重绘列表
            self.arm_activity_timer();
        }
    }

    unsafe fn refresh_managed_windows(&mut self) {
        self.refresh_managed_windows_with_sync(true);
    }

    unsafe fn refresh_managed_windows_with_sync(&mut self, sync_containers: bool) {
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
        crate::list_layout::select_row(self.control(ID_CHANGED_LIST), index);
    }

    unsafe fn refresh_changed_list(&mut self, force: bool) {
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

    unsafe fn refresh_changed_list_display(&mut self, force: bool) {
        let rows = self.controller.changed_windows();
        // 显示刷新不触发容器同步，普通模式补检结束时也不带动容器维护
        self.sync_window_event_targets();
        if self
            .selected
            .as_ref()
            .is_some_and(|selected| self.controller.validate_selection(selected).is_err())
        {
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
            || rows.iter().zip(&self.changed_windows).any(|(left, right)| {
                left.taskbar_hidden != right.taskbar_hidden
                    || left.container_mode != right.container_mode
                    || left.topmost != right.topmost
            });
        let previous = std::mem::replace(&mut self.changed_windows, rows);
        if badges_changed {
            ui_theme::set_window_badges(self.changed_windows.iter().map(|row| {
                (
                    row.window.hwnd as usize,
                    ui_theme::WindowBadges {
                        hidden: row.taskbar_hidden,
                        topmost: row.topmost,
                        container: row.container_mode,
                    },
                )
            }));
        }
        if !force && !self.changed_list_dirty && same_order {
            for (index, old) in previous.iter().enumerate() {
                let percent = self.changed_windows[index].transparency;
                if old.transparency != percent {
                    if !self.write_row_percent(index) {
                        break;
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
                        break;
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
            if !crate::list_layout::insert_row(
                list,
                index,
                row.window.hwnd,
                entry.image,
                &entry.title,
                &mut text,
            ) || !crate::list_layout::set_list_pid(list, index, row.window.process_id)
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

    unsafe fn rebuild_changed_list(&mut self, previous: &[ChangedWindowInfo]) {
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
                crate::list_layout::restore_top_row(list, target_top);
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

    unsafe fn refresh(&mut self) {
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
                .or_else(|| window_control::describe_window(selected.hwnd))
                .filter(|current| same_window(current, &selected));
            self.select(current, false);
        }
        self.refresh_window_options();
        self.sync_changed_selection();
    }

    // 离开搜索界面后同时释放候选标题、身份列表和原生下拉项
    unsafe fn discard_window_options(&mut self) {
        invalidate_window_search();
        WINDOW_CHOICE.set(None);
        if self.windows.take().is_some() {
            WINDOW_OPTIONS.set(Vec::new());
            set_combo_updating(true);
            SendMessageW(self.control(ID_WINDOWS), CB_RESETCONTENT, 0, 0);
            set_combo_updating(false);
        }
    }

    unsafe fn refresh_window_options(&mut self) {
        if !self.mini_mode && !self.settings_page {
            self.windows = Some(window_control::enumerate_windows());
            self.rebuild_window_options(false);
        }
    }

    unsafe fn rebuild_window_options(&mut self, open: bool) {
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
        let mut label = String::new();
        let mut text = Vec::new();
        for window in candidates {
            label.clear();
            let _ = write!(
                label,
                "{}  ·  PID {}",
                display_title(window),
                window.process_id
            );
            text.clear();
            text.extend(label.encode_utf16().chain([0]));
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

    unsafe fn clear_current_selection(&mut self) {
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

    unsafe fn select(&mut self, selected: Option<WindowInfo>, track: bool) {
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
                let enabled = self.set_container_mode(&window, true);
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

    unsafe fn apply_percent(&mut self, percent: u8, tracking: bool) {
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

    unsafe fn restore_all(&mut self) -> bool {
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

    unsafe fn cancel_picker(&mut self) {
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

    unsafe fn event(&mut self, event: usize, parameter: isize) {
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
                        self.windows = Some(window_control::enumerate_windows());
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
                            window_control::describe_window(requested.hwnd)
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
                        window_control::picker_target(GetAncestor(WindowFromPoint(point), GA_ROOT))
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
                        window_control::describe_window(requested.hwnd)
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
            EVENT_COMMAND => {
                let id = parameter as u32 & 0xffff;
                match id as i32 {
                    ID_MINI_MODE
                        if self.mini_mode_button_visible()
                            && !self.picking
                            && (parameter as u32 >> 16) == BN_CLICKED =>
                    {
                        self.set_mini_mode(!self.mini_mode);
                    }
                    ID_MINI_BACK => self.show_mini_list(),
                    ID_MINI_ORIENTATION
                        if self.mini_mode
                            && !self.picking
                            && self.current_mini_action_stage() >= 1
                            && (parameter as u32 >> 16) == BN_CLICKED =>
                    {
                        self.switch_window_layout(true, !self.mini_horizontal);
                    }
                    ID_SETTINGS => self.show_page(!self.settings_page),
                    ID_SETTINGS_BACK => self.show_page(false),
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

impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            KillTimer(self.hwnd, TIMER_TARGET_ACTIVITY);
            self.window_events = None;
            self.tray = None;
            self.picker_overlay = None;
            self.picker_tooltip = None;
            self.refresh_tooltip = None;
            self.name_tooltip = None;
            self.topmost_tooltip = None;
            self.mini_tooltip = None;
            self.mini_open_tooltip = None;
            self.mini_orientation_tooltip = None;
            self.path_tooltip = None;
            self.mini_list = None;
            self.settings_panel = None;
            ui_theme::set_window_badges(std::iter::empty());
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
            for font in self.fonts.drain(..) {
                if !font.is_null() {
                    DeleteObject(font);
                }
            }
        }
    }
}

unsafe extern "system" fn list_theme_proc(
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
                    return ui_theme::draw_header(&*(lparam as *const NMCUSTOMDRAW));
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
                        && !crate::list_layout::is_preparing(hwnd) =>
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

unsafe extern "system" fn search_edit_proc(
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

unsafe extern "system" fn background_proc(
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

unsafe extern "system" fn hotkey_proc(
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

unsafe extern "system" fn picker_proc(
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum RestoreBinding {
    Active(Hotkey),
    Paused(Hotkey),
}

unsafe fn set_restore_binding(hwnd: HWND, key: Option<Hotkey>, focus: HWND) -> Result<(), String> {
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

unsafe extern "system" fn window_proc(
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
                ui_theme::draw_settings_title(item);
                return 1;
            }
            if item.CtlType == ODT_COMBOBOX && matches!(item.CtlID as i32, ID_WINDOWS | ID_LANGUAGE)
            {
                ui_theme::draw_combo_item(item);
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
                ui_theme::draw_button(item, style, selected);
                return 1;
            }
        }
        WM_COMMAND => {
            let id = (wparam & 0xffff) as i32;
            let notification = ((wparam >> 16) & 0xffff) as u32;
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
                ID_SELF_SLIDER if IsWindowVisible(lparam as HWND) != 0 => {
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
                        return ui_theme::draw_list(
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
            let target =
                window_control::picker_target(GetAncestor(WindowFromPoint(point), GA_ROOT));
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
        crate::settings_panel::SCROLL_CHANGED => {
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
            crate::container_frame::expand_client(&mut rect, dpi);
            let info = &mut *(lparam as *mut MINMAXINFO);
            info.ptMinTrackSize = POINT {
                x: rect.right - rect.left,
                y: rect.bottom - rect.top,
            };
            return 0;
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
                    ui_theme::DISABLED_TEXT
                } else {
                    TEXT
                },
            );
            SetBkColor(hdc, ui_theme::SURFACE);
            return GetStockObject(WHITE_BRUSH) as isize;
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let id = GetDlgCtrlID(lparam as HWND);
            let color = match id {
                ID_VALUE => ACCENT,
                ID_PROJECT_LINK => ACCENT,
                ID_VERSION => TEXT,
                id if (ID_PRESET_LABEL..ID_PRESET_LABEL + 5).contains(&id) => {
                    ui_theme::SETTINGS_LABEL
                }
                ID_LANGUAGE_LABEL | ID_HOTKEY_LABEL | ID_PROJECT_LABEL | ID_VERSION_LABEL => {
                    ui_theme::SETTINGS_LABEL
                }
                id if id == ID_HOTKEY_INPUT
                    || (ID_PRESET_INPUT..ID_PRESET_INPUT + 5).contains(&id) =>
                {
                    if IsWindowEnabled(lparam as HWND) == 0 {
                        ui_theme::DISABLED_TEXT
                    } else {
                        TEXT
                    }
                }
                ID_TARGET | ID_CHANGED_TITLE | ID_SETTINGS_TITLE | ID_BASIC_TITLE
                | ID_MINI_TITLE | ID_HOTKEY_TITLE | ID_PRESETS_TITLE | ID_VERSION_TITLE => TEXT,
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

#[cfg(test)]
mod resize_tests {
    use super::*;

    struct RestoreMiniMode(bool);

    impl Drop for RestoreMiniMode {
        fn drop(&mut self) {
            MINI_MODE.with(|mode| mode.set(self.0));
        }
    }

    fn rect_values(rect: RECT) -> [i32; 4] {
        [rect.left, rect.top, rect.right, rect.bottom]
    }

    fn separate(a: [i32; 4], b: [i32; 4]) -> bool {
        a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1]
    }

    struct HiddenParent(HWND);

    impl HiddenParent {
        unsafe fn control(class: &str, style: u32, width: i32, height: i32) -> Self {
            assert_ne!(
                InitCommonControlsEx(&INITCOMMONCONTROLSEX {
                    dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                    dwICC: ICC_BAR_CLASSES | ICC_LISTVIEW_CLASSES,
                }),
                0
            );
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE,
                wide(class).as_ptr(),
                null(),
                WS_POPUP | style,
                0,
                0,
                width,
                height,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!hwnd.is_null());
            assert_eq!(IsWindowVisible(hwnd), 0);
            Self(hwnd)
        }
    }

    impl Drop for HiddenParent {
        fn drop(&mut self) {
            unsafe { DestroyWindow(self.0) };
        }
    }

    #[test]
    fn hidden_sliders_keep_thumb_geometry_in_sync_with_position() {
        unsafe {
            for vertical in [false, true] {
                let control = HiddenParent::control(
                    "msctls_trackbar32",
                    TBS_NOTICKS | if vertical { TBS_VERT } else { 0 },
                    if vertical { 32 } else { 240 },
                    if vertical { 240 } else { 32 },
                );
                let hwnd = control.0;
                assert!(ui_theme::install_trackbar_theme(hwnd, false));
                let coordinate = |position| {
                    sync_slider_position(hwnd, position);
                    assert_eq!(SendMessageW(hwnd, TBM_GETPOS, 0, 0), position as isize);
                    let mut thumb: RECT = zeroed();
                    SendMessageW(hwnd, TBM_GETTHUMBRECT, 0, &mut thumb as *mut RECT as LPARAM);
                    if vertical {
                        thumb.top
                    } else {
                        thumb.left
                    }
                };
                let middle = coordinate(50);
                let end = coordinate(100);
                let start = coordinate(0);
                assert!(
                    start < middle && middle < end,
                    "vertical={vertical}, positions={start}/{middle}/{end}"
                );
                assert_eq!(coordinate(50), middle);
            }
        }
    }

    #[test]
    fn failed_list_updates_block_row_actions_and_allow_a_retry() {
        unsafe extern "system" fn reject_cell(
            hwnd: HWND,
            message: u32,
            wp: WPARAM,
            lp: LPARAM,
            _: usize,
            column: usize,
        ) -> LRESULT {
            if message == LVM_DELETEALLITEMS && column == 0 {
                return 0;
            }
            if message == LVM_SETITEMTEXTW
                && lp != 0
                && (*(lp as *const LVITEMW)).iSubItem == column as i32
            {
                return 0;
            }
            DefSubclassProc(hwnd, message, wp, lp)
        }
        unsafe {
            let list = HiddenParent::control("SysListView32", LVS_REPORT, 300, 120);
            let hwnd = list.0;
            let column = LVCOLUMNW {
                mask: LVCF_WIDTH,
                cx: 80,
                ..zeroed()
            };
            for index in 0..3 {
                assert_eq!(
                    SendMessageW(
                        hwnd,
                        LVM_INSERTCOLUMNW,
                        index,
                        &column as *const _ as LPARAM
                    ),
                    index as isize
                );
            }
            let mut app = App::new(true, Ok(Settings::default()));
            app.hwnd = hwnd;
            app.controls.push(Control {
                hwnd,
                id: ID_CHANGED_LIST,
                bounds: None,
            });
            app.changed_windows.push(ChangedWindowInfo {
                window: WindowInfo {
                    hwnd,
                    title: "Test".into(),
                    process_id: GetCurrentProcessId(),
                    thread_id: GetCurrentThreadId(),
                },
                token: 1,
                transparency: 25,
                taskbar_hidden: false,
                container_mode: false,
                topmost: false,
            });
            for failed in [1, 2, 0] {
                assert_ne!(SetWindowSubclass(hwnd, Some(reject_cell), 1, failed), 0);
                app.rebuild_changed_list(&[]);
                // 拒绝清空时保留之前的一行，不在残留数据上重复追加
                assert_eq!(
                    SendMessageW(hwnd, LVM_GETITEMCOUNT, 0, 0),
                    if failed == 0 { 1 } else { 0 }
                );
                assert!(app.changed_list_dirty && app.pending_error.take().is_some());
                assert_ne!(RemoveWindowSubclass(hwnd, Some(reject_cell), 1), 0);
                app.rebuild_changed_list(&[]);
                assert_eq!(SendMessageW(hwnd, LVM_GETITEMCOUNT, 0, 0), 1);
                assert!(!app.changed_list_dirty && app.pending_error.is_none());
            }
            let mut text = [0u16; 11];
            let mut item = LVITEMW {
                iSubItem: 2,
                pszText: text.as_mut_ptr(),
                cchTextMax: text.len() as i32,
                ..zeroed()
            };
            let length = SendMessageW(hwnd, LVM_GETITEMTEXTW, 0, &mut item as *mut _ as LPARAM);
            assert_eq!(
                String::from_utf16_lossy(&text[..length as usize]),
                GetCurrentProcessId().to_string()
            );
        }
    }

    #[test]
    fn hiding_a_button_releases_only_its_own_capture() {
        unsafe {
            let create = |class: &str, style, parent| {
                let hwnd = CreateWindowExW(
                    WS_EX_NOACTIVATE,
                    wide(class).as_ptr(),
                    null(),
                    style,
                    0,
                    0,
                    24,
                    24,
                    parent,
                    null_mut(),
                    GetModuleHandleW(null()),
                    null(),
                );
                assert!(!hwnd.is_null());
                hwnd
            };
            let parent = HiddenParent(create("STATIC", WS_POPUP, null_mut()));
            let owner = create("BUTTON", WS_CHILD | WS_VISIBLE, parent.0);
            let other = create("BUTTON", WS_CHILD | WS_VISIBLE, parent.0);
            assert_eq!(IsWindowVisible(owner), 0);
            assert!(GetCapture().is_null());

            SetCapture(owner);
            assert_eq!(GetCapture(), owner);
            set_control_visible(other, false);
            assert_eq!(GetWindowLongPtrW(other, GWL_STYLE) as u32 & WS_VISIBLE, 0);
            assert_eq!(GetCapture(), owner);
            set_control_visible(owner, false);
            assert_eq!(GetWindowLongPtrW(owner, GWL_STYLE) as u32 & WS_VISIBLE, 0);
            assert!(GetCapture().is_null());
        }
    }

    #[test]
    fn mini_actions_appear_in_order_without_overlapping_the_content() {
        for dpi in [96, 110, 120, 137, 144, 168, 192, 240] {
            let gap = pixel(4, dpi);
            for horizontal in [false, true] {
                let (min_width, heights) = if horizontal {
                    (
                        MINI_HORIZONTAL_MIN_WIDTH,
                        [MINI_HORIZONTAL_MIN_HEIGHT, MINI_HORIZONTAL_HEIGHT],
                    )
                } else {
                    (MINI_MIN_WIDTH, [MINI_MIN_HEIGHT, MINI_HEIGHT])
                };
                for height in heights {
                    let mut previous_list_width = 0;
                    let mut previous_stage = 0;
                    for width in pixel(min_width, dpi)..=pixel(400, dpi) {
                        let client = RECT {
                            left: 0,
                            top: 0,
                            right: width,
                            bottom: pixel(height, dpi),
                        };
                        let stage = mini_action_stage(width, dpi, horizontal);
                        if width == pixel(min_width, dpi) {
                            assert_eq!(stage, 0);
                        }
                        assert!(stage >= previous_stage && stage <= previous_stage + 1);
                        for detail in [false, true] {
                            let show_title = detail
                                && if horizontal {
                                    height >= 64
                                } else {
                                    height >= MINI_DETAIL_TITLE_MIN_HEIGHT
                                        && width >= pixel(MINI_DETAIL_TITLE_MIN_WIDTH, dpi)
                                };
                            let bounds = if horizontal {
                                horizontal_mini_bounds(client, dpi, show_title, detail)
                            } else {
                                App::vertical_mini_bounds(client, dpi, show_title, detail)
                            };
                            for (i, (_, rect)) in bounds.iter().enumerate() {
                                let [x, y, w, h] = *rect;
                                assert!(
                                    x >= 0 && y >= 0 && x + w <= width && y + h <= client.bottom
                                );
                                for (_, other) in &bounds[i + 1..] {
                                    assert!(separate(*rect, *other));
                                }
                            }
                            let [(_, pick), (_, list), (_, mode), (_, pin), (_, own), (_, open), (_, title), (_, slider), (_, back), (_, swap)] =
                                bounds;
                            for (rect, visible) in [
                                (pick, !detail),
                                (list, !detail),
                                (mode, !detail && stage >= 2),
                                (pin, !detail),
                                (own, !detail && stage == 3),
                                (open, detail),
                                (title, show_title),
                                (slider, detail),
                                (back, detail),
                                (swap, stage >= 1),
                            ] {
                                if visible {
                                    assert!(rect[2] > 0 && rect[3] > 0);
                                } else {
                                    assert_eq!(rect, [0; 4]);
                                }
                            }
                            if !detail {
                                if !horizontal || stage == previous_stage {
                                    assert!(list[2] >= previous_list_width);
                                }
                                previous_list_width = list[2];
                                if stage >= 1 && (horizontal || stage < 3) {
                                    assert_eq!(swap[0] + swap[2] + gap, pin[0]);
                                }
                                if stage >= 2 {
                                    assert_eq!(mode[0] + mode[2] + gap, swap[0]);
                                }
                                if stage == 3 {
                                    assert_eq!(pin[0] + pin[2] + gap, own[0]);
                                    assert_eq!(own[0] + own[2], width - gap);
                                }
                                if horizontal {
                                    let first = match stage {
                                        0 => pin,
                                        1 => swap,
                                        _ => mode,
                                    };
                                    assert_eq!(pick[0], gap);
                                    assert_eq!(list[0], 2 * gap + pixel(PICKER_BUTTON_SIZE, dpi));
                                    assert_eq!(list[0] - (pick[0] + pick[2]), gap);
                                    assert_eq!(first[0] - (list[0] + list[2]), gap);
                                    if stage < 3 {
                                        assert_eq!(pin[0] + pin[2], width - gap);
                                    }
                                } else if stage == 3 {
                                    assert_eq!(mode[0], gap);
                                }
                            }
                        }
                        previous_stage = stage;
                    }
                    assert_eq!(previous_stage, 3);
                }
            }
        }
    }

    #[test]
    fn footer_right_anchors_follow_every_physical_pixel_at_fractional_dpi() {
        for dpi in [96, 110, 120, 137, 144, 168, 192, 240] {
            let minimum = pixel(MIN_WIDTH, dpi);
            let mut previous: Option<[(i32, [i32; 4]); 5]> = None;
            for width in minimum..minimum + 128 {
                let client = RECT {
                    left: 0,
                    top: 0,
                    right: width,
                    bottom: pixel(HEIGHT, dpi),
                };
                let footer = main_footer_bounds(client, dpi);
                let exit = footer.iter().find(|(id, _)| *id == ID_EXIT).unwrap().1;
                let label = footer
                    .iter()
                    .find(|(id, _)| *id == ID_SELF_LABEL)
                    .unwrap()
                    .1;
                let slider = footer
                    .iter()
                    .find(|(id, _)| *id == ID_SELF_SLIDER)
                    .unwrap()
                    .1;
                let (_, content_right) = main_content_edges(client, dpi);
                assert_eq!(exit[0] + exit[2] - pixel(1, dpi), content_right);
                assert_eq!(label[0] + label[2], content_right);
                assert_eq!(slider[0] + slider[2], label[0]);
                if let Some(previous) = previous {
                    for ((id, bounds), (_, old)) in footer.iter().zip(previous) {
                        let delta = if matches!(*id, ID_EXIT | ID_SELF_LABEL | ID_SELF_SLIDER) {
                            1
                        } else {
                            0
                        };
                        assert_eq!(
                            bounds[0] - old[0],
                            delta,
                            "dpi={dpi}, width={width}, id={id}"
                        );
                        assert_eq!(bounds[2..], old[2..]);
                    }
                }
                previous = Some(footer);
            }
        }
    }

    #[test]
    fn footer_buttons_keep_the_same_baseline_and_bottom_gap_during_resize() {
        for dpi in [96, 110, 120, 137, 144, 168, 192, 240] {
            let minimum = pixel(HEIGHT, dpi);
            let mut previous: Option<[(i32, [i32; 4]); 5]> = None;
            for height in minimum..minimum + 128 {
                let footer = main_footer_bounds(
                    RECT {
                        left: 0,
                        top: 0,
                        right: pixel(WIDTH, dpi),
                        bottom: height,
                    },
                    dpi,
                );
                let mut button_top = None;
                for (id, bounds) in footer {
                    if matches!(id, ID_SETTINGS | ID_MINI_MODE | ID_EXIT) {
                        assert_eq!(height - bounds[1] - bounds[3], pixel(5, dpi));
                        if let Some(top) = button_top {
                            assert_eq!(bounds[1], top);
                        }
                        button_top = Some(bounds[1]);
                    }
                }
                if let Some(previous) = previous {
                    for ((id, bounds), (_, old)) in footer.iter().zip(previous) {
                        assert_eq!(bounds[1] - old[1], 1, "dpi={dpi}, height={height}, id={id}");
                        assert_eq!(bounds[2..], old[2..]);
                    }
                }
                previous = Some(footer);
            }
        }
    }

    #[test]
    fn resize_cancel_and_hide_restore_normal_redraw_through_window_messages() {
        struct ResetRedraw;
        impl Drop for ResetRedraw {
            fn drop(&mut self) {
                MAIN_REDRAW.with(WindowRedraw::clear);
            }
        }
        let _reset = ResetRedraw;
        unsafe {
            for message in [WM_CANCELMODE, WM_SHOWWINDOW] {
                MAIN_REDRAW.with(WindowRedraw::clear);
                window_proc(null_mut(), WM_ENTERSIZEMOVE, 0, 0);
                MAIN_REDRAW.with(|redraw| {
                    redraw.request();
                    assert!(redraw.flush(|flags| {
                        assert_ne!(flags & RDW_UPDATENOW, 0);
                        true
                    }));
                });
                window_proc(null_mut(), message, 0, 0);
                MAIN_REDRAW.with(|redraw| {
                    assert!(redraw.flush(|flags| {
                        assert_eq!(flags, crate::window_redraw::FULL_REPAINT_FLAGS);
                        true
                    }));
                });
            }
        }
    }

    #[test]
    fn resizing_and_frame_changes_preserve_the_requested_copy_policy() {
        unsafe {
            for flags in [
                0,
                SWP_NOZORDER | SWP_NOACTIVATE,
                SWP_NOMOVE | SWP_NOZORDER,
                SWP_NOSIZE | SWP_NOMOVE | SWP_FRAMECHANGED,
                SWP_NOSIZE | SWP_FRAMECHANGED | SWP_NOREDRAW,
                SWP_NOCOPYBITS | SWP_NOOWNERZORDER,
            ] {
                let mut position = WINDOWPOS {
                    hwndInsertAfter: HWND_TOPMOST,
                    x: -1920,
                    y: -117,
                    cx: 512,
                    cy: 364,
                    flags,
                    ..zeroed()
                };
                window_proc(
                    null_mut(),
                    WM_WINDOWPOSCHANGING,
                    0,
                    &mut position as *mut _ as LPARAM,
                );
                assert_eq!(position.flags, flags);
                assert_eq!(
                    [position.x, position.y, position.cx, position.cy],
                    [-1920, -117, 512, 364]
                );
                assert_eq!(position.hwndInsertAfter, HWND_TOPMOST);
            }
        }
    }

    #[test]
    fn move_only_and_z_order_changes_keep_the_original_copy_policy() {
        unsafe {
            for flags in [
                SWP_NOSIZE,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                SWP_NOSIZE | SWP_NOMOVE,
                SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                SWP_NOSIZE | SWP_NOCOPYBITS,
            ] {
                let mut position = WINDOWPOS {
                    x: -640,
                    y: 120,
                    flags,
                    ..zeroed()
                };
                window_proc(
                    null_mut(),
                    WM_WINDOWPOSCHANGING,
                    0,
                    &mut position as *mut _ as LPARAM,
                );
                assert_eq!(position.flags, flags);
                assert_eq!([position.x, position.y], [-640, 120]);
            }
        }
    }

    #[test]
    fn resize_preserves_client_pixels_and_geometry_inputs() {
        let _restore = RestoreMiniMode(MINI_MODE.with(Cell::get));
        // 空句柄仅使用系统尺寸与 96 DPI 回退，不创建窗口或启动应用
        unsafe {
            for mini in [false, true] {
                MINI_MODE.with(|mode| mode.set(mini));
                for (x, y) in [(-1920, -640), (0, 0), (83, 117)] {
                    for (width, height) in [(50, 150), (100, 190), (340, 364), (1920, 1080)] {
                        let client = RECT {
                            left: x,
                            top: y,
                            right: x + width,
                            bottom: y + height,
                        };
                        let mut window = client;
                        crate::container_frame::expand_client(&mut window, 96);
                        let old_window = RECT {
                            left: -200,
                            top: -100,
                            right: 600,
                            bottom: 500,
                        };
                        let old_client = RECT {
                            left: -199,
                            top: -60,
                            right: 599,
                            bottom: 499,
                        };
                        let mut position = WINDOWPOS {
                            x: window.left,
                            y: window.top,
                            cx: window.right - window.left,
                            cy: window.bottom - window.top,
                            flags: SWP_NOACTIVATE | SWP_NOZORDER,
                            ..zeroed()
                        };
                        let mut params = NCCALCSIZE_PARAMS {
                            rgrc: [window, old_window, old_client],
                            lppos: &mut position,
                        };
                        let result = window_proc(
                            null_mut(),
                            WM_NCCALCSIZE,
                            1,
                            &mut params as *mut _ as LPARAM,
                        );
                        assert_eq!(result, 0);
                        assert_eq!(rect_values(params.rgrc[0]), rect_values(client));
                        assert_eq!(rect_values(params.rgrc[1]), rect_values(old_window));
                        assert_eq!(rect_values(params.rgrc[2]), rect_values(old_client));
                        assert_eq!(params.lppos, &mut position as *mut _);
                        assert_eq!(
                            [position.x, position.y, position.cx, position.cy],
                            [
                                window.left,
                                window.top,
                                width + 2,
                                window.bottom - window.top
                            ]
                        );
                        assert_eq!(position.flags, SWP_NOACTIVATE | SWP_NOZORDER);
                    }
                }
            }
        }
    }

    #[test]
    fn simple_client_calculation_returns_zero_for_normal_and_mini_frames() {
        let _restore = RestoreMiniMode(MINI_MODE.with(Cell::get));
        unsafe {
            for mini in [false, true] {
                MINI_MODE.with(|mode| mode.set(mini));
                let client = RECT {
                    left: -640,
                    top: -200,
                    right: -320,
                    bottom: 300,
                };
                let mut window = client;
                crate::container_frame::expand_client(&mut window, 96);
                assert_eq!(
                    window_proc(
                        null_mut(),
                        WM_NCCALCSIZE,
                        0,
                        &mut window as *mut _ as LPARAM,
                    ),
                    0
                );
                assert_eq!(rect_values(window), rect_values(client));
            }
        }
    }

    #[test]
    fn collapsed_client_rects_stay_inside_the_requested_window() {
        let _restore = RestoreMiniMode(MINI_MODE.with(Cell::get));
        unsafe {
            for mini in [false, true] {
                MINI_MODE.with(|mode| mode.set(mini));
                for width in [0, 1, 2, 24, 50] {
                    for height in [0, 1, 2, 24, 50] {
                        let window = RECT {
                            left: -83,
                            top: -117,
                            right: -83 + width,
                            bottom: -117 + height,
                        };
                        let mut params = NCCALCSIZE_PARAMS {
                            rgrc: [window, zeroed(), zeroed()],
                            lppos: null_mut(),
                        };
                        assert_eq!(
                            window_proc(
                                null_mut(),
                                WM_NCCALCSIZE,
                                1,
                                &mut params as *mut _ as LPARAM,
                            ),
                            0
                        );
                        let client = params.rgrc[0];
                        assert!(window.left <= client.left && client.left <= client.right);
                        assert!(client.right <= window.right);
                        assert!(window.top <= client.top && client.top <= client.bottom);
                        assert!(client.bottom <= window.bottom);
                    }
                }
            }
        }
    }

    #[test]
    fn main_resize_policy_does_not_change_independent_container_preservation() {
        unsafe {
            let frame = crate::container_frame::ContainerFrame::default();
            let client = RECT {
                left: -640,
                top: 120,
                right: 640,
                bottom: 840,
            };
            let mut window = client;
            crate::container_frame::expand_client(&mut window, 96);
            let mut params = NCCALCSIZE_PARAMS {
                rgrc: [window, zeroed(), zeroed()],
                lppos: null_mut(),
            };
            assert_eq!(
                frame.process(
                    null_mut(),
                    WM_NCCALCSIZE,
                    1,
                    &mut params as *mut _ as LPARAM,
                ),
                Some(0)
            );
            assert_eq!(rect_values(params.rgrc[0]), rect_values(client));
        }
    }
}
