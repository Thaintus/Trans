use super::checkbox::{checkbox_metrics, row_glyph};
use super::*;

unsafe fn back_icon(hdc: HDC, rect: RECT, dpi: u32, color: COLORREF) {
    if back_icon_antialiased(hdc, rect, dpi, color) {
        return;
    }
    let cx = (rect.left + rect.right) / 2;
    let cy = (rect.top + rect.bottom) / 2;
    let arrow = [
        POINT {
            x: cx,
            y: cy - pixels(5, dpi),
        },
        POINT {
            x: cx - pixels(5, dpi),
            y: cy,
        },
        POINT {
            x: cx,
            y: cy + pixels(5, dpi),
        },
    ];
    let brush = LOGBRUSH {
        lbStyle: BS_SOLID,
        lbColor: color,
        lbHatch: 0,
    };
    let stroke = ((dpi.max(96) as u64 * 3 + 96) / 192) as u32;
    let pen = ExtCreatePen(
        (PS_GEOMETRIC | PS_SOLID | PS_ENDCAP_ROUND | PS_JOIN_ROUND) as u32,
        stroke,
        &brush,
        0,
        null(),
    );
    if pen.is_null() {
        return;
    }
    let previous = SelectObject(hdc, pen);
    Polyline(hdc, arrow.as_ptr(), arrow.len() as i32);
    MoveToEx(hdc, cx - pixels(5, dpi), cy, null_mut());
    LineTo(hdc, cx + pixels(6, dpi), cy);
    SelectObject(hdc, previous);
    DeleteObject(pen);
}

unsafe fn back_icon_antialiased(hdc: HDC, rect: RECT, dpi: u32, color: COLORREF) -> bool {
    let scale = dpi.max(96) as f32 / 96.0;
    scaled_icon_path_antialiased(
        hdc,
        rect,
        color,
        scale,
        1.5 * scale,
        |path, cx, cy, scale| {
            let arrow = [
                gdip::PointF {
                    X: cx,
                    Y: cy - 5.0 * scale,
                },
                gdip::PointF {
                    X: cx - 5.0 * scale,
                    Y: cy,
                },
                gdip::PointF {
                    X: cx,
                    Y: cy + 5.0 * scale,
                },
            ];
            gdip::GdipAddPathLine2(path, arrow.as_ptr(), arrow.len() as i32) == gdip::Ok
                && gdip::GdipStartPathFigure(path) == gdip::Ok
                && gdip::GdipAddPathLine(path, cx - 5.0 * scale, cy, cx + 6.0 * scale, cy)
                    == gdip::Ok
        },
    )
}

unsafe fn icon_path_antialiased(
    hdc: HDC,
    rect: RECT,
    dpi: u32,
    color: COLORREF,
    build: impl FnOnce(*mut gdip::GpPath, f32, f32, f32) -> bool,
) -> bool {
    let scale = 18.0 * dpi.max(96) as f32 / (96.0 * 24.0);
    scaled_icon_path_antialiased(hdc, rect, color, scale, 2.0 * scale, build)
}

unsafe fn scaled_icon_path_antialiased(
    hdc: HDC,
    rect: RECT,
    color: COLORREF,
    scale: f32,
    stroke: f32,
    build: impl FnOnce(*mut gdip::GpPath, f32, f32, f32) -> bool,
) -> bool {
    scaled_icon_path_antialiased_with_fill(hdc, rect, color, scale, stroke, false, build)
}

unsafe fn scaled_icon_path_antialiased_with_fill(
    hdc: HDC,
    rect: RECT,
    color: COLORREF,
    scale: f32,
    stroke: f32,
    filled: bool,
    build: impl FnOnce(*mut gdip::GpPath, f32, f32, f32) -> bool,
) -> bool {
    if !GDIPLUS_READY.with(Cell::get) {
        return false;
    }
    let mut corners = [
        POINT {
            x: rect.left,
            y: rect.top,
        },
        POINT {
            x: rect.right,
            y: rect.bottom,
        },
    ];
    if LPtoDP(hdc, corners.as_mut_ptr(), corners.len() as i32) == 0 {
        return false;
    }
    let Some(_saved) = SavedDc::new(hdc) else {
        return false;
    };
    if SetWindowOrgEx(hdc, 0, 0, null_mut()) == 0 || SetViewportOrgEx(hdc, 0, 0, null_mut()) == 0 {
        return false;
    }
    let Some(graphics) = GdiPlusGraphics::new(hdc) else {
        return false;
    };
    let Some(path) = GdiPlusPath::new() else {
        return false;
    };
    let cx = (corners[0].x as f32 + corners[1].x as f32) / 2.0;
    let cy = (corners[0].y as f32 + corners[1].y as f32) / 2.0;
    let Some(pen) = GdiPlusPen::new(color, stroke) else {
        return false;
    };
    gdip::GdipSetPenStartCap(pen.0, gdip::LineCapRound) == gdip::Ok
        && gdip::GdipSetPenEndCap(pen.0, gdip::LineCapRound) == gdip::Ok
        && gdip::GdipSetPenLineJoin(pen.0, gdip::LineJoinRound) == gdip::Ok
        && build(path.0, cx, cy, scale)
        && (!filled || {
            let Some(brush) = GdiPlusBrush::new(color) else {
                return false;
            };
            gdip::GdipFillPath(graphics.0, brush.0.cast(), path.0) == gdip::Ok
        })
        && gdip::GdipDrawPath(graphics.0, pen.0, path.0) == gdip::Ok
        && gdip::GdipFlush(graphics.0, gdip::FlushIntentionSync) == gdip::Ok
}

pub(crate) unsafe fn draw_caption_button_icon(
    dc: HDC,
    rect: RECT,
    dpi: u32,
    color: COLORREF,
    close: bool,
) -> bool {
    let scale = dpi.max(96) as f32 / 96.0;
    scaled_icon_path_antialiased(dc, rect, color, scale, scale, |path, cx, cy, scale| {
        let half = 4.5 * scale;
        if close {
            gdip::GdipAddPathLine(path, cx - half, cy - half, cx + half, cy + half) == gdip::Ok
                && gdip::GdipStartPathFigure(path) == gdip::Ok
                && gdip::GdipAddPathLine(path, cx + half, cy - half, cx - half, cy + half)
                    == gdip::Ok
        } else {
            gdip::GdipAddPathLine(path, cx - half, cy, cx + half, cy) == gdip::Ok
        }
    })
}

fn gear_points(cx: f32, cy: f32, scale: f32) -> [gdip::PointF; 36] {
    std::array::from_fn(|index| {
        let tooth = index / 6;
        let step = index % 6;
        let angle = (tooth as f32 * 60.0 - 90.0
            + [-30.0_f32, -17.0, -12.0, 12.0, 17.0, 30.0][step])
            .to_radians();
        let radius = if step == 2 || step == 3 { 10.5 } else { 7.8 };
        let (sin, cos) = angle.sin_cos();
        gdip::PointF {
            X: cx + cos * radius * scale,
            Y: cy + sin * radius * scale,
        }
    })
}

unsafe fn settings_icon(hdc: HDC, rect: RECT, dpi: u32, color: COLORREF) {
    if icon_path_antialiased(hdc, rect, dpi, color, |path, cx, cy, scale| {
        let points = gear_points(cx, cy, scale);
        gdip::GdipAddPathLine2(path, points.as_ptr(), points.len() as i32) == gdip::Ok
            && gdip::GdipClosePathFigure(path) == gdip::Ok
            && gdip::GdipStartPathFigure(path) == gdip::Ok
            && gdip::GdipAddPathEllipse(
                path,
                cx - 3.2 * scale,
                cy - 3.2 * scale,
                6.4 * scale,
                6.4 * scale,
            ) == gdip::Ok
    }) {
        return;
    }
    let cx = (rect.left as f32 + rect.right as f32) / 2.0;
    let cy = (rect.top as f32 + rect.bottom as f32) / 2.0;
    let scale = 18.0 * dpi.max(96) as f32 / (96.0 * 24.0);
    let points = gear_points(cx, cy, scale).map(|point| POINT {
        x: point.X.round() as i32,
        y: point.Y.round() as i32,
    });
    let brush = LOGBRUSH {
        lbStyle: BS_SOLID,
        lbColor: color,
        lbHatch: 0,
    };
    let stroke = ((dpi.max(96) as u64 * 3 + 96) / 192) as u32;
    let pen = ExtCreatePen(
        (PS_GEOMETRIC | PS_SOLID | PS_ENDCAP_ROUND | PS_JOIN_ROUND) as u32,
        stroke,
        &brush,
        0,
        null(),
    );
    if pen.is_null() {
        return;
    }
    let previous_pen = SelectObject(hdc, pen);
    let previous_brush = SelectObject(hdc, GetStockObject(NULL_BRUSH));
    Polygon(hdc, points.as_ptr(), points.len() as i32);
    let hole = 3.2 * scale;
    Ellipse(
        hdc,
        (cx - hole).round() as i32,
        (cy - hole).round() as i32,
        (cx + hole).round() as i32,
        (cy + hole).round() as i32,
    );
    SelectObject(hdc, previous_brush);
    SelectObject(hdc, previous_pen);
    DeleteObject(pen);
}

// 图形改编自 Lucide focus，许可见 assets/lucide/focus-LICENSE.txt
unsafe fn picker_icon(hdc: HDC, rect: RECT, dpi: u32, color: COLORREF) {
    if !picker_icon_antialiased(hdc, rect, dpi, color) {
        picker_icon_gdi(hdc, rect, dpi, color);
    }
}

unsafe fn picker_icon_antialiased(hdc: HDC, rect: RECT, dpi: u32, color: COLORREF) -> bool {
    icon_path_antialiased(hdc, rect, dpi, color, |path, cx, cy, scale| {
        let point = |x: f32, y: f32, quarter: usize| {
            let (x, y) = match quarter {
                1 => (24.0 - y, x),
                2 => (24.0 - x, 24.0 - y),
                3 => (y, 24.0 - x),
                _ => (x, y),
            };
            gdip::PointF {
                X: cx + (x - 12.0) * scale,
                Y: cy + (y - 12.0) * scale,
            }
        };
        for quarter in 0..4 {
            let start = point(3.0, 7.0, quarter);
            let corner = point(3.0, 5.0, quarter);
            let control1 = point(3.0, 5.0 - 2.0 * 0.552_284_8, quarter);
            let control2 = point(5.0 - 2.0 * 0.552_284_8, 3.0, quarter);
            let curve_end = point(5.0, 3.0, quarter);
            let end = point(7.0, 3.0, quarter);
            if gdip::GdipStartPathFigure(path) != gdip::Ok
                || gdip::GdipAddPathLine(path, start.X, start.Y, corner.X, corner.Y) != gdip::Ok
                || gdip::GdipAddPathBezier(
                    path,
                    corner.X,
                    corner.Y,
                    control1.X,
                    control1.Y,
                    control2.X,
                    control2.Y,
                    curve_end.X,
                    curve_end.Y,
                ) != gdip::Ok
                || gdip::GdipAddPathLine(path, curve_end.X, curve_end.Y, end.X, end.Y) != gdip::Ok
            {
                return false;
            }
        }
        gdip::GdipStartPathFigure(path) == gdip::Ok
            && gdip::GdipAddPathEllipse(
                path,
                cx - 3.0 * scale,
                cy - 3.0 * scale,
                6.0 * scale,
                6.0 * scale,
            ) == gdip::Ok
    })
}

unsafe fn picker_icon_gdi(hdc: HDC, rect: RECT, dpi: u32, color: COLORREF) {
    let cx = (rect.left as f64 + rect.right as f64) / 2.0;
    let cy = (rect.top as f64 + rect.bottom as f64) / 2.0;
    let scale = 18.0 * dpi.max(96) as f64 / (96.0 * 24.0);
    let point = |x: f64, y: f64, quarter: usize| {
        let (x, y) = match quarter {
            1 => (24.0 - y, x),
            2 => (24.0 - x, 24.0 - y),
            3 => (y, 24.0 - x),
            _ => (x, y),
        };
        POINT {
            x: (cx + (x - 12.0) * scale).round() as i32,
            y: (cy + (y - 12.0) * scale).round() as i32,
        }
    };
    let brush = LOGBRUSH {
        lbStyle: BS_SOLID,
        lbColor: color,
        lbHatch: 0,
    };
    let stroke = ((dpi.max(96) as u64 * 3 + 96) / 192) as u32;
    let pen = ExtCreatePen(
        (PS_GEOMETRIC | PS_SOLID | PS_ENDCAP_ROUND | PS_JOIN_ROUND) as u32,
        stroke,
        &brush,
        0,
        null(),
    );
    if pen.is_null() {
        return;
    }
    let previous_pen = SelectObject(hdc, pen);
    let previous_brush = SelectObject(hdc, GetStockObject(NULL_BRUSH));
    if BeginPath(hdc) != 0 {
        let tangent = 0.552_284_749_830_793_6;
        let mut complete = true;
        for quarter in 0..4 {
            let start = point(3.0, 7.0, quarter);
            let corner = point(3.0, 5.0, quarter);
            let end = point(7.0, 3.0, quarter);
            let curve = [
                point(3.0, 5.0 - 2.0 * tangent, quarter),
                point(5.0 - 2.0 * tangent, 3.0, quarter),
                point(5.0, 3.0, quarter),
            ];
            complete &= MoveToEx(hdc, start.x, start.y, null_mut()) != 0;
            complete &= LineTo(hdc, corner.x, corner.y) != 0;
            complete &= PolyBezierTo(hdc, curve.as_ptr(), curve.len() as u32) != 0;
            complete &= LineTo(hdc, end.x, end.y) != 0;
        }
        let start = point(15.0, 12.0, 0);
        complete &= MoveToEx(hdc, start.x, start.y, null_mut()) != 0;
        for quarter in 0..4 {
            let curve = [
                point(15.0, 12.0 + 3.0 * tangent, quarter),
                point(12.0 + 3.0 * tangent, 15.0, quarter),
                point(12.0, 15.0, quarter),
            ];
            complete &= PolyBezierTo(hdc, curve.as_ptr(), curve.len() as u32) != 0;
        }
        complete &= CloseFigure(hdc) != 0;
        if complete && EndPath(hdc) != 0 {
            if StrokePath(hdc) == 0 {
                AbortPath(hdc);
            }
        } else {
            AbortPath(hdc);
        }
    }
    SelectObject(hdc, previous_brush);
    SelectObject(hdc, previous_pen);
    DeleteObject(pen);
}

// 图形改编自 Lucide rotate-cw，原始路径和许可见 assets/lucide/rotate-cw.svg 与对应 LICENSE
unsafe fn refresh_icon(hdc: HDC, rect: RECT, dpi: u32, color: COLORREF) {
    if !refresh_icon_antialiased(hdc, rect, dpi, color) {
        refresh_icon_gdi(hdc, rect, dpi, color);
    }
}

unsafe fn refresh_icon_antialiased(hdc: HDC, rect: RECT, dpi: u32, color: COLORREF) -> bool {
    icon_path_antialiased(hdc, rect, dpi, color, |path, cx, cy, scale| {
        let point = |x: f32, y: f32| gdip::PointF {
            X: cx + (x - 12.0) * scale,
            Y: cy + (y - 12.0) * scale,
        };
        // 保留路径和描边的亚像素精度，避免小尺寸圆弧先取整后出现锯齿
        let tangent = 9.0 * 0.552_284_8;
        let curve = [
            point(21.0, 12.0),
            point(21.0, 12.0 + tangent),
            point(12.0 + tangent, 21.0),
            point(12.0, 21.0),
            point(12.0 - tangent, 21.0),
            point(3.0, 12.0 + tangent),
            point(3.0, 12.0),
            point(3.0, 12.0 - tangent),
            point(12.0 - tangent, 3.0),
            point(12.0, 3.0),
            point(14.52, 3.0),
            point(16.93, 4.0),
            point(18.74, 5.74),
        ];
        let arrow_start = point(21.0, 3.0);
        let arrow_tip = point(21.0, 8.0);
        let arrow_end = point(16.0, 8.0);
        let curve_end = curve[curve.len() - 1];
        gdip::GdipAddPathBeziers(path, curve.as_ptr(), curve.len() as i32) == gdip::Ok
            && gdip::GdipAddPathLine(path, curve_end.X, curve_end.Y, arrow_tip.X, arrow_tip.Y)
                == gdip::Ok
            && gdip::GdipStartPathFigure(path) == gdip::Ok
            && gdip::GdipAddPathLine(path, arrow_start.X, arrow_start.Y, arrow_tip.X, arrow_tip.Y)
                == gdip::Ok
            && gdip::GdipAddPathLine(path, arrow_tip.X, arrow_tip.Y, arrow_end.X, arrow_end.Y)
                == gdip::Ok
    })
}

unsafe fn refresh_icon_gdi(hdc: HDC, rect: RECT, dpi: u32, color: COLORREF) {
    let cx = (rect.left as f64 + rect.right as f64) / 2.0;
    let cy = (rect.top as f64 + rect.bottom as f64) / 2.0;
    let scale = 18.0 * dpi.max(96) as f64 / (96.0 * 24.0);
    let point = |x: f64, y: f64| POINT {
        x: (cx + (x - 12.0) * scale).round() as i32,
        y: (cy + (y - 12.0) * scale).round() as i32,
    };
    let brush = LOGBRUSH {
        lbStyle: BS_SOLID,
        lbColor: color,
        lbHatch: 0,
    };
    let stroke = ((dpi.max(96) as u64 * 3 + 96) / 192) as u32;
    let pen = ExtCreatePen(
        (PS_GEOMETRIC | PS_SOLID | PS_ENDCAP_ROUND | PS_JOIN_ROUND) as u32,
        stroke,
        &brush,
        0,
        null(),
    );
    if pen.is_null() {
        return;
    }
    let previous_pen = SelectObject(hdc, pen);
    let previous_brush = SelectObject(hdc, GetStockObject(NULL_BRUSH));
    if BeginPath(hdc) != 0 {
        let mut complete = true;
        let start = point(21.0, 12.0);
        let tangent = 9.0 * 0.552_284_749_830_793_6;
        let curve = [
            point(21.0, 12.0 + tangent),
            point(12.0 + tangent, 21.0),
            point(12.0, 21.0),
            point(12.0 - tangent, 21.0),
            point(3.0, 12.0 + tangent),
            point(3.0, 12.0),
            point(3.0, 12.0 - tangent),
            point(12.0 - tangent, 3.0),
            point(12.0, 3.0),
            point(14.52, 3.0),
            point(16.93, 4.0),
            point(18.74, 5.74),
        ];
        complete &= MoveToEx(hdc, start.x, start.y, null_mut()) != 0;
        complete &= PolyBezierTo(hdc, curve.as_ptr(), curve.len() as u32) != 0;
        let arrow_start = point(21.0, 3.0);
        let arrow_tip = point(21.0, 8.0);
        let arrow_end = point(16.0, 8.0);
        complete &= LineTo(hdc, arrow_tip.x, arrow_tip.y) != 0;
        complete &= MoveToEx(hdc, arrow_start.x, arrow_start.y, null_mut()) != 0;
        complete &= LineTo(hdc, arrow_tip.x, arrow_tip.y) != 0;
        complete &= LineTo(hdc, arrow_end.x, arrow_end.y) != 0;
        if complete && EndPath(hdc) != 0 {
            if StrokePath(hdc) == 0 {
                AbortPath(hdc);
            }
        } else {
            AbortPath(hdc);
        }
    }
    SelectObject(hdc, previous_brush);
    SelectObject(hdc, previous_pen);
    DeleteObject(pen);
}

pub unsafe fn draw_button(item: &DRAWITEMSTRUCT, style: ButtonStyle, selected: bool) {
    if let Some(buffer) = PaintBuffer::new(item.hDC, item.rcItem) {
        let buffered_item = DRAWITEMSTRUCT {
            hDC: buffer.dc(),
            ..*item
        };
        if draw_button_content(&buffered_item, style, selected) && buffer.present(item.hDC) {
            return;
        }
    }
    draw_button_content(item, style, selected);
}

unsafe fn name_visibility_icon(dc: HDC, rect: RECT, dpi: u32, color: COLORREF, visible: bool) {
    let scale = 16.0 * dpi.max(96) as f32 / (96.0 * 24.0);
    if scaled_icon_path_antialiased(
        dc,
        rect,
        color,
        scale,
        2.0 * scale,
        |path, cx, cy, scale| {
            for direction in [-1.0, 1.0] {
                if gdip::GdipStartPathFigure(path) != gdip::Ok
                    || gdip::GdipAddPathBezier(
                        path,
                        cx - 10.0 * scale,
                        cy,
                        cx - 5.0 * scale,
                        cy + direction * 8.0 * scale,
                        cx + 5.0 * scale,
                        cy + direction * 8.0 * scale,
                        cx + 10.0 * scale,
                        cy,
                    ) != gdip::Ok
                {
                    return false;
                }
            }
            if gdip::GdipStartPathFigure(path) != gdip::Ok {
                return false;
            }
            if visible {
                gdip::GdipAddPathEllipse(
                    path,
                    cx - 3.0 * scale,
                    cy - 3.0 * scale,
                    6.0 * scale,
                    6.0 * scale,
                ) == gdip::Ok
            } else {
                gdip::GdipAddPathLine(
                    path,
                    cx - 9.0 * scale,
                    cy - 9.0 * scale,
                    cx + 9.0 * scale,
                    cy + 9.0 * scale,
                ) == gdip::Ok
            }
        },
    ) {
        return;
    }
    let Some(saved) = SavedDc::new(dc) else {
        return;
    };
    let cx = (rect.left + rect.right) as f32 / 2.0;
    let cy = (rect.top + rect.bottom) as f32 / 2.0;
    let pen = CreatePen(PS_SOLID, (2.0 * scale).round().max(1.0) as i32, color);
    if pen.is_null() {
        return;
    }
    SelectObject(dc, pen);
    SelectObject(dc, GetStockObject(NULL_BRUSH));
    let point = |x: f32, y: f32| POINT {
        x: (cx + x * scale).round() as i32,
        y: (cy + y * scale).round() as i32,
    };
    for direction in [-1.0, 1.0] {
        let curve = [
            point(-10.0, 0.0),
            point(-5.0, direction * 8.0),
            point(5.0, direction * 8.0),
            point(10.0, 0.0),
        ];
        PolyBezier(dc, curve.as_ptr(), curve.len() as u32);
    }
    if visible {
        let first = point(-3.0, -3.0);
        let last = point(3.0, 3.0);
        Ellipse(dc, first.x, first.y, last.x, last.y);
    } else {
        let first = point(-9.0, -9.0);
        let last = point(9.0, 9.0);
        MoveToEx(dc, first.x, first.y, null_mut());
        LineTo(dc, last.x, last.y);
    }
    drop(saved);
    DeleteObject(pen);
}

unsafe fn open_window_icon(dc: HDC, rect: RECT, dpi: u32, color: COLORREF) {
    let lines: [&[(f32, f32)]; 3] = [
        &[
            (-1.5, -5.5),
            (-5.5, -5.5),
            (-5.5, 5.5),
            (5.5, 5.5),
            (5.5, 1.5),
        ],
        &[(-0.5, 0.5), (6.0, -6.0)],
        &[(1.5, -6.0), (6.0, -6.0), (6.0, -1.5)],
    ];
    draw_icon_lines(dc, rect, dpi, color, &lines);
}

unsafe fn draw_icon_lines(dc: HDC, rect: RECT, dpi: u32, color: COLORREF, lines: &[&[(f32, f32)]]) {
    let scale = dpi.max(96) as f32 / 96.0;
    let stroke = 1.5 * scale;
    if scaled_icon_path_antialiased(dc, rect, color, scale, stroke, |path, cx, cy, scale| {
        for line in lines {
            if gdip::GdipStartPathFigure(path) != gdip::Ok {
                return false;
            }
            for pair in line.windows(2) {
                if gdip::GdipAddPathLine(
                    path,
                    cx + pair[0].0 * scale,
                    cy + pair[0].1 * scale,
                    cx + pair[1].0 * scale,
                    cy + pair[1].1 * scale,
                ) != gdip::Ok
                {
                    return false;
                }
            }
        }
        true
    }) {
        return;
    }
    let Some(saved) = SavedDc::new(dc) else {
        return;
    };
    let cx = (rect.left + rect.right) as f32 / 2.0;
    let cy = (rect.top + rect.bottom) as f32 / 2.0;
    let pen = CreatePen(PS_SOLID, stroke.round().max(1.0) as i32, color);
    if pen.is_null() {
        return;
    }
    SelectObject(dc, pen);
    let point = |&(x, y): &(f32, f32)| POINT {
        x: (cx + x * scale).round() as i32,
        y: (cy + y * scale).round() as i32,
    };
    for line in lines {
        let mut points = line.iter().map(point);
        if let Some(start) = points.next() {
            MoveToEx(dc, start.x, start.y, null_mut());
            for end in points {
                LineTo(dc, end.x, end.y);
            }
        }
    }
    drop(saved);
    DeleteObject(pen);
}

pub(super) unsafe fn mini_mode_icon(dc: HDC, rect: RECT, dpi: u32, color: COLORREF, expand: bool) {
    let (tip, tail, wing, scale) = if expand {
        (8.0, 2.0, 3.0, 11.0 / 16.0)
    } else {
        (2.0, 8.0, 7.0, 18.0 / 24.0)
    };
    let (tip, tail, wing) = (tip * scale, tail * scale, wing * scale);
    let lines: [&[(f32, f32)]; 4] = [
        &[(-tail, tail), (-tip, tip)],
        &[(-wing, tip), (-tip, tip), (-tip, wing)],
        &[(tail, -tail), (tip, -tip)],
        &[(wing, -tip), (tip, -tip), (tip, -wing)],
    ];
    draw_icon_lines(dc, rect, dpi, color, &lines);
}

unsafe fn info_icon(
    dc: HDC,
    rect: RECT,
    dpi: u32,
    color: COLORREF,
    halo: Option<COLORREF>,
    focused: bool,
) {
    let (side, _) = checkbox_metrics(dpi, false);
    let left = rect.left + (rect.right - rect.left - side) / 2;
    let glyph = row_glyph(rect, left, side);
    if let Some(background) = halo {
        draw_rounded_surface(
            dc,
            &inset(glyph, -pixels(3, dpi)),
            side,
            background,
            focused.then_some((ACCENT, pixels(1, dpi))),
        );
    }
    draw_rounded_surface(
        dc,
        &glyph,
        (side + 1) / 2,
        SURFACE,
        Some((color, pixels(1, dpi))),
    );
    draw_icon_lines(
        dc,
        glyph,
        dpi,
        color,
        &[
            &[(0.0, -3.25), (0.0, -2.75)],
            &[(-1.0, -0.25), (0.0, -0.25), (0.0, 3.0)],
            &[(-1.2, 3.0), (1.2, 3.0)],
        ],
    );
}

pub(super) unsafe fn draw_button_content(
    item: &DRAWITEMSTRUCT,
    style: ButtonStyle,
    selected: bool,
) -> bool {
    let Some(_saved) = SavedDc::new(item.hDC) else {
        return false;
    };
    let dpi = GetDpiForWindow(item.hwndItem).max(96);
    let disabled = item.itemState & (ODS_DISABLED | ODS_GRAYED) != 0;
    let pressed = item.itemState & ODS_SELECTED != 0;
    let hot = !disabled && button_hover_state(item.hwndItem) == Some(true);
    let focused = !disabled
        && BUTTON_FOCUS_CUES.get()
        && item.itemState & ODS_FOCUS != 0
        && item.itemState & ODS_NOFOCUSRECT == 0;
    if matches!(style, ButtonStyle::Topmost) {
        fill(item.hDC, &item.rcItem, BACKGROUND);
        // 置顶状态通过图钉内部填色区分，按钮底色只响应交互状态
        let background = if disabled {
            SUBTLE
        } else if pressed {
            PRESSED
        } else if hot {
            HOVER
        } else {
            SURFACE
        };
        let border = if focused { ACCENT } else { BORDER };
        draw_rounded_surface(
            item.hDC,
            &inset(item.rcItem, pixels(1, dpi)),
            pixels(5, dpi),
            background,
            Some((border, pixels(1, dpi))),
        );
        let foreground = if disabled {
            DISABLED_TEXT
        } else if selected {
            if pressed {
                ACCENT_PRESSED
            } else if hot {
                ACCENT_HOVER
            } else {
                ACCENT
            }
        } else {
            MUTED
        };
        let side = pixels(16, dpi)
            .min((item.rcItem.right - item.rcItem.left).max(0))
            .min((item.rcItem.bottom - item.rcItem.top).max(0));
        if side > 0 {
            let left = item.rcItem.left + (item.rcItem.right - item.rcItem.left - side) / 2;
            let top = item.rcItem.top + (item.rcItem.bottom - item.rcItem.top - side) / 2;
            draw_window_action_icon(
                item.hDC,
                RECT {
                    left,
                    top,
                    right: left + side,
                    bottom: top + side,
                },
                foreground,
                if selected {
                    WindowActionIcon::TopmostFilled
                } else {
                    WindowActionIcon::Topmost
                },
            );
        }
        return true;
    }
    if matches!(style, ButtonStyle::Info) {
        fill(item.hDC, &item.rcItem, BACKGROUND);
        let (foreground, halo) = if disabled {
            (DISABLED_TEXT, None)
        } else if pressed {
            (ACCENT_PRESSED, Some(PRESSED))
        } else {
            (ACCENT, (hot || focused).then_some(HOVER))
        };
        info_icon(item.hDC, item.rcItem, dpi, foreground, halo, focused);
        return true;
    }
    // 名称行使用轻量图标按钮，常态不绘制外框或选中底色
    if matches!(style, ButtonStyle::NameVisibility) {
        fill(item.hDC, &item.rcItem, BACKGROUND);
        if !disabled && (hot || pressed || focused) {
            let background = if pressed { PRESSED } else { HOVER };
            rounded(
                item.hDC,
                &inset(item.rcItem, pixels(1, dpi)),
                pixels(5, dpi),
                background,
            );
        }
        let foreground = if disabled {
            DISABLED_TEXT
        } else if hot || pressed || focused {
            ACCENT
        } else {
            MUTED
        };
        // 与相邻置顶图标一样在独立点击区域内居中
        name_visibility_icon(item.hDC, item.rcItem, dpi, foreground, selected);
        return true;
    }
    let picker = matches!(style, ButtonStyle::Picker);
    let (background, border, foreground) = if disabled {
        (SUBTLE, BORDER, DISABLED_TEXT)
    } else if matches!(style, ButtonStyle::Primary) {
        let background = if pressed {
            ACCENT_PRESSED
        } else if hot {
            ACCENT_HOVER
        } else {
            ACCENT
        };
        (background, background, SURFACE)
    } else if matches!(style, ButtonStyle::Save) {
        if pressed {
            (PRESSED, ACCENT, ACCENT_PRESSED)
        } else if hot {
            (PICKER_HOVER, ACCENT, ACCENT_HOVER)
        } else {
            (ACCENT_SOFT, PICKER_BORDER, ACCENT_HOVER)
        }
    } else if picker {
        if pressed {
            (ACCENT, ACCENT_PRESSED, SURFACE)
        } else if hot {
            (PICKER_HOVER, ACCENT, ACCENT_HOVER)
        } else {
            (ACCENT_SOFT, PICKER_BORDER, ACCENT)
        }
    } else if selected && !matches!(style, ButtonStyle::MiniMode | ButtonStyle::MiniOrientation) {
        (if pressed { PRESSED } else { ACCENT_SOFT }, ACCENT, ACCENT)
    } else if pressed {
        (PRESSED, BORDER, TEXT)
    } else if hot {
        (HOVER, BORDER, TEXT)
    } else {
        (
            SURFACE,
            BORDER,
            if matches!(
                style,
                ButtonStyle::Icon
                    | ButtonStyle::Back
                    | ButtonStyle::OpenWindow
                    | ButtonStyle::MiniMode
                    | ButtonStyle::MiniOrientation
            ) {
                MUTED
            } else {
                TEXT
            },
        )
    };
    // 沿按钮原有圆角边框提示键盘焦点，避免叠加方形虚线
    let border = if focused {
        if matches!(style, ButtonStyle::Primary) {
            ACCENT_PRESSED
        } else {
            ACCENT
        }
    } else {
        border
    };
    fill(item.hDC, &item.rcItem, BACKGROUND);
    let outline = inset(item.rcItem, pixels(1, dpi));
    draw_rounded_surface(
        item.hDC,
        &outline,
        pixels(7, dpi),
        background,
        Some((border, pixels(1, dpi))),
    );
    let face = inset(outline, pixels(1, dpi));
    let mut content = inset(face, pixels(4, dpi));
    content.top = face.top + pixels(1, dpi);
    content.bottom = face.bottom - pixels(1, dpi);
    if picker {
        picker_icon(item.hDC, item.rcItem, dpi, foreground);
    } else if matches!(style, ButtonStyle::Refresh) {
        refresh_icon(item.hDC, item.rcItem, dpi, foreground);
    } else if matches!(style, ButtonStyle::Back) {
        back_icon(item.hDC, item.rcItem, dpi, foreground);
    } else if matches!(style, ButtonStyle::OpenWindow) {
        open_window_icon(item.hDC, item.rcItem, dpi, foreground);
    } else if matches!(style, ButtonStyle::Icon) {
        settings_icon(item.hDC, item.rcItem, dpi, foreground);
    } else if matches!(style, ButtonStyle::MiniMode) {
        mini_mode_icon(item.hDC, item.rcItem, dpi, foreground, selected);
    } else if matches!(style, ButtonStyle::MiniOrientation) {
        crate::ui::mini_orientation_icon::draw(item.hDC, item.rcItem, dpi, foreground, background);
    } else {
        let mut text = [0_u16; 128];
        let copied = GetWindowTextW(item.hwndItem, text.as_mut_ptr(), text.len() as i32);
        font_for(item.hDC, item.hwndItem);
        SetBkMode(item.hDC, TRANSPARENT as i32);
        SetTextColor(item.hDC, foreground);
        DrawTextW(
            item.hDC,
            text.as_ptr(),
            copied,
            &mut content,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
    }
    true
}

#[derive(Clone, Copy)]
pub(crate) enum WindowActionIcon {
    Hidden,
    Topmost,
    TopmostFilled,
    Container,
    Linked,
    Remove,
}

impl WindowActionIcon {
    // 状态标记与菜单图标共用十二单位画布，轮廓留出描边和抗锯齿所需边距
    fn lines(self) -> &'static [&'static [(f32, f32)]] {
        match self {
            Self::Hidden => &[&[(3.1, 8.9), (8.9, 3.1)]],
            Self::Topmost | Self::TopmostFilled => &[
                &[
                    (7.27, 1.19),
                    (10.81, 4.73),
                    (9.04, 5.08),
                    (7.77, 6.35),
                    (7.41, 8.83),
                    (3.17, 4.59),
                    (5.65, 4.23),
                    (6.92, 2.96),
                    (7.27, 1.19),
                ],
                &[(5.29, 6.71), (2.96, 9.04)],
            ],
            Self::Container => &[
                &[(4.5, 3.3), (4.5, 1.7), (10.3, 1.7), (10.3, 7.5), (8.7, 7.5)],
                &[(1.7, 4.5), (7.5, 4.5), (7.5, 10.3), (1.7, 10.3), (1.7, 4.5)],
            ],
            Self::Linked => &[
                &[
                    (4.4, 5.0),
                    (6.9, 2.5),
                    (8.1, 2.0),
                    (9.4, 2.6),
                    (10.0, 3.9),
                    (9.5, 5.1),
                    (7.0, 7.6),
                ],
                &[
                    (7.6, 7.0),
                    (5.1, 9.5),
                    (3.9, 10.0),
                    (2.6, 9.4),
                    (2.0, 8.1),
                    (2.5, 6.9),
                    (5.0, 4.4),
                ],
                &[(4.7, 7.3), (7.3, 4.7)],
            ],
            Self::Remove => &[&[(3.0, 3.0), (9.0, 9.0)], &[(9.0, 3.0), (3.0, 9.0)]],
        }
    }
}

pub(crate) unsafe fn draw_window_action_icon(
    dc: HDC,
    rect: RECT,
    color: COLORREF,
    icon: WindowActionIcon,
) {
    let scale = (rect.right - rect.left) as f32 / 12.0;
    let filled = matches!(icon, WindowActionIcon::TopmostFilled);
    if scaled_icon_path_antialiased_with_fill(
        dc,
        rect,
        color,
        scale,
        1.25 * scale,
        filled,
        |path, cx, cy, scale| {
            let point = |(x, y): (f32, f32)| (cx + (x - 6.0) * scale, cy + (y - 6.0) * scale);
            for (index, line) in icon.lines().iter().enumerate() {
                if gdip::GdipStartPathFigure(path) != gdip::Ok {
                    return false;
                }
                for segment in line.windows(2) {
                    let (x1, y1) = point(segment[0]);
                    let (x2, y2) = point(segment[1]);
                    if gdip::GdipAddPathLine(path, x1, y1, x2, y2) != gdip::Ok {
                        return false;
                    }
                }
                // 图钉主体闭合填充，针尖保留为独立线段
                if filled && index == 0 && gdip::GdipClosePathFigure(path) != gdip::Ok {
                    return false;
                }
            }
            if matches!(icon, WindowActionIcon::Hidden)
                && (gdip::GdipStartPathFigure(path) != gdip::Ok
                    || gdip::GdipAddPathEllipse(
                        path,
                        cx - 4.1 * scale,
                        cy - 4.1 * scale,
                        8.2 * scale,
                        8.2 * scale,
                    ) != gdip::Ok)
            {
                return false;
            }
            true
        },
    ) {
        return;
    }
    // GDI+ 不可用时沿用同一浮点轮廓，保持符号含义和比例
    let Some(saved) = SavedDc::new(dc) else {
        return;
    };
    let pen = CreatePen(PS_SOLID, (1.25 * scale).round().max(1.0) as i32, color);
    if pen.is_null() {
        return;
    }
    SelectObject(dc, pen);
    SelectObject(dc, GetStockObject(NULL_BRUSH));
    let point = |(x, y): (f32, f32)| POINT {
        x: (rect.left as f32 + x * scale).round() as i32,
        y: (rect.top as f32 + y * scale).round() as i32,
    };
    for (index, line) in icon.lines().iter().enumerate() {
        if filled && index == 0 {
            let points: Vec<POINT> = line.iter().copied().map(point).collect();
            SetDCBrushColor(dc, color);
            SelectObject(dc, GetStockObject(DC_BRUSH));
            Polygon(dc, points.as_ptr(), points.len() as i32);
            SelectObject(dc, GetStockObject(NULL_BRUSH));
            continue;
        }
        let start = point(line[0]);
        MoveToEx(dc, start.x, start.y, null_mut());
        for &position in &line[1..] {
            let end = point(position);
            LineTo(dc, end.x, end.y);
        }
    }
    if matches!(icon, WindowActionIcon::Hidden) {
        let first = point((1.9, 1.9));
        let last = point((10.1, 10.1));
        Ellipse(dc, first.x, first.y, last.x, last.y);
    }
    drop(saved);
    DeleteObject(pen);
}
