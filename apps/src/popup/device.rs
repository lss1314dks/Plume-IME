//! Zero-D3D11 software Direct2D + DirectWrite + UpdateLayeredWindow renderer.
//! Preallocates a single 32bpp premultiplied BGRA DIB section sized to `CanvasBucket`
//! (reallocated only when bucket grows or DPI changes, keeping GDI objects constant at 2),
//! plus a lazy 256-slot Color Emoji Bitmap Atlas (`16x16` slots of `42x36` DIPs).
use super::layout::{EMOJI_ATLAS_HEIGHT, EMOJI_ATLAS_WIDTH, EmojiAtlasSlots, RectF};
use suyan_core::{EMOJI_PAGE_SIZE, EmojiCell};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, POINT, RECT, SIZE},
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::*,
        },
        UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow},
    },
    core::{Error, HRESULT, Result},
};

const D2DERR_RECREATE_TARGET: HRESULT = HRESULT(0x8899_000Cu32 as i32);

pub fn is_device_lost(e: &Error) -> bool {
    e.code() == D2DERR_RECREATE_TARGET
}

fn dpi_key(dpi: f32) -> u32 {
    (dpi * 100.0).round() as u32
}

struct DibCanvas {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
}

impl DibCanvas {
    fn new(width: u32, height: u32) -> Result<Self> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err(Error::from_thread());
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width.max(1) as i32,
                    biHeight: -(height.max(1) as i32), // top-down 32bpp BGRA
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bmp = match CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) => b,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e);
                }
            };
            let old = SelectObject(dc, HGDIOBJ(bmp.0));
            if old.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(bmp.0));
                let _ = DeleteDC(dc);
                return Err(Error::from_thread());
            }
            Ok(Self { dc, bmp, old })
        }
    }
}

impl Drop for DibCanvas {
    fn drop(&mut self) {
        unsafe {
            if !self.dc.is_invalid() {
                if !self.old.is_invalid() {
                    let _ = SelectObject(self.dc, self.old);
                }
                if !self.bmp.is_invalid() {
                    let _ = DeleteObject(HGDIOBJ(self.bmp.0));
                }
                let _ = DeleteDC(self.dc);
            }
        }
    }
}

pub struct EmojiAtlas {
    rt: ID2D1BitmapRenderTarget,
    pub bitmap: ID2D1Bitmap,
    brush: ID2D1SolidColorBrush,
    pub slots: EmojiAtlasSlots,
}

impl EmojiAtlas {
    fn new(rt: &ID2D1DCRenderTarget, dpi: f32, dark: bool) -> Result<Self> {
        let desired = D2D_SIZE_F {
            width: EMOJI_ATLAS_WIDTH,
            height: EMOJI_ATLAS_HEIGHT,
        };
        let fmt = D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        };
        unsafe {
            let atlas_rt = rt.CreateCompatibleRenderTarget(
                Some(&desired),
                None,
                Some(&fmt),
                D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE,
            )?;
            atlas_rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let bitmap = atlas_rt.GetBitmap()?;
            let brush = atlas_rt.CreateSolidColorBrush(
                &D2D1_COLOR_F { r: 0., g: 0., b: 0., a: 1. },
                None,
            )?;
            Ok(Self {
                rt: atlas_rt,
                bitmap,
                brush,
                slots: EmojiAtlasSlots::new(dpi_key(dpi), dark),
            })
        }
    }

    pub fn slot(&self, id: u16) -> Option<RectF> {
        self.slots.get(id)
    }

    fn prepare(
        &mut self,
        items: &[EmojiCell],
        emoji_fmt: &IDWriteTextFormat,
        fg_rgb: u32,
        dark: bool,
    ) -> Result<()> {
        self.slots.set_dark(dark);
        let mut misses = [0usize; EMOJI_PAGE_SIZE];
        let mut miss_count = 0usize;
        for (i, cell) in items.iter().take(EMOJI_PAGE_SIZE).enumerate() {
            if self.slots.get(cell.id).is_none() {
                misses[miss_count] = i;
                miss_count += 1;
            }
        }
        if miss_count == 0 {
            return Ok(());
        }
        let color = D2D1_COLOR_F {
            r: ((fg_rgb >> 16) & 255) as f32 / 255.,
            g: ((fg_rgb >> 8) & 255) as f32 / 255.,
            b: (fg_rgb & 255) as f32 / 255.,
            a: 1.,
        };
        unsafe {
            self.brush.SetColor(&color);
            self.rt.BeginDraw();
            for &idx in &misses[..miss_count] {
                let cell = &items[idx];
                if self.slots.get(cell.id).is_some() {
                    continue;
                }
                let (_, r) = self.slots.allocate(cell.id);
                let dr = D2D_RECT_F {
                    left: r.x,
                    top: r.y,
                    right: r.right(),
                    bottom: r.bottom(),
                };
                self.rt.PushAxisAlignedClip(&dr, D2D1_ANTIALIAS_MODE_ALIASED);
                self.rt.Clear(Some(&D2D1_COLOR_F { r: 0., g: 0., b: 0., a: 0. }));
                let wide: Vec<u16> = cell.glyph.encode_utf16().collect();
                self.rt.DrawText(
                    &wide,
                    emoji_fmt,
                    &dr,
                    &self.brush,
                    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
                self.rt.PopAxisAlignedClip();
            }
            self.rt.EndDraw(None, None)
        }
    }
}

pub struct Gfx {
    pub dwrite: IDWriteFactory,
    d2d: ID2D1Factory,
    rt: ID2D1DCRenderTarget,
    canvas: DibCanvas,
    atlas: Option<EmojiAtlas>,
    pub size_px: (u32, u32),
    pub dpi: f32,
}

fn create_rt(d2d: &ID2D1Factory, dpi: f32) -> Result<ID2D1DCRenderTarget> {
    let props = D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: dpi,
        dpiY: dpi,
        usage: D2D1_RENDER_TARGET_USAGE_NONE,
        minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
    };
    unsafe {
        let rt = d2d.CreateDCRenderTarget(&props)?;
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        Ok(rt)
    }
}

impl Gfx {
    pub fn new(size_px: (u32, u32), dpi: f32) -> Result<Self> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let rt = create_rt(&d2d, dpi)?;
            let canvas = DibCanvas::new(size_px.0, size_px.1)?;
            Ok(Self { dwrite, d2d, rt, canvas, atlas: None, size_px, dpi })
        }
    }

    pub fn resize(&mut self, size_px: (u32, u32), dpi: f32) -> Result<()> {
        if size_px != self.size_px {
            self.canvas = DibCanvas::new(size_px.0, size_px.1)?;
            self.size_px = size_px;
        }
        if (self.dpi - dpi).abs() > 0.01 {
            self.atlas = None;
            unsafe { self.rt.SetDpi(dpi, dpi); }
            self.dpi = dpi;
        }
        Ok(())
    }

    pub fn recreate_target(&mut self) -> Result<()> {
        self.atlas = None;
        self.rt = create_rt(&self.d2d, self.dpi)?;
        Ok(())
    }

    /// Lazily initializes and populates the 256-slot Emoji atlas BEFORE `frame`'s `BeginDraw`.
    pub fn prepare_emoji_atlas(
        &mut self,
        items: &[EmojiCell],
        emoji_fmt: &IDWriteTextFormat,
        fg_rgb: u32,
        dark: bool,
    ) -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        let key = dpi_key(self.dpi);
        if self.atlas.as_ref().is_some_and(|a| a.slots.dpi_key != key) {
            self.atlas = None;
        }
        if self.atlas.is_none() {
            let sub = RECT { left: 0, top: 0, right: 1, bottom: 1 };
            unsafe { self.rt.BindDC(self.canvas.dc, &sub)?; }
            self.atlas = Some(EmojiAtlas::new(&self.rt, self.dpi, dark)?);
        }
        if let Some(atlas) = &mut self.atlas
            && let Err(e) = atlas.prepare(items, emoji_fmt, fg_rgb, dark)
        {
            self.atlas = None;
            return Err(e);
        }
        Ok(())
    }

    /// Binds the tight `(draw_size_px)` rect inside the preallocated DIB, renders via Direct2D,
    /// and atomically updates the layered window's position, size, and premultiplied alpha surface.
    pub fn frame(
        &self,
        hwnd: HWND,
        pos: (i32, i32),
        draw_size_px: (u32, u32),
        paint: impl FnOnce(&ID2D1RenderTarget, &IDWriteFactory, Option<&EmojiAtlas>),
    ) -> Result<()> {
        let w = draw_size_px.0.min(self.size_px.0).max(1) as i32;
        let h = draw_size_px.1.min(self.size_px.1).max(1) as i32;
        let sub = RECT { left: 0, top: 0, right: w, bottom: h };
        unsafe {
            self.rt.BindDC(self.canvas.dc, &sub)?;
            self.rt.BeginDraw();
            self.rt.Clear(Some(&D2D1_COLOR_F { r: 0., g: 0., b: 0., a: 0. }));
            paint(&self.rt, &self.dwrite, self.atlas.as_ref());
            self.rt.EndDraw(None, None)?;

            let pt_dst = POINT { x: pos.0, y: pos.1 };
            let sz = SIZE { cx: w, cy: h };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(
                hwnd,
                None,
                Some(&pt_dst),
                Some(&sz),
                Some(self.canvas.dc),
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
    }
}
