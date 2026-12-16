//! Direct2D/DirectWrite drawing routines. All coordinates are logical (DIP) pixels; the
//! device context DPI does the scaling, so nothing here knows about the monitor scale.
use super::{device::EmojiAtlas, layout::*};
use crate::{Colors, EMOJI_FAMILY, FAMILY};
use suyan_core::{EmojiPanel, Frame};
use windows::{
    Win32::Graphics::{
        Direct2D::{Common::*, *},
        DirectWrite::*,
    },
    core::{HSTRING, Result, w},
};

pub struct Fonts {
    pub cand_size: f32,
    pub cand: IDWriteTextFormat,
    pub index: IDWriteTextFormat,
    pub colon: IDWriteTextFormat,
    pub query: IDWriteTextFormat,
    pub hint: IDWriteTextFormat,
    pub count: IDWriteTextFormat,
    pub tab: IDWriteTextFormat,
    pub tab_on: IDWriteTextFormat,
    pub emoji: IDWriteTextFormat,
    pub badge: IDWriteTextFormat,
    pub small: IDWriteTextFormat,
    pub page: IDWriteTextFormat,
    pub mid: IDWriteTextFormat,
    pub empty1: IDWriteTextFormat,
    pub empty2: IDWriteTextFormat,
}

#[derive(Clone, Copy, PartialEq)]
enum Align { Left, Center, Right }

fn mk(dw: &IDWriteFactory, family: &str, size: f32, bold: bool, align: Align, ellipsis: bool) -> Result<IDWriteTextFormat> {
    unsafe {
        let weight = if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
        let f = dw.CreateTextFormat(&HSTRING::from(family), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("zh-CN"))?;
        f.SetTextAlignment(match align {
            Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        })?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        if ellipsis {
            let sign = dw.CreateEllipsisTrimmingSign(&f)?;
            let t = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
            f.SetTrimming(&t, &sign)?;
        }
        Ok(f)
    }
}

impl Fonts {
    pub fn new(dw: &IDWriteFactory, cand_size: f32) -> Result<Self> {
        use Align::*;
        Ok(Self {
            cand_size,
            cand: mk(dw, FAMILY, cand_size, false, Left, true)?,
            index: mk(dw, "Segoe UI", 12., false, Left, false)?,
            colon: mk(dw, FAMILY, 14., true, Left, false)?,
            query: mk(dw, FAMILY, 13., true, Left, true)?,
            hint: mk(dw, FAMILY, 12., false, Left, true)?,
            count: mk(dw, FAMILY, 11., false, Right, false)?,
            tab: mk(dw, FAMILY, 11., false, Center, false)?,
            tab_on: mk(dw, FAMILY, 11., true, Center, false)?,
            emoji: mk(dw, EMOJI_FAMILY, 20., false, Center, false)?,
            badge: mk(dw, "Segoe UI", 9., false, Left, false)?,
            small: mk(dw, FAMILY, 11., false, Left, true)?,
            page: mk(dw, "Segoe UI", 11., false, Center, false)?,
            mid: mk(dw, FAMILY, 11., false, Center, false)?,
            empty1: mk(dw, FAMILY, 13., false, Center, false)?,
            empty2: mk(dw, FAMILY, 11., false, Center, false)?,
        })
    }
}

/// Natural advance width of `text` in logical pixels.
pub fn text_width(dw: &IDWriteFactory, fmt: &IDWriteTextFormat, text: &str) -> f32 {
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        let Ok(layout) = dw.CreateTextLayout(&wide, fmt, 16384., 256.) else { return 0. };
        let mut m = DWRITE_TEXT_METRICS::default();
        if layout.GetMetrics(&mut m).is_ok() { m.widthIncludingTrailingWhitespace } else { 0. }
    }
}

pub fn measure_candidates(dw: &IDWriteFactory, f: &Fonts, choices: &[String], bounds: (f32, f32)) -> crate::CandidateLayout {
    let widths = choices.iter().map(|c| text_width(dw, &f.cand, c)).collect();
    crate::CandidateLayout::fit(widths, f.cand_size, bounds)
}

fn argb(rgb: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: ((rgb >> 16) & 255) as f32 / 255., g: ((rgb >> 8) & 255) as f32 / 255., b: (rgb & 255) as f32 / 255., a }
}

fn rect(r: RectF) -> D2D_RECT_F {
    D2D_RECT_F { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() }
}

pub struct Pen<'a> {
    pub rt: &'a ID2D1RenderTarget,
    brush: ID2D1SolidColorBrush,
    pub c: Colors,
    pub dark: bool,
}

impl<'a> Pen<'a> {
    pub fn new(rt: &'a ID2D1RenderTarget, c: Colors, dark: bool) -> Result<Self> {
        let brush = unsafe { rt.CreateSolidColorBrush(&argb(0, 1.), None)? };
        Ok(Self { rt, brush, c, dark })
    }
    fn fill(&self, r: RectF, radius: f32, rgb: u32, a: f32) {
        unsafe {
            self.brush.SetColor(&argb(rgb, a));
            if radius > 0. {
                self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(r), radiusX: radius, radiusY: radius }, &self.brush);
            } else {
                self.rt.FillRectangle(&rect(r), &self.brush);
            }
        }
    }
    fn stroke(&self, r: RectF, radius: f32, rgb: u32) {
        let i = RectF::new(r.x + 0.5, r.y + 0.5, r.w - 1., r.h - 1.);
        unsafe {
            self.brush.SetColor(&argb(rgb, 1.));
            self.rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(i), radiusX: radius - 0.5, radiusY: radius - 0.5 }, &self.brush, 1., None);
        }
    }
    fn text(&self, s: &str, fmt: &IDWriteTextFormat, r: RectF, rgb: u32, a: f32, color_font: bool) {
        if s.is_empty() || r.w <= 0. { return; }
        let wide: Vec<u16> = s.encode_utf16().collect();
        let mut opts = D2D1_DRAW_TEXT_OPTIONS_CLIP;
        if color_font { opts |= D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT; }
        unsafe {
            self.brush.SetColor(&argb(rgb, a));
            self.rt.DrawText(&wide, fmt, &rect(r), &self.brush, opts, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    fn blit(&self, bmp: &ID2D1Bitmap, dst: RectF, src: RectF) {
        unsafe {
            self.rt.DrawBitmap(
                bmp,
                Some(&rect(dst)),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                Some(&rect(src)),
            );
        }
    }

    /// Layered rounded rects approximate a soft Gaussian drop shadow (offset 4px down).
    pub fn card(&self, card: RectF) {
        const LAYERS: i32 = 9;
        let (spread, a) = (9.0_f32, if self.dark { 0.055 } else { 0.032 });
        for k in 0..LAYERS {
            let grow = spread * (LAYERS - k) as f32 / LAYERS as f32;
            let r = RectF::new(card.x - grow, card.y + 4. - grow, card.w + 2. * grow, card.h + 2. * grow);
            self.fill(r, CARD_RADIUS + grow, 0, a);
        }
        self.fill(card, CARD_RADIUS, self.c.panel, 1.);
        self.stroke(card, CARD_RADIUS, self.c.border);
    }
}

pub fn paint_candidates(p: &Pen, fonts: &Fonts, frame: &Frame, vis: &CandidateVisualLayout, hover: Option<usize>) {
    p.card(vis.card);
    for &(i, r) in &vis.cells {
        let selected = frame.selected == i;
        if selected {
            p.fill(r, CANDIDATE_CELL_RADIUS, p.c.active, 1.);
        } else if hover == Some(i) {
            p.fill(r, CANDIDATE_CELL_RADIUS, p.c.hover, 1.);
        }
        let idx = RectF::new(r.x + CANDIDATE_PAD_X, r.y, CANDIDATE_INDEX_WIDTH + 4., r.h);
        p.text(&(i + 1).to_string(), &fonts.index, idx, if selected { p.c.accent } else { p.c.dim }, 1., false);
        let word = candidate_text_rect(r);
        if let Some(s) = frame.choices.get(i) {
            p.text(s, &fonts.cand, word, p.c.fg, 1., false);
        }
    }
}

pub fn page_label(panel: &EmojiPanel) -> String {
    format!("{}/{}", panel.page + 1, panel.total_pages.max(1))
}

pub fn paint_emoji(
    p: &Pen,
    fonts: &Fonts,
    dw: &IDWriteFactory,
    panel: &EmojiPanel,
    vis: &EmojiVisualLayout,
    hover: Option<HitTarget>,
    atlas: Option<&EmojiAtlas>,
) {
    let c = p.c;
    p.card(vis.card);
    // Header.
    let h = vis.header;
    let colon_w = text_width(dw, &fonts.colon, ":").ceil() + 1.;
    p.text(":", &fonts.colon, RectF::new(h.x + 4., h.y, colon_w, h.h), c.accent, 1., false);
    let qx = h.x + 4. + colon_w + 4.;
    let count = format!("{} 个", panel.total_matches);
    let count_w = if vis.searching { text_width(dw, &fonts.count, &count).ceil() + 2. } else { 0. };
    let qw = (h.right() - 4. - count_w - 4. - qx).max(1.);
    if vis.searching {
        p.text(&panel.query, &fonts.query, RectF::new(qx, h.y, qw, h.h), c.fg, 1., false);
        p.text(&count, &fonts.count, RectF::new(h.right() - 4. - count_w, h.y, count_w, h.h), c.dim, 1., false);
    } else {
        p.text("输入短码或拼音，如 smile / xiao", &fonts.hint, RectF::new(qx, h.y, qw, h.h), c.dim, 1., false);
    }
    // Tabs.
    for &(idx, r) in &vis.tabs {
        let active = !vis.searching && panel.category == idx as usize;
        let hov = hover == Some(HitTarget::EmojiTab(idx));
        let a = if vis.searching { 0.65 } else { 1. };
        let label = panel.categories.get(idx as usize).copied().unwrap_or("");
        if active {
            p.fill(r, 4., c.active, 1.);
            p.text(label, &fonts.tab_on, r, c.accent, 1., false);
        } else {
            if hov { p.fill(r, 4., c.hover, a); }
            p.text(label, &fonts.tab, r, if hov { c.fg } else { c.dim }, a, false);
        }
    }
    // Grid.
    if panel.items.is_empty() {
        let g = vis.grid;
        let cy = g.y + g.h * 0.5;
        p.text("未找到匹配的表情", &fonts.empty1, RectF::new(g.x, cy - 20., g.w, 22.), c.fg, 1., false);
        p.text("按 Enter 输入原文，或按 Backspace 修改", &fonts.empty2, RectF::new(g.x, cy + 4., g.w, 20.), c.dim, 1., false);
    }
    for (&(idx, id, r), cell) in vis.tiles.iter().zip(&panel.items) {
        let selected = idx == panel.selected;
        if selected {
            p.fill(r, 6., c.active, 1.);
            p.stroke(r, 6., c.accent);
        } else if hover == Some(HitTarget::EmojiTile { index: idx, id }) {
            p.fill(r, 6., c.hover, 1.);
        }
        if let Some(a) = atlas && let Some(src) = a.slot(id) {
            p.blit(&a.bitmap, r, src);
        } else {
            p.text(cell.glyph, &fonts.emoji, r, c.fg, 1., true);
        }
        if vis.show_badges && idx < 9 {
            let b = RectF::new(r.x + 3., r.y + 1., 14., 14.);
            p.text(&(idx + 1).to_string(), &fonts.badge, b, if selected { c.accent } else { c.dim }, 1., false);
        }
    }
    // Footer.
    let s = vis.status;
    if let Some(sel) = panel.items.get(panel.selected) {
        let mut x = s.x;
        if !sel.shortcode.is_empty() {
            let code = format!(":{}:", sel.shortcode);
            let w = text_width(dw, &fonts.small, &code).ceil() + 1.;
            p.text(&code, &fonts.small, RectF::new(x, s.y, w.min(s.w), s.h), c.accent, 1., false);
            x += w + 6.;
        }
        p.text(sel.name, &fonts.small, RectF::new(x, s.y, (s.right() - x).max(0.), s.h), c.dim, 1., false);
    } else {
        p.text(":: 冒号 · Tab 分类 · Esc 取消", &fonts.small, s, c.dim, 1., false);
    }
    for (r, label, kind) in [(vis.prev_btn, "<", HitTarget::EmojiPrev), (vis.next_btn, ">", HitTarget::EmojiNext)] {
        let hov = hover == Some(kind);
        if hov { p.fill(r, 4., c.hover, 1.); }
        p.text(label, &fonts.mid, r, if hov { c.fg } else { c.dim }, 1., false);
    }
    p.text(&page_label(panel), &fonts.page, vis.page_label, c.dim, 1., false);
}
