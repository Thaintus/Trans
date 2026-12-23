use super::buttons::{draw_button_content, mini_mode_icon};
use super::list::{first_visible_name_end, fit_mini_icon_name, LIST_NAME_CAPACITY};
use super::slider::{draw_trackbar_frame, TrackbarVisual};
use super::*;
use std::sync::Mutex;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetGuiResources, GR_GDIOBJECTS};

// 所有画布均为内存 DIB，不创建窗口或获取桌面 DC
static GDI_TEST_LOCK: Mutex<()> = Mutex::new(());
const SENTINEL: COLORREF = rgb(217, 31, 183);

#[test]
fn first_visible_name_includes_leading_format_marks_in_its_prefix() {
    for (title, end) in [
        ("\u{200E}A", Some(2)),
        ("\u{200B}中", Some(2)),
        ("\u{2800}中", Some(2)),
        ("\u{2800}", None),
        (" \u{2066}😀", Some(4)),
        ("\u{FEFF}\u{E0100}", None),
    ] {
        let text: Vec<_> = title.encode_utf16().collect();
        assert_eq!(first_visible_name_end(&text), end);
    }
}

#[test]
fn widening_mini_name_reveals_each_prefix_before_the_full_name() {
    let _serial = GDI_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    unsafe {
        let canvas = Canvas::new(1, 1, SURFACE);
        for badge_width in [0, 24] {
            for (name, expected) in [
                ("abc", &["", "...", "a...", "ab...", "abc"][..]),
                ("a", &["", "...", "a"][..]),
                ("中文", &["", "...", "中...", "中文"][..]),
                ("😀b", &["", "...", "😀...", "😀b"][..]),
                ("\u{2800}", &[""][..]),
            ] {
                let title: Vec<_> = name.encode_utf16().collect();
                let mut stages = Vec::new();
                for width in 0..=200 {
                    let mut text = [0; LIST_NAME_CAPACITY + 4];
                    text[..title.len()].copy_from_slice(&title);
                    let (end, _) =
                        fit_mini_icon_name(canvas.dc, &mut text, title.len(), width, badge_width);
                    let shown = String::from_utf16(&text[..end]).unwrap();
                    if stages.last() != Some(&shown) {
                        stages.push(shown);
                    }
                }
                assert_eq!(stages, expected);
            }
        }
    }
}

struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    previous_bitmap: HGDIOBJ,
    bits: *mut u32,
    width: i32,
    height: i32,
}

impl Canvas {
    unsafe fn new(width: i32, height: i32, background: COLORREF) -> Self {
        assert!(width > 0 && height > 0);
        let dc = CreateCompatibleDC(null_mut());
        assert!(!dc.is_null(), "CreateCompatibleDC failed");
        let mut canvas = Self {
            dc,
            bitmap: null_mut(),
            previous_bitmap: null_mut(),
            bits: null_mut(),
            width,
            height,
        };
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..zeroed()
            },
            ..zeroed()
        };
        let mut bits = null_mut();
        canvas.bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        assert!(!canvas.bitmap.is_null(), "CreateDIBSection failed");
        assert!(!bits.is_null(), "DIB pixels are missing");
        canvas.bits = bits.cast();
        canvas.previous_bitmap = SelectObject(dc, canvas.bitmap);
        assert!(!canvas.previous_bitmap.is_null(), "SelectObject failed");
        fill(dc, &canvas.rect(), background);
        canvas
    }

    fn rect(&self) -> RECT {
        RECT {
            left: 0,
            top: 0,
            right: self.width,
            bottom: self.height,
        }
    }

    unsafe fn pixels(&self) -> Vec<u32> {
        assert_ne!(GdiFlush(), 0, "GDI drawing did not finish");
        std::slice::from_raw_parts(self.bits, (self.width * self.height) as usize)
            .iter()
            .map(|pixel| pixel & 0x00ff_ffff)
            .collect()
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            if !self.previous_bitmap.is_null() {
                SelectObject(self.dc, self.previous_bitmap);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            DeleteDC(self.dc);
        }
    }
}

unsafe fn title_sample(dpi: u32, title: &str) -> (Canvas, i32) {
    title_sample_with_face(dpi, title, windows_sys::core::w!("Microsoft YaHei UI"))
}

unsafe fn title_sample_with_face(dpi: u32, title: &str, face: *const u16) -> (Canvas, i32) {
    let width = pixels(140, dpi);
    let canvas = Canvas::new(width, pixels(32, dpi), SENTINEL);
    let font = CreateFontW(
        -pixels(20, dpi),
        0,
        0,
        0,
        FW_SEMIBOLD as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_TT_ONLY_PRECIS as u32,
        0,
        CLEARTYPE_QUALITY as u32,
        (DEFAULT_PITCH | FF_DONTCARE) as u32,
        face,
    );
    assert!(!font.is_null());
    let text: Vec<_> = title.encode_utf16().collect();
    let mut size = SIZE::default();
    let previous = SelectObject(canvas.dc, font);
    GetTextExtentPoint32W(canvas.dc, text.as_ptr(), 1, &mut size);
    SelectObject(canvas.dc, previous);
    settings_title::paint(canvas.dc, canvas.rect(), font, &text);
    assert_ne!(DeleteObject(font), 0);
    (canvas, size.cx)
}

#[test]
fn settings_title_ink_stays_aligned_across_dpi_changes() {
    let _serial = GDI_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let _graphics = GdiPlusSession::new().expect("GDI+ startup failed");
    unsafe {
        for dpi in [96, 120, 144, 168, 192, 216, 240, 288, 384, 96] {
            let (canvas, advance) = title_sample(dpi, "设置");
            let mut spans = [(canvas.height, -1); 2];
            for (i, pixel) in canvas.pixels().into_iter().enumerate() {
                // 以主要笔画为准，不把抗锯齿产生的浅色边缘算入高度
                let luminance =
                    54 * (pixel >> 16) + 183 * ((pixel >> 8) & 255) + 19 * (pixel & 255);
                if luminance < 128 * 256 {
                    let x = i as i32 % canvas.width;
                    let y = i as i32 / canvas.width;
                    let span = &mut spans[usize::from(x >= advance)];
                    span.0 = span.0.min(y);
                    span.1 = span.1.max(y);
                }
            }
            let height = spans[0].1 - spans[0].0 + 1;
            assert!(
                height >= pixels(16, dpi) && height <= pixels(21, dpi),
                "{dpi}: {spans:?}"
            );
            assert_eq!(spans[0], spans[1], "{dpi} DPI");
            println!("{dpi} DPI: {spans:?}, height={height}");
        }
    }
}

#[test]
fn settings_title_english_keeps_native_rendering_and_chinese_has_fallback() {
    let _serial = GDI_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    unsafe {
        let english = title_sample(96, "Settings").0.pixels();
        let native = title_sample(96, "设置").0.pixels();
        let latin = windows_sys::core::w!("Arial");
        let substitute = title_sample_with_face(96, "设置", latin).0.pixels();
        assert!(english.iter().any(|&p| p != dib_color(BACKGROUND)));
        assert!(native.iter().any(|&p| p != dib_color(BACKGROUND)));
        let _graphics = GdiPlusSession::new().expect("GDI+ startup failed");
        assert!(english == title_sample(96, "Settings").0.pixels());
        assert!(native != title_sample(96, "设置").0.pixels());
        assert!(substitute == title_sample_with_face(96, "设置", latin).0.pixels());
    }
}

fn dib_color(color: COLORREF) -> u32 {
    ((color & 0xff) << 16) | (color & 0xff00) | ((color >> 16) & 0xff)
}

fn inside(rect: RECT, x: i32, y: i32) -> bool {
    x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
}

fn trackbar_visual(length: i32, dpi: u32, vertical: bool, compact: bool) -> TrackbarVisual {
    let side = pixels(32, dpi);
    let length = pixels(length, dpi);
    let half = pixels(9, dpi);
    let center = length / 3;
    let (client, thumb, channel) = if vertical {
        (
            RECT {
                right: side,
                bottom: length,
                ..unsafe { zeroed() }
            },
            RECT {
                left: side / 2 - half,
                top: center - half,
                right: side / 2 + half,
                bottom: center + half,
            },
            RECT {
                left: 0,
                top: 0,
                right: length - pixels(20, dpi),
                bottom: pixels(4, dpi),
            },
        )
    } else {
        (
            RECT {
                right: length,
                bottom: side,
                ..unsafe { zeroed() }
            },
            RECT {
                left: center - half,
                top: side / 2 - half,
                right: center + half,
                bottom: side / 2 + half,
            },
            RECT {
                left: pixels(10, dpi),
                top: 0,
                right: length - pixels(10, dpi),
                bottom: pixels(4, dpi),
            },
        )
    };
    TrackbarVisual {
        client,
        thumb,
        channel,
        dpi,
        vertical,
        compact,
        enabled: true,
        highlighted: true,
    }
}

#[test]
fn trackbar_resize_replaces_old_thumb_and_background_in_one_buffer() {
    let _serial = GDI_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    unsafe {
        for dpi in [96, 144, 192] {
            for vertical in [false, true] {
                for compact in [false, true] {
                    let canvas = Canvas::new(pixels(240, dpi), pixels(240, dpi), SENTINEL);
                    for length in [220, 80, 150, 220] {
                        let mut visual = trackbar_visual(length, dpi, vertical, compact);
                        visual.enabled = length != 80;
                        let reference = Canvas::new(canvas.width, canvas.height, SENTINEL);
                        assert!(draw_trackbar_frame(reference.dc, visual));
                        {
                            let buffer = PaintBuffer::new(canvas.dc, visual.client)
                                .expect("buffer creation failed");
                            assert!(draw_trackbar_frame(buffer.dc(), visual));
                            assert!(buffer.present(canvas.dc));
                        }
                        let actual = canvas.pixels();
                        let expected = reference.pixels();
                        for y in visual.client.top..visual.client.bottom {
                            for x in visual.client.left..visual.client.right {
                                let index = (y * canvas.width + x) as usize;
                                assert_ne!(
                                    actual[index],
                                    dib_color(SENTINEL),
                                    "unpainted slider pixel"
                                );
                                assert_eq!(
                                    actual[index], expected[index],
                                    "old thumb or channel remained at ({x}, {y})"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn antialiased_layers_match_individual_draws_with_an_offset_origin() {
    let _serial = GDI_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let _graphics = GdiPlusSession::new().expect("GDI+ startup failed");
    unsafe {
        let grouped = Canvas::new(96, 40, SENTINEL);
        let separate = Canvas::new(96, 40, SENTINEL);
        for dc in [grouped.dc, separate.dc] {
            assert_ne!(SetViewportOrgEx(dc, 4, 3, null_mut()), 0);
        }
        let rail = RoundedSurface {
            rect: RECT {
                left: 2,
                top: 15,
                right: 86,
                bottom: 19,
            },
            radius: 2,
            color: TRACK,
            border: None,
        };
        let progress = RoundedSurface {
            rect: RECT {
                right: 53,
                ..rail.rect
            },
            color: ACCENT,
            ..rail
        };
        let thumb = RoundedSurface {
            rect: RECT {
                left: 43,
                top: 7,
                right: 63,
                bottom: 27,
            },
            radius: 10,
            color: SURFACE,
            border: Some((ACCENT, 2)),
        };
        let layers = [rail, progress, RoundedSurface::default(), thumb];
        assert!(draw_surfaces_antialiased(grouped.dc, layers));
        for layer in layers.into_iter().filter(RoundedSurface::visible) {
            assert!(draw_surfaces_antialiased(separate.dc, [layer]));
        }
        assert_eq!(grouped.pixels(), separate.pixels());
    }
}

#[test]
fn trackbar_partial_updates_reconstruct_the_same_complete_frame() {
    let _serial = GDI_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    unsafe {
        for vertical in [false, true] {
            let visual = trackbar_visual(160, 144, vertical, false);
            let reference = Canvas::new(240, 240, SENTINEL);
            let partial = Canvas::new(240, 240, SENTINEL);
            assert!(draw_trackbar_frame(reference.dc, visual));
            let middle = visual.client.right / 2;
            for clip in [
                RECT {
                    right: middle,
                    ..visual.client
                },
                RECT {
                    left: middle,
                    ..visual.client
                },
            ] {
                let _saved = SavedDc::new(partial.dc).expect("SaveDC failed");
                assert_ne!(
                    IntersectClipRect(partial.dc, clip.left, clip.top, clip.right, clip.bottom),
                    ERROR
                );
                let buffer =
                    PaintBuffer::new(partial.dc, visual.client).expect("buffer creation failed");
                assert!(draw_trackbar_frame(buffer.dc(), visual));
                assert!(buffer.present(partial.dc));
            }
            assert_eq!(partial.pixels(), reference.pixels());
        }
    }
}

const BUTTON_STYLES: [(&str, ButtonStyle); 13] = [
    ("picker", ButtonStyle::Picker),
    ("refresh", ButtonStyle::Refresh),
    ("eye", ButtonStyle::NameVisibility),
    ("info", ButtonStyle::Info),
    ("save", ButtonStyle::Save),
    ("topmost", ButtonStyle::Topmost),
    ("mini", ButtonStyle::MiniMode),
    ("mini orientation", ButtonStyle::MiniOrientation),
    ("back", ButtonStyle::Back),
    ("open window", ButtonStyle::OpenWindow),
    ("primary", ButtonStyle::Primary),
    ("secondary", ButtonStyle::Secondary),
    ("settings", ButtonStyle::Icon),
];

#[test]
fn mouse_focus_preserves_button_appearance_and_keyboard_focus_is_visible() {
    let _serial = GDI_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let _graphics = GdiPlusSession::new().expect("GDI+ startup failed");
    let render = |style, selected, state, cues| unsafe {
        let canvas = Canvas::new(32, 32, SENTINEL);
        let item = DRAWITEMSTRUCT {
            CtlType: ODT_BUTTON,
            itemAction: ODA_DRAWENTIRE,
            itemState: state,
            hDC: canvas.dc,
            rcItem: canvas.rect(),
            ..zeroed()
        };
        let previous = BUTTON_FOCUS_CUES.replace(cues);
        draw_button(&item, style, selected);
        BUTTON_FOCUS_CUES.set(previous);
        canvas.pixels()
    };
    for (name, style) in BUTTON_STYLES {
        for selected in [false, true] {
            let idle = render(style, selected, 0, true);
            assert!(
                render(style, selected, ODS_FOCUS, false) == idle,
                "{name}: mouse"
            );
            assert!(
                render(style, selected, ODS_FOCUS | ODS_NOFOCUSRECT, true) == idle,
                "{name}: hidden"
            );
            if !selected {
                assert!(
                    render(style, false, ODS_FOCUS, true) != idle,
                    "{name}: keyboard"
                );
            }
        }
    }
    // 图钉与横竖切换按钮在同一排，键盘聚焦时顶部直线段应同色
    let top_edge = 32 + 16;
    assert_eq!(
        render(ButtonStyle::Topmost, true, ODS_FOCUS, true)[top_edge],
        render(ButtonStyle::MiniOrientation, false, ODS_FOCUS, true)[top_edge]
    );
}

#[test]
fn all_button_styles_match_direct_drawing_after_repeated_resizing() {
    let _serial = GDI_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let _graphics = GdiPlusSession::new().expect("GDI+ startup failed");
    unsafe {
        for (name, style) in BUTTON_STYLES {
            for size in [32, 24, 44, 32] {
                for state in [0, ODS_DISABLED, ODS_SELECTED] {
                    let reference = Canvas::new(80, 72, SENTINEL);
                    let buffered = Canvas::new(80, 72, SENTINEL);
                    let rect = RECT {
                        left: 13,
                        top: 9,
                        right: 13 + size,
                        bottom: 9 + size,
                    };
                    let item = DRAWITEMSTRUCT {
                        CtlType: ODT_BUTTON,
                        itemAction: ODA_DRAWENTIRE,
                        itemState: state,
                        hDC: reference.dc,
                        rcItem: rect,
                        ..zeroed()
                    };
                    assert!(draw_button_content(&item, style, true));
                    let item = DRAWITEMSTRUCT {
                        hDC: buffered.dc,
                        ..item
                    };
                    draw_button(&item, style, true);
                    let expected = reference.pixels();
                    assert_eq!(
                        buffered.pixels(),
                        expected,
                        "{name}, size={size}, state={state}"
                    );
                    let mut ink = 0;
                    for y in 0..reference.height {
                        for x in 0..reference.width {
                            let pixel = expected[(y * reference.width + x) as usize];
                            if inside(rect, x, y) {
                                assert_ne!(
                                    pixel,
                                    dib_color(SENTINEL),
                                    "unpainted {name} at ({x}, {y})"
                                );
                                ink += usize::from(pixel != dib_color(BACKGROUND));
                            } else {
                                assert_eq!(
                                    pixel,
                                    dib_color(SENTINEL),
                                    "{name} painted outside its bounds"
                                );
                            }
                        }
                    }
                    assert!(ink > 0, "{name} disappeared");
                }
            }
        }
    }
}

#[test]
fn partial_button_repaints_reconstruct_the_complete_image() {
    let _serial = GDI_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let _graphics = GdiPlusSession::new().expect("GDI+ startup failed");
    unsafe {
        for style in [
            ButtonStyle::Picker,
            ButtonStyle::Refresh,
            ButtonStyle::Icon,
            ButtonStyle::MiniMode,
        ] {
            let reference = Canvas::new(64, 56, SENTINEL);
            let partial = Canvas::new(64, 56, SENTINEL);
            let rect = RECT {
                left: 11,
                top: 7,
                right: 43,
                bottom: 39,
            };
            let item = DRAWITEMSTRUCT {
                CtlType: ODT_BUTTON,
                itemAction: ODA_DRAWENTIRE,
                hDC: reference.dc,
                rcItem: rect,
                ..zeroed()
            };
            draw_button(&item, style, false);
            let item = DRAWITEMSTRUCT {
                hDC: partial.dc,
                ..item
            };
            for clip in [RECT { right: 27, ..rect }, RECT { left: 27, ..rect }] {
                let _saved = SavedDc::new(partial.dc).expect("SaveDC failed");
                assert_ne!(
                    IntersectClipRect(partial.dc, clip.left, clip.top, clip.right, clip.bottom),
                    ERROR
                );
                draw_button(&item, style, false);
            }
            assert_eq!(partial.pixels(), reference.pixels());
        }
    }
}

#[test]
fn scrollbar_matches_direct_drawing_in_an_offset_gutter() {
    let _serial = GDI_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let _graphics = GdiPlusSession::new().expect("GDI+ startup failed");
    unsafe {
        let reference = Canvas::new(96, 120, SENTINEL);
        let partial = Canvas::new(96, 120, SENTINEL);
        let gutter = RECT {
            left: 70,
            top: 9,
            right: 88,
            bottom: 109,
        };
        let buffer = PaintBuffer::new(partial.dc, gutter).expect("buffer creation failed");
        for dc in [reference.dc, buffer.dc()] {
            fill(dc, &gutter, BACKGROUND);
            draw_scrollbar(dc, inset(gutter, 2), 24, 46, 144, true, true);
        }
        assert!(buffer.present(partial.dc));
        assert_eq!(partial.pixels(), reference.pixels());
    }
}

#[test]
fn paint_buffer_preserves_client_clip_with_nonzero_dirty_origin() {
    let _serial = GDI_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    unsafe {
        let canvas = Canvas::new(64, 48, SENTINEL);
        let dirty = RECT {
            left: 7,
            top: 5,
            right: 57,
            bottom: 43,
        };
        let client = RECT {
            left: 12,
            top: 13,
            right: 52,
            bottom: 38,
        };
        let marker = RECT {
            left: 10,
            top: 7,
            right: 20,
            bottom: 11,
        };
        let _saved = SavedDc::new(canvas.dc).expect("SaveDC failed");
        assert_ne!(
            ExcludeClipRect(
                canvas.dc,
                client.left,
                client.top,
                client.right,
                client.bottom
            ),
            ERROR
        );
        {
            let buffer = PaintBuffer::new(canvas.dc, dirty).expect("buffer creation failed");
            fill(buffer.dc(), &dirty, BACKGROUND);
            fill(buffer.dc(), &marker, ACCENT);
            assert!(buffer.present(canvas.dc));
        }
        assert_eq!(
            GetCurrentObject(canvas.dc, OBJ_BITMAP as u32),
            canvas.bitmap
        );
        let pixels = canvas.pixels();
        for y in 0..canvas.height {
            for x in 0..canvas.width {
                let expected = if !inside(dirty, x, y) || inside(client, x, y) {
                    SENTINEL
                } else if inside(marker, x, y) {
                    ACCENT
                } else {
                    BACKGROUND
                };
                assert_eq!(
                    pixels[(y * canvas.width + x) as usize],
                    dib_color(expected),
                    "at ({x}, {y})"
                );
            }
        }
    }
}

#[test]
fn paint_buffer_resize_sequence_repaints_edges_and_releases_gdi_objects() {
    let _serial = GDI_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    unsafe {
        let canvas = Canvas::new(80, 60, SENTINEL);
        // 预热兼容位图路径后再检查重复扩缩时的资源数
        drop(PaintBuffer::new(canvas.dc, canvas.rect()).expect("buffer creation failed"));
        assert_ne!(GdiFlush(), 0);
        let baseline = GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS);
        assert!(baseline > 0, "GDI resource query failed");
        for &(width, height) in [(72, 52), (24, 20), (61, 43), (38, 29)]
            .iter()
            .cycle()
            .take(32)
        {
            fill(canvas.dc, &canvas.rect(), SENTINEL);
            let bounds = RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            };
            {
                let buffer = PaintBuffer::new(canvas.dc, bounds).expect("buffer creation failed");
                fill(buffer.dc(), &bounds, BACKGROUND);
                fill(
                    buffer.dc(),
                    &RECT {
                        left: width - 1,
                        ..bounds
                    },
                    ACCENT,
                );
                fill(
                    buffer.dc(),
                    &RECT {
                        top: height - 1,
                        ..bounds
                    },
                    TEXT,
                );
                assert!(buffer.present(canvas.dc));
            }
            let pixels = canvas.pixels();
            for y in 0..canvas.height {
                for x in 0..canvas.width {
                    let expected = if !inside(bounds, x, y) {
                        SENTINEL
                    } else if y == height - 1 {
                        TEXT
                    } else if x == width - 1 {
                        ACCENT
                    } else {
                        BACKGROUND
                    };
                    assert_eq!(
                        pixels[(y * canvas.width + x) as usize],
                        dib_color(expected),
                        "size {width}x{height}, at ({x}, {y})"
                    );
                }
            }
        }
        assert_eq!(
            GetCurrentObject(canvas.dc, OBJ_BITMAP as u32),
            canvas.bitmap
        );
        assert_eq!(
            GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS),
            baseline,
            "repeated buffer allocation leaked GDI objects"
        );
    }
}

#[test]
fn mini_toolbar_icons_are_distinct_in_both_renderers() {
    let _serial = GDI_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    for antialiased in [false, true] {
        let _graphics = antialiased.then(|| GdiPlusSession::new().expect("GDI+ startup failed"));
        for dpi in [96, 120, 144, 168, 192] {
            let face = if dpi == 120 || dpi == 168 {
                HOVER
            } else {
                BACKGROUND
            };
            let mut rendered = Vec::new();
            for expand in [None, Some(true), Some(false)] {
                unsafe {
                    let canvas = Canvas::new(40, 40, face);
                    match expand {
                        None => crate::ui::mini_orientation_icon::draw(
                            canvas.dc,
                            canvas.rect(),
                            dpi,
                            TEXT,
                            face,
                        ),
                        Some(expand) => mini_mode_icon(canvas.dc, canvas.rect(), dpi, TEXT, expand),
                    }
                    let pixels = canvas.pixels();
                    let mut ink = pixels
                        .iter()
                        .copied()
                        .filter(|&pixel| pixel != dib_color(face));
                    assert!(ink.clone().next().is_some());
                    if expand.is_none() && face == HOVER {
                        assert!(!pixels.contains(&dib_color(BACKGROUND)));
                    }
                    assert_eq!(
                        ink.any(|pixel| pixel != dib_color(TEXT)),
                        expand.is_none() || antialiased
                    );
                    assert!(
                        !rendered.contains(&pixels),
                        "identical toolbar icons at {dpi} DPI"
                    );
                    rendered.push(pixels);
                }
            }
        }
    }
}

#[test]
fn caption_icons_match_when_buffer_origin_is_nonzero() {
    let _serial = GDI_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let _graphics = GdiPlusSession::new().expect("GDI+ startup failed");
    unsafe {
        let rect = RECT {
            left: 17,
            top: 11,
            right: 49,
            bottom: 43,
        };
        for dpi in [96, 144, 192] {
            for close in [false, true] {
                let reference = Canvas::new(64, 56, BACKGROUND);
                let buffered = Canvas::new(64, 56, BACKGROUND);
                assert!(draw_caption_button_icon(
                    reference.dc,
                    rect,
                    dpi,
                    TEXT,
                    close
                ));
                {
                    let buffer =
                        PaintBuffer::new(buffered.dc, rect).expect("buffer creation failed");
                    fill(buffer.dc(), &rect, BACKGROUND);
                    assert!(draw_caption_button_icon(
                        buffer.dc(),
                        rect,
                        dpi,
                        TEXT,
                        close
                    ));
                    assert!(buffer.present(buffered.dc));
                }
                let expected = reference.pixels();
                assert!(
                    expected.iter().any(|&pixel| pixel != dib_color(BACKGROUND)),
                    "the reference icon is empty"
                );
                assert_eq!(buffered.pixels(), expected, "dpi={dpi}, close={close}");
            }
        }
    }
}

#[test]
fn caption_icon_partial_clip_preserves_pixels_outside_clip() {
    let _serial = GDI_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let _graphics = GdiPlusSession::new().expect("GDI+ startup failed");
    unsafe {
        let reference = Canvas::new(64, 48, BACKGROUND);
        let clipped = Canvas::new(64, 48, BACKGROUND);
        let rect = RECT {
            left: 20,
            top: 8,
            right: 44,
            bottom: 32,
        };
        let clip = RECT { right: 32, ..rect };
        assert!(draw_caption_button_icon(
            reference.dc,
            rect,
            144,
            TEXT,
            true
        ));
        {
            let _saved = SavedDc::new(clipped.dc).expect("SaveDC failed");
            assert_ne!(
                IntersectClipRect(clipped.dc, clip.left, clip.top, clip.right, clip.bottom),
                ERROR
            );
            assert!(draw_caption_button_icon(clipped.dc, rect, 144, TEXT, true));
        }
        let reference_pixels = reference.pixels();
        let clipped_pixels = clipped.pixels();
        let mut visible_ink = 0;
        for y in 0..clipped.height {
            for x in 0..clipped.width {
                let index = (y * clipped.width + x) as usize;
                let expected = if inside(clip, x, y) {
                    reference_pixels[index]
                } else {
                    dib_color(BACKGROUND)
                };
                visible_ink += usize::from(expected != dib_color(BACKGROUND));
                assert_eq!(clipped_pixels[index], expected, "at ({x}, {y})");
            }
        }
        assert!(visible_ink > 0, "the clipped icon is empty");
    }
}
