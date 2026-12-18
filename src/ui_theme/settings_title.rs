use super::*;

const CHINESE_TITLE: [u16; 2] = ['设' as u16, '置' as u16];

pub(crate) unsafe fn draw_settings_title(item: &DRAWITEMSTRUCT) {
    let mut caption = [0u16; 64];
    let length = GetWindowTextW(item.hwndItem, caption.as_mut_ptr(), caption.len() as i32);
    let font = SendMessageW(item.hwndItem, WM_GETFONT, 0, 0) as HFONT;
    paint(item.hDC, item.rcItem, font, &caption[..length as usize]);
}

pub(super) unsafe fn paint(target: HDC, mut rect: RECT, font: HFONT, text: &[u16]) {
    // 仅校准中文标题，保留原生控件的文本、字体和辅助功能
    if GDIPLUS_READY.get() && !font.is_null() && text == CHINESE_TITLE {
        if let Some(buffer) = PaintBuffer::new(target, rect) {
            let dc = buffer.dc();
            fill(dc, &rect, BACKGROUND);
            if !SelectObject(dc, font).is_null()
                && draw_outlines(dc, rect)
                && buffer.present(target)
            {
                return;
            }
        }
    }
    // 英文或轮廓不可用时整行回退，避免留下半个标题
    let Some(_saved) = SavedDc::new(target) else {
        return;
    };
    fill(target, &rect, BACKGROUND);
    if !font.is_null() {
        SelectObject(target, font);
    }
    SetTextColor(target, TEXT);
    SetBkMode(target, TRANSPARENT as i32);
    DrawTextW(
        target,
        text.as_ptr(),
        text.len() as i32,
        &mut rect,
        DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
    );
}

struct FontFamily(*mut gdip::GpFontFamily);

impl Drop for FontFamily {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { gdip::GdipDeleteFontFamily(self.0) };
        }
    }
}

unsafe fn draw_outlines(dc: HDC, rect: RECT) -> bool {
    // 字体缺字时由原生文本绘制选择替代字体，不能把缺字方框作为有效轮廓
    let mut glyphs = [0u16; 2];
    if GetGlyphIndicesW(
        dc,
        CHINESE_TITLE.as_ptr(),
        2,
        glyphs.as_mut_ptr(),
        GGI_MARK_NONEXISTING_GLYPHS,
    ) != 2
        || glyphs.contains(&u16::MAX)
    {
        return false;
    }
    let mut metrics = TEXTMETRICW::default();
    let mut face = [0u16; LF_FACESIZE as usize];
    let mut extent = SIZE::default();
    if GetTextMetricsW(dc, &mut metrics) == 0
        || GetTextFaceW(dc, face.len() as i32, face.as_mut_ptr()) == 0
        || GetTextExtentPoint32W(dc, CHINESE_TITLE.as_ptr(), 2, &mut extent) == 0
        || extent.cx > rect.right - rect.left
    {
        return false;
    }
    let em = (metrics.tmHeight - metrics.tmInternalLeading) as f32;
    let mut family = FontFamily(null_mut());
    if gdip::GdipCreateFontFamilyFromName(face.as_ptr(), null_mut(), &mut family.0) != gdip::Ok {
        return false;
    }
    let (Some(first), Some(second)) = (GdiPlusPath::new(), GdiPlusPath::new()) else {
        return false;
    };
    let paths = [first, second];
    let mut bounds = [gdip::RectF::default(); 2];
    for ((path, bbox), ch) in paths.iter().zip(&mut bounds).zip(&CHINESE_TITLE) {
        if gdip::GdipAddPathString(
            path.0,
            ch,
            1,
            family.0,
            gdip::FontStyleRegular,
            em,
            &gdip::RectF::default(),
            null(),
        ) != gdip::Ok
            || gdip::GdipGetPathWorldBounds(path.0, bbox, null(), null()) != gdip::Ok
            || bbox.Height <= 0.0
            || bbox.Width <= 0.0
        {
            return false;
        }
    }
    let (Some(graphics), Some(brush)) = (GdiPlusGraphics::new(dc), GdiPlusBrush::new(TEXT)) else {
        return false;
    };
    let g = graphics.0;
    if gdip::GdipSetPageUnit(g, gdip::UnitPixel) != gdip::Ok
        || gdip::GdipSetSmoothingMode(g, gdip::SmoothingModeAntiAlias8x8) != gdip::Ok
        || gdip::GdipSetPixelOffsetMode(g, gdip::PixelOffsetModeHighQuality) != gdip::Ok
    {
        return false;
    }
    // 保留字宽与总排版宽度，按两个字的可见轮廓均高对齐上下边缘
    let advance = extent.cx as f32 / 2.0;
    let height = ((bounds[0].Height + bounds[1].Height) / 2.0).round();
    // 上下各留四分之一像素覆盖量，让斜笔和横笔的边缘都能参与抗锯齿
    let center_offset = ((rect.bottom - rect.top) as f32 - height) * 0.5;
    let top = rect.top as f32 + center_offset.round() - 0.25;
    // 用常规字形横向加重 2% 字身，避免粗体轮廓挤占「置」的横画间隙
    let stroke_offset = em / 50.0;
    for (i, (path, bbox)) in paths.iter().zip(bounds).enumerate() {
        let scale = (height + 0.5) / bbox.Height;
        let left =
            rect.left as f32 + (i as f32 + 0.5) * advance - (bbox.Width + stroke_offset) * 0.5;
        if gdip::GdipResetWorldTransform(g) != gdip::Ok
            || gdip::GdipScaleWorldTransform(g, 1.0, scale, gdip::MatrixOrderAppend) != gdip::Ok
            || gdip::GdipTranslateWorldTransform(
                g,
                left - bbox.X,
                top - scale * bbox.Y,
                gdip::MatrixOrderAppend,
            ) != gdip::Ok
            || gdip::GdipFillPath(g, brush.0.cast(), path.0) != gdip::Ok
            || gdip::GdipTranslateWorldTransform(g, stroke_offset, 0.0, gdip::MatrixOrderAppend)
                != gdip::Ok
            || gdip::GdipFillPath(g, brush.0.cast(), path.0) != gdip::Ok
        {
            return false;
        }
    }
    gdip::GdipFlush(g, gdip::FlushIntentionSync) == gdip::Ok
}
