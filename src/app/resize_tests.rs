use super::controls::set_control_visible;
use super::layout::{
    horizontal_mini_bounds, main_content_edges, main_footer_bounds, mini_action_stage,
};
use super::messages::window_proc;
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
            assert!(theme::install_trackbar_theme(hwnd, false));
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
            container_mode: None,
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
                            assert!(x >= 0 && y >= 0 && x + w <= width && y + h <= client.bottom);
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
                            (swap, !detail && stage >= 1),
                        ] {
                            if visible {
                                assert!(rect[2] > 0 && rect[3] > 0);
                            } else {
                                assert_eq!(rect, [0; 4]);
                            }
                        }
                        if detail {
                            if horizontal {
                                assert_eq!(slider[0], open[0] + open[2] + gap);
                                assert_eq!(slider[0] + slider[2] + gap, back[0]);
                            } else {
                                assert_eq!(open[0], (width - open[2]) / 2);
                            }
                        } else {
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
                    assert_eq!(flags, crate::ui::redraw::FULL_REPAINT_FLAGS);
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
                    crate::window::container_frame::expand_client(&mut window, 96);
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
            crate::window::container_frame::expand_client(&mut window, 96);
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
        let frame = crate::window::container_frame::ContainerFrame::default();
        let client = RECT {
            left: -640,
            top: 120,
            right: 640,
            bottom: 840,
        };
        let mut window = client;
        crate::window::container_frame::expand_client(&mut window, 96);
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
