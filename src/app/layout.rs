use super::controls::{set_control_visible, settings_body_control};
use super::*;

pub(super) fn main_content_edges(client: RECT, dpi: u32) -> (i32, i32) {
    // 统一普通界面各行的可见外缘，按钮窗口另行补偿向内绘制的边框
    let margin = pixel(12, dpi) + pixel(1, dpi);
    (client.left + margin, client.right - margin)
}

pub(super) fn main_footer_bounds(client: RECT, dpi: u32) -> [(i32, [i32; 4]); 5] {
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

pub(super) fn mini_action_stage(width: i32, dpi: u32, horizontal: bool) -> u8 {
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

pub(super) fn horizontal_mini_bounds(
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
    let [mode, orientation, pin, own] = if detail {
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
        let content_left = left + side + gap;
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

pub(super) unsafe fn default_window_bounds(mini: bool, horizontal: bool, dpi: u32) -> RECT {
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
    crate::window::container_frame::expand_client(&mut rect, dpi);
    rect
}

pub(super) unsafe fn minimum_client_height(hwnd: HWND, dpi: u32) -> i32 {
    if mini_horizontal_active() {
        return pixel(MINI_HORIZONTAL_MIN_HEIGHT, dpi);
    }
    if MINI_MODE.with(Cell::get) {
        return pixel(MINI_MIN_HEIGHT, dpi);
    }
    // 两个页面共用主界面最小尺寸，设置内容在中间区域滚动
    pixel(MIN_MAIN_BODY_HEIGHT, dpi) + list_header_height(hwnd, dpi)
}

pub(super) fn minimum_client_width(dpi: u32) -> i32 {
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

pub(super) unsafe fn main_window_geometry(hwnd: HWND) -> Option<WindowGeometry> {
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

pub(super) unsafe fn fit_main_window_geometry(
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

pub(super) fn screen_point(value: usize) -> POINT {
    POINT {
        x: value as u16 as i16 as i32,
        y: (value >> 16) as u16 as i16 as i32,
    }
}

pub(super) unsafe fn main_resize_hit(hwnd: HWND, point: POINT) -> Option<LRESULT> {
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

pub(super) fn geometry_at(position: (i32, i32), bounds: RECT) -> WindowGeometry {
    WindowGeometry {
        x: position.0,
        y: position.1,
        width: bounds.right - bounds.left,
        height: bounds.bottom - bounds.top,
    }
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

pub(super) unsafe fn queue_list_column_resize(list: HWND, index: usize, width: i32) {
    if index >= 2 || LIST_COLUMNS_SIZING.with(Cell::get) {
        return;
    }
    let previous = LIST_COLUMN_REQUEST.with(|request| request.replace(Some((index, width))));
    if previous.is_none() && PostMessageW(list, LIST_COLUMN_RESIZE, 0, 0) == 0 {
        LIST_COLUMN_REQUEST.with(|request| request.set(None));
    }
}

pub(super) unsafe fn header_column_resize(lparam: LPARAM) -> Option<(usize, i32)> {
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

pub(super) unsafe fn resize_list_column(list: HWND, index: usize, requested: i32) {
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

pub(super) unsafe fn fit_list_columns(list: HWND) {
    let header = SendMessageW(list, LVM_GETHEADER, 0, 0) as HWND;
    if header.is_null() || SendMessageW(header, HDM_GETITEMCOUNT, 0, 0) != 3 {
        return;
    }
    let dpi = GetDpiForWindow(list).max(96);
    let weights = LIST_COLUMN_WEIGHTS.with(Cell::get);
    LIST_COLUMNS_SIZING.with(|sizing| {
        crate::ui::list_layout::fit_columns(list, sizing, |capacity| {
            proportional_list_columns(capacity, dpi, weights)
        })
    });
}

unsafe fn position_controls(controls: &[Control], positions: &[(usize, [i32; 4])]) -> bool {
    if positions.is_empty() {
        return true;
    }
    // 各父窗口批次完成前禁止中间重绘，统一由主窗同步刷新整棵控件树
    let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW;
    let mut batch = BeginDeferWindowPos(positions.len() as i32);
    if !batch.is_null() {
        for &(index, [x, y, width, height]) in positions {
            batch = DeferWindowPos(
                batch,
                controls[index].hwnd,
                null_mut(),
                x,
                y,
                width,
                height,
                flags,
            );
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
    for &(index, [x, y, width, height]) in positions {
        complete &= SetWindowPos(controls[index].hwnd, null_mut(), x, y, width, height, flags) != 0;
    }
    complete
}

impl App {
    pub(super) unsafe fn layout(&mut self) {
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
            let ui = windows_sys::core::w!("Microsoft YaHei UI");
            let fonts = [
                (12, FW_NORMAL, ui),
                (20, FW_SEMIBOLD, ui),
                (16, FW_NORMAL, windows_sys::core::w!("Segoe UI Symbol")),
                (9, FW_NORMAL, ui),
                (11, FW_SEMIBOLD, ui),
                (11, FW_NORMAL, ui),
                (13, FW_SEMIBOLD, ui),
            ]
            .map(|(height, weight, face)| {
                CreateFontW(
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
                    face,
                )
            });
            for item in &self.controls {
                let font = match item.id {
                    ID_VALUE | ID_TARGET | ID_SETTINGS_TITLE => fonts[1],
                    ID_SETTINGS => fonts[2],
                    ID_SELF_LABEL => fonts[3],
                    ID_MINI_LIST => fonts[5],
                    5 | ID_CHANGED_TITLE | ID_MINI_TITLE | ID_SETTINGS_PERCENT => fonts[4],
                    ID_BASIC_TITLE
                    | ID_TRANSPARENCY_TITLE
                    | ID_HOTKEY_TITLE
                    | ID_PRESETS_TITLE
                    | ID_VERSION_TITLE => fonts[6],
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
            for font in std::mem::replace(&mut self.fonts, fonts) {
                if !font.is_null() {
                    DeleteObject(font);
                }
            }
            self.changed_list_dirty = true;
            for id in [ID_SLIDER, ID_MINI_SLIDER, ID_SETTINGS_SLIDER] {
                SendMessageW(
                    self.control(id),
                    TBM_SETTHUMBLENGTH,
                    pixel(32, dpi) as usize,
                    0,
                );
            }
            theme::update_combo_metrics(self.control(ID_WINDOWS), dpi);
            theme::update_combo_metrics(self.control(ID_LANGUAGE), dpi);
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
                let index = self.control_index(id)?;
                (self.controls[index].bounds != Some(bounds)).then_some((index, bounds))
            })
            .collect();
        if !position_controls(&self.controls, &positions) {
            return false;
        }
        for (index, bounds) in positions {
            let control = &mut self.controls[index];
            let previous = control.bounds.replace(bounds);
            if (matches!(control.id, ID_HOTKEY_INPUT | ID_SETTINGS_PERCENT)
                || (ID_PRESET_INPUT..ID_PRESET_INPUT + 5).contains(&control.id))
                && previous.is_none_or(|old| old[2..] != bounds[2..])
            {
                theme::update_input_metrics(control.hwnd);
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
        let root_bounds = [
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
        let buttons = [(ID_PRESET, 5, 136, 24), (ID_RESTORE, 2, 166, 26)]
            .into_iter()
            .flat_map(|(first_id, count, top, height)| {
                let available = content_width - button_gap * (count - 1);
                (0..count).map(move |index| {
                    let left = content_left + index * button_gap + available * index / count;
                    let right = content_left + index * button_gap + available * (index + 1) / count;
                    (
                        first_id + index,
                        [
                            left - button_inset,
                            pixel(top, dpi),
                            right - left + 2 * button_inset,
                            pixel(height, dpi),
                        ],
                    )
                })
            });
        let positioned = self.position_changed_controls(
            root_bounds
                .into_iter()
                .chain(buttons)
                .chain(main_footer_bounds(rect, dpi)),
        );
        let aligned = positioned
            && (!width_changed
                || theme::align_horizontal_trackbar(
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
        let close_to_tray = self.settings.close_to_tray;
        let general_options = GENERAL_OPTIONS
            .into_iter()
            .filter(|&id| id != ID_HIDE_FROM_TASKBAR || close_to_tray);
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
        let [general, transparency, shortcut, presets, about] = panel.sections();
        let inner_width = body_width - 24;
        let percent_width = 50;
        let field_left = if english { 84 } else { 76 };
        let label_width = field_left - 18;
        let enabled_width = if english { 88 } else { 64 };
        let save_width = 52;
        let save_left = body_width - 12 - save_width;
        // 统一设置页右侧操作的可见边缘，给快捷键输入框保留英文组合键所需宽度
        let settings_action_right =
            pixel(save_left, dpi) + pixel(save_width, dpi) - pixel(1, dpi) - 1;
        let positions = [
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
                ID_TRANSPARENCY_TITLE,
                12,
                transparency.header,
                inner_width,
                HEADER_HEIGHT,
            ),
            (
                ID_SETTINGS_SLIDER,
                12,
                transparency.top + 10,
                inner_width - percent_width - 12,
                32,
            ),
            (
                ID_SETTINGS_PERCENT,
                body_width - 12 - percent_width,
                transparency.top + 11,
                percent_width,
                30,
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
            self.autostart_width = theme::checkbox_width(self.control(ID_AUTOSTART), dpi);
        }
        let autostart_width = self.autostart_width.unwrap_or(max_width).min(max_width);
        let options = general_options.enumerate().flat_map(|(index, id)| {
            let top = general.top + 55 + index as i32 * OPTION_PITCH;
            let row = (id, 12, top, inner_width, row_height);
            let info = (id == ID_AUTOSTART).then_some((
                ID_AUTOSTART_INFO,
                12,
                top,
                row_height,
                row_height,
            ));
            std::iter::once(row).chain(info)
        });
        let inputs = (0..5).flat_map(|index| {
            let input_left = 12 + index * (inner_width + 8) / 5;
            let input_right = 12 + (index + 1) * (inner_width + 8) / 5 - 8;
            let width = input_right - input_left;
            [
                (
                    ID_PRESET_LABEL + index,
                    input_left,
                    presets.top + 8,
                    width,
                    18,
                ),
                (
                    ID_PRESET_INPUT + index,
                    input_left,
                    presets.top + 30,
                    width,
                    32,
                ),
            ]
        });
        let body_bounds =
            positions
                .into_iter()
                .chain(options)
                .chain(inputs)
                .map(|(id, x, y, width, height)| {
                    let mut bounds = [
                        pixel(x, dpi),
                        pixel(y, dpi) - scroll_offset,
                        pixel(width, dpi),
                        pixel(height, dpi),
                    ];
                    debug_assert!(settings_body_control(id));
                    match id {
                        ID_HOTKEY_ENABLED => bounds[0] = settings_action_right - bounds[2],
                        ID_SETTINGS_PERCENT => {
                            bounds[0] = settings_action_right + pixel(1, dpi) - bounds[2]
                        }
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

    // 调节页始终隐藏方向切换按钮，标题和按钮使用同一组尺寸与缩放比例
    fn mini_visibility(&self, bounds: RECT, dpi: u32) -> (u8, bool) {
        let width = bounds.right - bounds.left;
        if self.mini_detail.is_none() {
            return (mini_action_stage(width, dpi, self.mini_horizontal), false);
        }
        let min_height = if self.mini_horizontal {
            64
        } else {
            MINI_DETAIL_TITLE_MIN_HEIGHT
        };
        let show_title = bounds.bottom - bounds.top >= pixel(min_height, dpi)
            && width >= pixel(MINI_DETAIL_TITLE_MIN_WIDTH, dpi);
        (0, show_title)
    }

    pub(super) unsafe fn current_mini_visibility(&self) -> (u8, bool) {
        let mut bounds: RECT = zeroed();
        if !self.mini_mode || GetClientRect(self.hwnd, &mut bounds) == 0 {
            return (0, false);
        }
        self.mini_visibility(bounds, GetDpiForWindow(self.hwnd).max(96))
    }

    pub(super) fn mini_mode_button_visible(&self, stage: u8) -> bool {
        !self.settings_page && (!self.mini_mode || stage >= 2)
    }

    pub(super) unsafe fn update_mini_action_visibility(&self, stage: u8) {
        if !self.mini_mode {
            return;
        }
        let detail = self.mini_detail.is_some();
        let mut restore_focus = false;
        for (id, visible) in [
            (ID_MINI_MODE, self.mini_mode_button_visible(stage)),
            (ID_MINI_ORIENTATION, stage >= 1),
            (ID_MINI_BACK, detail),
            (ID_TOPMOST, !detail),
        ] {
            let control = self.control(id);
            restore_focus |= !visible && GetFocus() == control;
            set_control_visible(control, visible);
        }
        if restore_focus && main_window_active(self.hwnd) {
            SetFocus(self.control(if detail { ID_MINI_BACK } else { ID_TOPMOST }));
        }
    }

    pub(super) unsafe fn update_self_slider_visibility(&self, stage: u8) {
        let visible = !self.settings_page && (!self.mini_mode || stage >= 3);
        let slider = self.control(ID_SELF_SLIDER);
        let focused = GetFocus() == slider;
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

    pub(super) fn vertical_mini_bounds(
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
        let footer_top = rect.bottom - gap - side;
        let [mode, orientation, pin, own] = if detail {
            [[0; 4]; 4]
        } else {
            let stage = mini_action_stage(width, dpi, false);
            mini_list_action_bounds(rect, dpi, false, stage)
        };
        let mut pick = [0; 4];
        let mut list = [0; 4];
        let mut open = [0; 4];
        let mut title = [0; 4];
        let mut slider = [0; 4];
        let mut back = [0; 4];
        if detail {
            open = [centered(side), top, side, side];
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
        let (stage, show_title) = self.mini_visibility(rect, dpi);
        set_control_visible(self.control(ID_MINI_TITLE), show_title);
        self.update_mini_action_visibility(stage);
        self.update_self_slider_visibility(stage);
        self.sync_mini_tooltips(stage);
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
}
