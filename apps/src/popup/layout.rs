use crate::{CandidateLayout, Colors, EMOJI_PANEL_HEIGHT, EMOJI_PANEL_WIDTH, native::PlacedRect};
use std::collections::HashMap;
use suyan_core::{EMOJI_COLS, EMOJI_PAGE_SIZE, EmojiPanel, Theme};

/// Transparent logical padding around the visible rounded card for soft drop shadow.
pub const SHADOW_PAD_LEFT: f32 = 14.0;
pub const SHADOW_PAD_TOP: f32 = 10.0;
pub const SHADOW_PAD_RIGHT: f32 = 14.0;
pub const SHADOW_PAD_BOTTOM: f32 = 18.0;

/// Minimum preallocated logical canvas size. Fits normal candidate bars and the full 368x304
/// Emoji panel with shadow padding without ever resizing the HWND or SwapChain.
pub const MIN_CANVAS_WIDTH: f32 = 512.0;
pub const MIN_CANVAS_HEIGHT: f32 = 384.0;
pub const CANVAS_STEP: f32 = 128.0;

pub const CARD_RADIUS: f32 = 8.0;
pub const CANDIDATE_OUTER_INSET: f32 = 5.0; // 1px border + 4px padding
pub const CANDIDATE_GAP: f32 = 2.0;
pub const CANDIDATE_CELL_RADIUS: f32 = 5.0;
pub const CANDIDATE_PAD_X: f32 = 8.0;
pub const CANDIDATE_INDEX_WIDTH: f32 = 10.0;
pub const CANDIDATE_INDEX_GAP: f32 = 5.0;
pub const CANDIDATE_PREFIX: f32 = 31.0; // left pad (8) + index (10) + gap (5) + right pad (8)

pub const EMOJI_OUTER_INSET: f32 = 9.0; // 1px border + 8px padding
pub const EMOJI_SECTION_GAP: f32 = 8.0;
pub const EMOJI_HEADER_H: f32 = 26.0;
pub const EMOJI_TABS_H: f32 = 24.0;
pub const EMOJI_TAB_H: f32 = 22.0;
pub const EMOJI_TAB_GAP: f32 = 2.0;
pub const EMOJI_GRID_H: f32 = 188.0;
pub const EMOJI_TILE_W: f32 = 42.0;
pub const EMOJI_TILE_H: f32 = 36.0;
pub const EMOJI_TILE_GAP: f32 = 2.0;
pub const EMOJI_FOOTER_H: f32 = 24.0;
pub const EMOJI_PAGER_BTN_W: f32 = 18.0;
pub const EMOJI_PAGER_BTN_H: f32 = 20.0;
pub const EMOJI_PAGER_GAP: f32 = 2.0;

pub const EMOJI_ATLAS_COLS: usize = 16;
pub const EMOJI_ATLAS_ROWS: usize = 16;
pub const EMOJI_ATLAS_SLOTS: usize = EMOJI_ATLAS_COLS * EMOJI_ATLAS_ROWS;
pub const EMOJI_ATLAS_WIDTH: f32 = EMOJI_ATLAS_COLS as f32 * EMOJI_TILE_W;
pub const EMOJI_ATLAS_HEIGHT: f32 = EMOJI_ATLAS_ROWS as f32 * EMOJI_TILE_H;

/// Pure 256-slot ring-buffer allocator for cached color Emoji tiles.
#[derive(Debug)]
pub struct EmojiAtlasSlots {
    slots: [Option<u16>; EMOJI_ATLAS_SLOTS],
    index: HashMap<u16, u8>,
    cursor: usize,
    pub dpi_key: u32,
    pub dark: bool,
}

impl EmojiAtlasSlots {
    pub fn new(dpi_key: u32, dark: bool) -> Self {
        Self {
            slots: [None; EMOJI_ATLAS_SLOTS],
            index: HashMap::with_capacity(EMOJI_ATLAS_SLOTS),
            cursor: 0,
            dpi_key,
            dark,
        }
    }

    pub fn slot_rect(slot: u8) -> RectF {
        let col = (slot as usize) % EMOJI_ATLAS_COLS;
        let row = (slot as usize) / EMOJI_ATLAS_COLS;
        RectF::new(
            col as f32 * EMOJI_TILE_W,
            row as f32 * EMOJI_TILE_H,
            EMOJI_TILE_W,
            EMOJI_TILE_H,
        )
    }

    pub fn get(&self, id: u16) -> Option<RectF> {
        self.index.get(&id).copied().map(Self::slot_rect)
    }

    pub fn allocate(&mut self, id: u16) -> (u8, RectF) {
        if let Some(&slot) = self.index.get(&id) {
            return (slot, Self::slot_rect(slot));
        }
        let slot = self.cursor as u8;
        self.cursor = (self.cursor + 1) % EMOJI_ATLAS_SLOTS;
        if let Some(evicted) = self.slots[slot as usize].replace(id) {
            self.index.remove(&evicted);
        }
        self.index.insert(id, slot);
        (slot, Self::slot_rect(slot))
    }

    pub fn clear(&mut self) {
        self.slots.fill(None);
        self.index.clear();
        self.cursor = 0;
    }

    pub fn set_dark(&mut self, dark: bool) {
        if self.dark != dark {
            self.dark = dark;
            self.clear();
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitTarget {
    Candidate(usize),
    EmojiTile { index: usize, id: u16 },
    EmojiTab(u16),
    EmojiPrev,
    EmojiNext,
}

/// Monotonically-growing logical canvas size bucket so card width fluctuations
/// never trigger `SetWindowPos` resize or `IDXGISwapChain::ResizeBuffers`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasBucket {
    pub width: f32,
    pub height: f32,
}

impl Default for CanvasBucket {
    fn default() -> Self {
        Self {
            width: MIN_CANVAS_WIDTH,
            height: MIN_CANVAS_HEIGHT,
        }
    }
}

fn ceil_bucket(required: f32, min_val: f32, step: f32) -> f32 {
    if required <= min_val {
        return min_val;
    }
    let extra = required - min_val;
    min_val + (extra / step).ceil() * step
}

impl CanvasBucket {
    /// Expands the logical bucket in `CANVAS_STEP` increments if the card + shadow
    /// exceeds the current bucket. Never shrinks. Returns `true` if dimensions grew.
    pub fn ensure_fit(&mut self, card_w: f32, card_h: f32) -> bool {
        let req_w = card_w + SHADOW_PAD_LEFT + SHADOW_PAD_RIGHT;
        let req_h = card_h + SHADOW_PAD_TOP + SHADOW_PAD_BOTTOM;
        let next_w = ceil_bucket(req_w, MIN_CANVAS_WIDTH, CANVAS_STEP).max(self.width);
        let next_h = ceil_bucket(req_h, MIN_CANVAS_HEIGHT, CANVAS_STEP).max(self.height);
        let changed = next_w != self.width || next_h != self.height;
        self.width = next_w;
        self.height = next_h;
        changed
    }

    pub fn ensure_fit_px(&mut self, req_w_px: u32, req_h_px: u32, scale: f32) -> bool {
        let s = scale.max(0.25);
        let req_w = (req_w_px as f32 / s).ceil();
        let req_h = (req_h_px as f32 / s).ceil();
        let next_w = ceil_bucket(req_w, MIN_CANVAS_WIDTH, CANVAS_STEP).max(self.width);
        let next_h = ceil_bucket(req_h, MIN_CANVAS_HEIGHT, CANVAS_STEP).max(self.height);
        let changed = next_w != self.width || next_h != self.height;
        self.width = next_w;
        self.height = next_h;
        changed
    }

    pub fn physical_size(self, scale: f32) -> (u32, u32) {
        let s = scale.max(0.25);
        (
            (self.width * s).ceil().max(1.0) as u32,
            (self.height * s).ceil().max(1.0) as u32,
        )
    }
}

/// Computes the physical window origin `(win_x, win_y)`, tight physical canvas size
/// `(tight_w, tight_h)`, and pixel-snapped logical card origin `(card_x0, card_y0)` so
/// the visible card lands at `card_rect` with soft shadow padding around it.
pub fn canvas_placement(card_rect: PlacedRect, scale: f32) -> (i32, i32, u32, u32, f32, f32) {
    let s = scale.max(0.25);
    let pad_l = (SHADOW_PAD_LEFT * s).round() as i32;
    let pad_t = (SHADOW_PAD_TOP * s).round() as i32;
    let pad_r = (SHADOW_PAD_RIGHT * s).ceil() as i32;
    let pad_b = (SHADOW_PAD_BOTTOM * s).ceil() as i32;
    let tight_w = (card_rect.w + pad_l + pad_r).max(1) as u32;
    let tight_h = (card_rect.h + pad_t + pad_b).max(1) as u32;
    (
        card_rect.x - pad_l,
        card_rect.y - pad_t,
        tight_w,
        tight_h,
        pad_l as f32 / s,
        pad_t as f32 / s,
    )
}

/// Exact badge visibility rule matching `apps/src/lib.rs`:
/// Show `1..9` badges during search unless the query starts with `+`/`-` or is all ASCII digits.
pub fn should_show_emoji_badges(query: &str) -> bool {
    !query.is_empty()
        && !query.starts_with('+')
        && !query.starts_with('-')
        && !query.chars().all(|ch| ch.is_ascii_digit())
}

pub const fn resolve_colors(theme: &Theme, system_dark: bool) -> (Colors, bool) {
    let dark = match theme {
        Theme::System => system_dark,
        Theme::Light => false,
        Theme::Dark => true,
    };
    (Colors::for_dark(dark), dark)
}

/// Text rect inside a candidate cell, computed from `cell.w - CANDIDATE_PREFIX` with a 0.5 DIP
/// float tolerance so fractional DPI origins (e.g. 125% / 175%) never trigger false ellipsis trimming.
pub fn candidate_text_rect(cell: RectF) -> RectF {
    let tx = cell.x + CANDIDATE_PAD_X + CANDIDATE_INDEX_WIDTH + CANDIDATE_INDEX_GAP;
    let w = (cell.w - CANDIDATE_PREFIX + 0.5).max(1.0);
    RectF::new(tx, cell.y, w, cell.h)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CandidateVisualLayout {
    pub card: RectF,
    pub cells: Vec<(usize, RectF)>,
}

impl CandidateVisualLayout {
    pub fn build(card_x0: f32, card_y0: f32, font_size: f32, layout: &CandidateLayout) -> Self {
        let card = RectF::new(card_x0, card_y0, layout.width, layout.height);
        let cell_h = font_size + 14.0;
        let stride = cell_h + CANDIDATE_GAP;
        let mut cells = Vec::with_capacity(layout.cells.len());
        for (row_idx, row) in layout.rows.iter().enumerate() {
            let y = card.y + CANDIDATE_OUTER_INSET + row_idx as f32 * stride;
            let mut x = card.x + CANDIDATE_OUTER_INSET;
            for i in row.clone() {
                if let Some(&w) = layout.cells.get(i) {
                    cells.push((i, RectF::new(x, y, w, cell_h)));
                    x += w + CANDIDATE_GAP;
                }
            }
        }
        Self { card, cells }
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<HitTarget> {
        if !self.card.contains(lx, ly) {
            return None;
        }
        self.cells
            .iter()
            .find(|(_, r)| r.contains(lx, ly))
            .map(|&(idx, _)| HitTarget::Candidate(idx))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EmojiVisualLayout {
    pub card: RectF,
    pub header: RectF,
    pub tabs_bar: RectF,
    pub tabs: Vec<(u16, RectF)>,
    pub grid: RectF,
    pub tiles: Vec<(usize, u16, RectF)>,
    pub footer: RectF,
    pub status: RectF,
    pub prev_btn: RectF,
    pub page_label: RectF,
    pub next_btn: RectF,
    pub show_badges: bool,
    pub searching: bool,
}

impl EmojiVisualLayout {
    pub fn build(card_x0: f32, card_y0: f32, panel: &EmojiPanel, page_label_text_w: f32) -> Self {
        let card = RectF::new(card_x0, card_y0, EMOJI_PANEL_WIDTH, EMOJI_PANEL_HEIGHT);
        let inner_x = card.x + EMOJI_OUTER_INSET;
        let inner_w = EMOJI_PANEL_WIDTH - EMOJI_OUTER_INSET * 2.0; // 350.0

        let header_y = card.y + EMOJI_OUTER_INSET;
        let header = RectF::new(inner_x, header_y, inner_w, EMOJI_HEADER_H);

        let tabs_y = header_y + EMOJI_HEADER_H + EMOJI_SECTION_GAP;
        let tabs_bar = RectF::new(inner_x, tabs_y, inner_w, EMOJI_TABS_H);
        let tab_count = panel.categories.len();
        let mut tabs = Vec::with_capacity(tab_count);
        if tab_count > 0 {
            let total_gaps = EMOJI_TAB_GAP * (tab_count.saturating_sub(1)) as f32;
            let tab_w = (inner_w - total_gaps) / tab_count as f32;
            let tab_y = tabs_y + (EMOJI_TABS_H - EMOJI_TAB_H) * 0.5;
            for idx in 0..tab_count {
                let x = inner_x + idx as f32 * (tab_w + EMOJI_TAB_GAP);
                tabs.push((idx as u16, RectF::new(x, tab_y, tab_w, EMOJI_TAB_H)));
            }
        }

        let grid_y = tabs_y + EMOJI_TABS_H + EMOJI_SECTION_GAP;
        let grid = RectF::new(inner_x, grid_y, inner_w, EMOJI_GRID_H);
        let item_count = panel.items.len().min(EMOJI_PAGE_SIZE);
        let mut tiles = Vec::with_capacity(item_count);
        for (idx, cell) in panel.items.iter().take(item_count).enumerate() {
            let r = idx / EMOJI_COLS;
            let col = idx % EMOJI_COLS;
            let tx = inner_x + col as f32 * (EMOJI_TILE_W + EMOJI_TILE_GAP);
            let ty = grid_y + r as f32 * (EMOJI_TILE_H + EMOJI_TILE_GAP);
            tiles.push((idx, cell.id, RectF::new(tx, ty, EMOJI_TILE_W, EMOJI_TILE_H)));
        }

        let footer_y = grid_y + EMOJI_GRID_H + EMOJI_SECTION_GAP;
        let footer = RectF::new(inner_x, footer_y, inner_w, EMOJI_FOOTER_H);
        let content_left = inner_x + 4.0;
        let content_right = inner_x + inner_w - 4.0;
        let btn_y = footer_y + (EMOJI_FOOTER_H - EMOJI_PAGER_BTN_H) * 0.5;
        let page_w = (page_label_text_w.ceil() + 6.0).max(22.0);
        let next_btn = RectF::new(
            content_right - EMOJI_PAGER_BTN_W,
            btn_y,
            EMOJI_PAGER_BTN_W,
            EMOJI_PAGER_BTN_H,
        );
        let page_label = RectF::new(
            next_btn.x - EMOJI_PAGER_GAP - page_w,
            btn_y,
            page_w,
            EMOJI_PAGER_BTN_H,
        );
        let prev_btn = RectF::new(
            page_label.x - EMOJI_PAGER_GAP - EMOJI_PAGER_BTN_W,
            btn_y,
            EMOJI_PAGER_BTN_W,
            EMOJI_PAGER_BTN_H,
        );
        let status_w = (prev_btn.x - 8.0 - content_left).max(0.0);
        let status = RectF::new(content_left, footer_y, status_w, EMOJI_FOOTER_H);

        let searching = !panel.query.is_empty();
        let show_badges = should_show_emoji_badges(&panel.query);

        Self {
            card,
            header,
            tabs_bar,
            tabs,
            grid,
            tiles,
            footer,
            status,
            prev_btn,
            page_label,
            next_btn,
            show_badges,
            searching,
        }
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<HitTarget> {
        if !self.card.contains(lx, ly) {
            return None;
        }
        for &(tab, rect) in &self.tabs {
            if rect.contains(lx, ly) {
                return Some(HitTarget::EmojiTab(tab));
            }
        }
        for &(index, id, rect) in &self.tiles {
            if rect.contains(lx, ly) {
                return Some(HitTarget::EmojiTile { index, id });
            }
        }
        if self.prev_btn.contains(lx, ly) {
            return Some(HitTarget::EmojiPrev);
        }
        if self.next_btn.contains(lx, ly) {
            return Some(HitTarget::EmojiNext);
        }
        None
    }
}

/// Returns `true` when client-space logical point `(lx, ly)` lies inside the visible card
/// (`WM_NCHITTEST` -> `HTCLIENT`), or `false` for the transparent shadow/padding margin
/// (`WM_NCHITTEST` -> `HTTRANSPARENT`).
pub fn is_inside_visible_card(visible: bool, card: RectF, lx: f32, ly: f32) -> bool {
    visible && card.contains(lx, ly)
}

#[cfg(test)]
mod tests {
    use super::*;
    use suyan_core::EmojiCell;

    const TEST_CATS: &[&str] = &[
        "常用", "表情", "手势", "人物", "动物", "食物", "活动", "旅行", "物品", "符号",
    ];

    fn sample_emoji_panel(query: &str, count: usize) -> EmojiPanel {
        let items = (0..count)
            .map(|i| EmojiCell {
                id: (100 + i) as u16,
                glyph: "😀",
                shortcode: "grinning",
                name: "嘿嘿",
            })
            .collect();
        EmojiPanel {
            query: query.to_string(),
            category: 1,
            categories: TEST_CATS,
            page: 0,
            total_pages: 4,
            total_matches: count,
            selected: 0,
            items,
        }
    }

    #[test]
    fn canvas_bucket_never_shrinks_and_grows_in_steps() {
        let mut bucket = CanvasBucket::default();
        assert_eq!((bucket.width, bucket.height), (512.0, 384.0));

        // Normal candidate bar and full 368x304 emoji panel fit without resize.
        assert!(!bucket.ensure_fit(253.0, 40.0));
        assert!(!bucket.ensure_fit(EMOJI_PANEL_WIDTH, EMOJI_PANEL_HEIGHT));
        assert_eq!((bucket.width, bucket.height), (512.0, 384.0));

        // Overflowing width grows in 128px steps.
        assert!(bucket.ensure_fit(500.0, 40.0)); // 500 + 28 = 528 -> 640
        assert_eq!((bucket.width, bucket.height), (640.0, 384.0));

        // Shrinking card does NOT shrink bucket (eliminates resize jitter).
        assert!(!bucket.ensure_fit(180.0, 40.0));
        assert_eq!((bucket.width, bucket.height), (640.0, 384.0));

        // Overflowing height also grows in 128px steps.
        assert!(bucket.ensure_fit(600.0, 400.0)); // 400 + 28 = 428 -> 512
        assert_eq!((bucket.width, bucket.height), (640.0, 512.0));

        // Physical scaling at 150% DPI.
        assert_eq!(bucket.physical_size(1.5), (960, 768));
    }

    #[test]
    fn canvas_placement_preserves_exact_card_screen_pixels() {
        for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0] {
            let card_rect = PlacedRect {
                owner: 1,
                x: 310,
                y: 328,
                w: 380,
                h: 60,
            };
            let (win_x, win_y, tight_w, tight_h, card_x0, card_y0) =
                canvas_placement(card_rect, scale);
            assert_eq!(win_x + (card_x0 * scale).round() as i32, card_rect.x);
            assert_eq!(win_y + (card_y0 * scale).round() as i32, card_rect.y);
            assert!(card_x0 > 0.0 && card_y0 > 0.0);
            let mut bucket = CanvasBucket::default();
            bucket.ensure_fit_px(tight_w, tight_h, scale);
            let (bw, bh) = bucket.physical_size(scale);
            assert!(bw >= tight_w && bh >= tight_h);
        }
    }

    #[test]
    fn candidate_hit_test_and_transparent_margin() {
        let layout = CandidateLayout::fit(vec![32.0; 5], 16.0, (1366.0, 720.0));
        let vis = CandidateVisualLayout::build(SHADOW_PAD_LEFT, SHADOW_PAD_TOP, 16.0, &layout);
        assert_eq!(vis.cells.len(), 5);

        // Transparent shadow padding outside card must return false for HTCLIENT.
        assert!(!is_inside_visible_card(true, vis.card, 2.0, 2.0));
        assert!(!is_inside_visible_card(
            true,
            vis.card,
            vis.card.right() + 1.0,
            vis.card.y + 10.0
        ));
        assert!(!is_inside_visible_card(
            false,
            vis.card,
            vis.card.x + 10.0,
            vis.card.y + 10.0
        ));

        // Each candidate cell center hits its exact index.
        for (idx, rect) in &vis.cells {
            let cx = rect.x + rect.w * 0.5;
            let cy = rect.y + rect.h * 0.5;
            assert!(is_inside_visible_card(true, vis.card, cx, cy));
            assert_eq!(vis.hit_test(cx, cy), Some(HitTarget::Candidate(*idx)));
        }

        // Gap between cell 0 and cell 1 is inside card, but hits no cell.
        let gap_x = vis.cells[0].1.right() + 0.5;
        let gap_y = vis.cells[0].1.y + 10.0;
        assert!(is_inside_visible_card(true, vis.card, gap_x, gap_y));
        assert_eq!(vis.hit_test(gap_x, gap_y), None);
    }

    #[test]
    fn wrapped_candidate_rows_hit_test_correctly() {
        let layout = CandidateLayout::fit(vec![240.0; 6], 18.0, (600.0, 400.0));
        assert!(layout.rows.len() > 1);
        let vis = CandidateVisualLayout::build(14.0, 10.0, 18.0, &layout);
        assert_eq!(vis.cells.len(), 6);
        for i in 0..6 {
            let (idx, rect) = vis.cells[i];
            assert_eq!(idx, i);
            assert_eq!(
                vis.hit_test(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5),
                Some(HitTarget::Candidate(i))
            );
        }
    }

    #[test]
    fn emoji_layout_matches_exact_dimensions_and_hit_targets() {
        let panel = sample_emoji_panel("", EMOJI_PAGE_SIZE);
        let vis = EmojiVisualLayout::build(SHADOW_PAD_LEFT, SHADOW_PAD_TOP, &panel, 20.0);

        // Exact 368x304 card geometry and footer bottom flush with 9px outer inset.
        assert_eq!(vis.card.w, 368.0);
        assert_eq!(vis.card.h, 304.0);
        assert_eq!(vis.footer.bottom() - vis.card.y, 304.0 - EMOJI_OUTER_INSET);
        assert_eq!(vis.tabs.len(), 10);
        assert_eq!(vis.tiles.len(), 40);
        assert!(!vis.show_badges);
        assert!(!vis.searching);

        // Last column right edge and last row bottom edge match grid bounds exactly.
        let last_tile = vis.tiles[39].2;
        assert!((last_tile.right() - vis.grid.right()).abs() < 0.01);
        assert!((last_tile.bottom() - vis.grid.bottom()).abs() < 0.01);

        // Hit-testing tabs, tiles, prev, next, and outside margin.
        for (tab, rect) in &vis.tabs {
            assert_eq!(
                vis.hit_test(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5),
                Some(HitTarget::EmojiTab(*tab))
            );
        }
        for &(index, id, rect) in &vis.tiles {
            assert_eq!(
                vis.hit_test(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5),
                Some(HitTarget::EmojiTile { index, id })
            );
        }
        assert_eq!(
            vis.hit_test(
                vis.prev_btn.x + vis.prev_btn.w * 0.5,
                vis.prev_btn.y + vis.prev_btn.h * 0.5
            ),
            Some(HitTarget::EmojiPrev)
        );
        assert_eq!(
            vis.hit_test(
                vis.next_btn.x + vis.next_btn.w * 0.5,
                vis.next_btn.y + vis.next_btn.h * 0.5
            ),
            Some(HitTarget::EmojiNext)
        );
        assert_eq!(vis.hit_test(1.0, 1.0), None);
    }

    #[test]
    fn emoji_badge_visibility_rules_match_gpui() {
        assert!(!should_show_emoji_badges(""));
        assert!(should_show_emoji_badges("smile"));
        assert!(should_show_emoji_badges("xiao"));
        assert!(should_show_emoji_badges("100分"));
        assert!(!should_show_emoji_badges("+1"));
        assert!(!should_show_emoji_badges("-1"));
        assert!(!should_show_emoji_badges("100"));
        assert!(!should_show_emoji_badges("1234"));
    }

    #[test]
    fn candidate_text_rect_avoids_fractional_dpi_truncation() {
        for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0] {
            let measured = 32.0_f32;
            let layout = CandidateLayout::fit(vec![measured; 5], 16.0, (1366.0, 720.0));
            let card_rect = PlacedRect { owner: 0, x: 310, y: 328, w: 300, h: 40 };
            let (_, _, _, _, cx0, cy0) = canvas_placement(card_rect, scale);
            let vis = CandidateVisualLayout::build(cx0, cy0, 16.0, &layout);
            for &(_, cell) in &vis.cells {
                let text_rect = candidate_text_rect(cell);
                assert!(
                    text_rect.w >= measured,
                    "scale={scale}: text_rect.w={} < {measured}",
                    text_rect.w
                );
                assert!(text_rect.right() <= cell.right() - 7.4);
            }
        }
    }

    #[test]
    fn theme_resolution_matches_palette_constants() {
        assert_eq!(resolve_colors(&Theme::System, false), (Colors::LIGHT, false));
        assert_eq!(resolve_colors(&Theme::System, true), (Colors::DARK, true));
        assert_eq!(resolve_colors(&Theme::Light, true), (Colors::LIGHT, false));
        assert_eq!(resolve_colors(&Theme::Dark, false), (Colors::DARK, true));
        assert_eq!(Colors::LIGHT.panel, 0xfdfdfd);
        assert_eq!(Colors::DARK.panel, 0x292929);
        assert_eq!(Colors::LIGHT.accent, 0x0067c0);
        assert_eq!(Colors::DARK.accent, 0x8cc8ff);
    }

    #[test]
    fn emoji_atlas_slots_hit_evict_and_invalidate() {
        let mut atlas = EmojiAtlasSlots::new(9600, false);
        assert_eq!((EMOJI_ATLAS_WIDTH, EMOJI_ATLAS_HEIGHT), (672.0, 576.0));

        for id in 0..EMOJI_ATLAS_SLOTS as u16 {
            let (slot, rect) = atlas.allocate(id);
            assert_eq!(slot as usize, id as usize);
            assert_eq!(atlas.get(id), Some(rect));
            assert!(rect.x >= 0.0 && rect.right() <= EMOJI_ATLAS_WIDTH);
            assert!(rect.y >= 0.0 && rect.bottom() <= EMOJI_ATLAS_HEIGHT);
        }

        // Re-allocating an existing id hits without advancing eviction cursor.
        let (hit_slot, hit_rect) = atlas.allocate(42);
        assert_eq!(hit_slot, 42);
        assert_eq!(atlas.get(42), Some(hit_rect));

        // Next new id evicts slot 0 (id 0).
        let (evict_slot, evict_rect) = atlas.allocate(999);
        assert_eq!(evict_slot, 0);
        assert_eq!(evict_rect, EmojiAtlasSlots::slot_rect(0));
        assert_eq!(atlas.get(0), None);
        assert_eq!(atlas.get(999), Some(evict_rect));
        assert_eq!(atlas.get(1), Some(EmojiAtlasSlots::slot_rect(1)));

        // Theme flip invalidates all cached slots cleanly.
        atlas.set_dark(false);
        assert_eq!(atlas.get(999), Some(evict_rect));
        atlas.set_dark(true);
        assert_eq!(atlas.get(999), None);
        assert_eq!(atlas.get(1), None);
    }
}
