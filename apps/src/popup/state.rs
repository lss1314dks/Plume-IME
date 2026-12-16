//! Popup state machine: mirrors GPUI `Popup` decisions and renders into a preallocated
//! DIB section presented atomically via `UpdateLayeredWindow`.
use super::{device::*, layout::*, paint::*};
use crate::{CandidateLayout, EMOJI_PANEL_HEIGHT, EMOJI_PANEL_WIDTH, broker::Display, native::{self, PlacedRect, WorkArea}, perf};
use std::time::{Duration, Instant};
use suyan_core::{Anchor, EmojiPanel, Frame, Settings};
use windows::Win32::{
    Foundation::HWND,
    UI::{
        HiDpi::GetDpiForSystem,
        WindowsAndMessaging::{
            GWLP_HWNDPARENT, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER,
            SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos,
        },
    },
};

pub struct Popup {
    pub hwnd: HWND,
    gfx: Option<Gfx>,
    fonts: Option<Fonts>,
    f: Frame,
    emoji: Option<EmojiPanel>,
    cfg: Settings,
    a: Anchor,
    layout: CandidateLayout,
    cand_vis: CandidateVisualLayout,
    emoji_vis: Option<EmojiVisualLayout>,
    pub visible: bool,
    area: Option<WorkArea>,
    rect: Option<PlacedRect>,
    bucket: CanvasBucket,
    scale: f32,
    card: RectF,
    serial: u32,
    pub hover: Option<HitTarget>,
    pub tracking: bool,
    pub system_dark: bool,
    pub interval: Duration,
    pub last_show: Option<Instant>,
}

impl Popup {
    pub fn new(hwnd: HWND, system_dark: bool) -> Self {
        let scale = (unsafe { GetDpiForSystem() }.max(96)) as f32 / 96.;
        let mut p = Self {
            hwnd, gfx: None, fonts: None, f: Frame::default(), emoji: None, cfg: Settings::default(),
            a: Anchor::default(), layout: CandidateLayout::default(), cand_vis: Default::default(),
            emoji_vis: None, visible: false, area: None, rect: None, bucket: CanvasBucket::default(),
            scale, card: RectF::default(), serial: 0, hover: None, tracking: false, system_dark,
            interval: Duration::from_micros(4_500), last_show: None,
        };
        p.ensure_gfx(scale);
        p
    }

    pub fn scale(&self) -> f32 { self.scale }
    pub fn card(&self) -> RectF { self.card }
    pub fn is_emoji(&self) -> bool { self.emoji.is_some() }

    fn ensure_gfx(&mut self, scale: f32) -> bool {
        let size = self.bucket.physical_size(scale);
        let dpi = 96. * scale;
        match &mut self.gfx {
            Some(g) => {
                if g.resize(size, dpi).is_err() {
                    self.gfx = None;
                }
            }
            None => {}
        }
        if self.gfx.is_none() {
            self.fonts = None;
            self.gfx = Gfx::new(size, dpi).ok();
        }
        self.scale = scale;
        self.gfx.is_some()
    }

    pub fn apply(&mut self, d: Display) -> bool {
        match d {
            Display::Show(f, emoji, cfg, a) => {
                self.last_show = Some(Instant::now());
                self.show(f, emoji, cfg, a);
                true
            }
            Display::Quit => false,
            Display::Hide => {
                self.hide();
                true
            }
        }
    }

    pub fn hide(&mut self) {
        if self.visible {
            native::hide(self.hwnd);
            self.visible = false;
            self.area = None;
            self.rect = None;
        }
        self.emoji = None;
        self.hover = None;
    }

    fn show(&mut self, f: Frame, emoji: Option<EmojiPanel>, cfg: Settings, a: Anchor) {
        perf::mark("ui", f.serial);
        let Some(area) = native::work_area(a) else { return self.hide() };
        if !native::owner_active(a.owner) {
            return self.hide();
        }
        self.interval = area.min_update_interval();
        let scale = area.scale();
        let sz = cfg.font as f32;
        if !self.ensure_gfx(scale) { return self.hide() }
        let dw = self.gfx.as_ref().unwrap().dwrite.clone();
        if self.fonts.as_ref().is_none_or(|x| x.cand_size != sz) {
            self.fonts = Fonts::new(&dw, sz).ok();
        }
        let Some(fonts) = self.fonts.as_ref() else { return self.hide() };

        let (w, h, text_changed) = if emoji.is_some() {
            (EMOJI_PANEL_WIDTH, EMOJI_PANEL_HEIGHT, self.emoji != emoji)
        } else {
            let changed = self.emoji.is_some() || self.f.choices != f.choices
                || self.cfg.font != cfg.font || self.area != Some(area);
            if changed {
                self.layout = measure_candidates(&dw, fonts, &f.choices, area.logical());
            }
            (self.layout.width, self.layout.height, changed)
        };
        perf::mark("layout", f.serial);

        let card_rect = native::compute_rect(a, area, w, h);
        let (wx, wy, tw, th, cx0, cy0) = canvas_placement(card_rect, scale);
        if self.bucket.ensure_fit_px(tw, th, scale) && !self.ensure_gfx(scale) {
            return self.hide();
        }
        let next = PlacedRect { owner: a.owner, x: wx, y: wy, w: tw as i32, h: th as i32 };
        let was_visible = self.visible;
        let prev = if was_visible { self.rect } else { None };
        let resized = prev.is_none_or(|p| p.w != next.w || p.h != next.h);
        let visual_changed = text_changed || !was_visible || self.emoji != emoji
            || self.f.selected != f.selected || self.cfg.theme != cfg.theme
            || self.a.sink != a.sink || resized || self.card.x != cx0 || self.card.y != cy0;

        if visual_changed {
            let fonts = self.fonts.as_ref().unwrap();
            match &emoji {
                Some(p) => {
                    let lw = text_width(&dw, &fonts.page, &page_label(p));
                    let v = EmojiVisualLayout::build(cx0, cy0, p, lw);
                    self.card = v.card;
                    self.emoji_vis = Some(v);
                }
                None => {
                    self.cand_vis = CandidateVisualLayout::build(cx0, cy0, sz, &self.layout);
                    self.card = self.cand_vis.card;
                    self.emoji_vis = None;
                }
            }
            if text_changed { self.hover = None; }
        }

        self.serial = f.serial;
        let serial = f.serial;
        self.f = f;
        self.emoji = emoji;
        self.a = a;
        self.cfg = cfg;
        self.visible = true;
        self.area = Some(area);
        self.rect = Some(next);

        let owner_changed = prev.is_none_or(|p| p.owner != next.owner);
        if prev != Some(next) {
            perf::mark("place", serial);
            if owner_changed {
                unsafe { SetWindowLongPtrW(self.hwnd, GWLP_HWNDPARENT, next.owner as isize); }
            }
            if !visual_changed {
                unsafe {
                    let _ = SetWindowPos(
                        self.hwnd,
                        owner_changed.then_some(HWND_TOPMOST),
                        next.x,
                        next.y,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER
                            | if owner_changed { Default::default() } else { SWP_NOZORDER },
                    );
                }
                return;
            }
        }
        if visual_changed {
            perf::mark("refresh", serial);
            self.render(!was_visible, owner_changed);
        }
    }

    fn render(&mut self, show_window: bool, raise_topmost: bool) {
        perf::mark("render", self.serial);
        self.render_surface(show_window, raise_topmost);
    }

    fn render_surface(&mut self, show_window: bool, raise_topmost: bool) {
        let Some(rect) = self.rect else { return };
        if std::env::var_os("SUYAN_DEBUG_WINDOW").is_some() {
            eprintln!("drawing {} ({}, {})", self.f.choices.len(), rect.w, rect.h);
        }
        for _ in 0..2 {
            if self.gfx.is_none() && !self.ensure_gfx(self.scale) { return }
            if self.fonts.is_none() {
                self.fonts = Fonts::new(&self.gfx.as_ref().unwrap().dwrite, self.cfg.font as f32).ok();
            }
            let (colors, dark) = resolve_colors(&self.cfg.theme, self.system_dark);
            if let Some(p) = &self.emoji {
                let prep = {
                    let (Some(gfx), Some(fonts)) = (&mut self.gfx, &self.fonts) else { return };
                    gfx.prepare_emoji_atlas(&p.items, &fonts.emoji, colors.fg, dark)
                };
                if let Err(e) = prep && is_device_lost(&e) {
                    if self.gfx.as_mut().is_none_or(|g| g.recreate_target().is_err()) {
                        self.gfx = None;
                        self.fonts = None;
                    }
                    continue;
                }
            }
            let (Some(gfx), Some(fonts)) = (&mut self.gfx, &self.fonts) else { return };
            let hover = self.hover;
            let res = gfx.frame(
                self.hwnd,
                (rect.x, rect.y),
                (rect.w.max(1) as u32, rect.h.max(1) as u32),
                |rt, dw, atlas| {
                    let Ok(pen) = Pen::new(rt, colors, dark) else { return };
                    match (&self.emoji, &self.emoji_vis) {
                        (Some(p), Some(v)) => paint_emoji(&pen, fonts, dw, p, v, hover, atlas),
                        _ => {
                            let idx = if let Some(HitTarget::Candidate(i)) = hover { Some(i) } else { None };
                            paint_candidates(&pen, fonts, &self.f, &self.cand_vis, idx)
                        }
                    }
                },
            );
            match res {
                Ok(()) => {
                    if show_window || raise_topmost {
                        let mut flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
                        if show_window { flags |= SWP_SHOWWINDOW; }
                        unsafe {
                            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
                        }
                    }
                    return;
                }
                Err(e) if is_device_lost(&e) => {
                    if gfx.recreate_target().is_err() {
                        self.gfx = None;
                        self.fonts = None;
                    }
                }
                Err(_) => return,
            }
        }
    }

    pub fn hit(&self, lx: f32, ly: f32) -> Option<HitTarget> {
        if !self.visible { return None }
        match (&self.emoji, &self.emoji_vis) {
            (Some(_), Some(v)) => v.hit_test(lx, ly),
            _ => self.cand_vis.hit_test(lx, ly),
        }
    }

    pub fn inside_card(&self, lx: f32, ly: f32) -> bool {
        is_inside_visible_card(self.visible, self.card, lx, ly)
    }

    pub fn set_hover(&mut self, h: Option<HitTarget>) {
        if self.hover != h {
            self.hover = h;
            if self.visible { self.render_surface(false, false); }
        }
    }

    pub fn set_system_dark(&mut self, dark: bool) {
        if self.system_dark != dark {
            self.system_dark = dark;
            if self.visible { self.render_surface(false, false); }
        }
    }

    pub fn on_dpi_changed(&mut self, dpi_val: u32) {
        let scale = dpi_val.max(96) as f32 / 96.;
        if !self.visible {
            if (self.scale - scale).abs() > 0.001 {
                self.ensure_gfx(scale);
            }
            return;
        }
        let Some(area) = native::work_area(self.a) else {
            return self.hide();
        };
        if !native::owner_active(self.a.owner) {
            return self.hide();
        }
        self.interval = area.min_update_interval();
        if !self.ensure_gfx(scale) {
            return self.hide();
        }
        let sz = self.cfg.font as f32;
        let dw = self.gfx.as_ref().unwrap().dwrite.clone();
        if self.fonts.as_ref().is_none_or(|x| x.cand_size != sz) {
            self.fonts = Fonts::new(&dw, sz).ok();
        }
        let Some(fonts) = self.fonts.as_ref() else {
            return self.hide();
        };
        let (w, h) = if self.emoji.is_some() {
            (EMOJI_PANEL_WIDTH, EMOJI_PANEL_HEIGHT)
        } else {
            self.layout = measure_candidates(&dw, fonts, &self.f.choices, area.logical());
            (self.layout.width, self.layout.height)
        };
        let card_rect = native::compute_rect(self.a, area, w, h);
        let (wx, wy, tw, th, cx0, cy0) = canvas_placement(card_rect, scale);
        if self.bucket.ensure_fit_px(tw, th, scale) && !self.ensure_gfx(scale) {
            return self.hide();
        }
        let next = PlacedRect { owner: self.a.owner, x: wx, y: wy, w: tw as i32, h: th as i32 };
        let fonts = self.fonts.as_ref().unwrap();
        match &self.emoji {
            Some(p) => {
                let lw = text_width(&dw, &fonts.page, &page_label(p));
                let v = EmojiVisualLayout::build(cx0, cy0, p, lw);
                self.card = v.card;
                self.emoji_vis = Some(v);
            }
            None => {
                self.cand_vis = CandidateVisualLayout::build(cx0, cy0, sz, &self.layout);
                self.card = self.cand_vis.card;
                self.emoji_vis = None;
            }
        }
        self.area = Some(area);
        self.rect = Some(next);
        self.render_surface(false, false);
    }

    pub fn click(&self, t: HitTarget) {
        match t {
            HitTarget::Candidate(i) => native::choose(self.a, i, self.serial),
            HitTarget::EmojiTile { id, .. } => native::pick_emoji(self.a, id, self.serial),
            HitTarget::EmojiTab(t) => native::emoji_cmd(self.a, t, self.serial),
            HitTarget::EmojiPrev => native::emoji_cmd(self.a, 0x100, self.serial),
            HitTarget::EmojiNext => native::emoji_cmd(self.a, 0x101, self.serial),
        }
    }

    pub fn wheel(&self, up: bool) {
        native::emoji_cmd(self.a, if up { 0x100 } else { 0x101 }, self.serial);
    }
}
