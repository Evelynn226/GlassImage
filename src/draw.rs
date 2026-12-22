//! Separate FP16 DirectComposition target above rf-glass. All colors here are linear and premultiplied on storage.
use anyhow::{Context, Result};
use glass_codec::{Photo, linear, srgb};
use half::f16;
use std::{cell::RefCell, collections::HashMap};
use windows::{
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D::*,
            Direct3D11::*,
            DirectComposition::*,
            DirectWrite::*,
            Dxgi::{Common::*, *},
            Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow},
        },
    },
    core::{HSTRING, Interface, PCWSTR, w},
};
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy, Default, Debug)]
pub struct Rect(pub f32, pub f32, pub f32, pub f32);
impl Rect {
    pub fn contains(self, (x, y): (f32, f32)) -> bool {
        x >= self.0 && y >= self.1 && x < self.0 + self.2 && y < self.1 + self.3
    }
    pub fn mid(self) -> (f32, f32) {
        (self.0 + self.2 * 0.5, self.1 + self.3 * 0.5)
    }
    pub fn inset(self, d: f32) -> Self {
        Self(self.0 + d, self.1 + d, self.2 - d * 2., self.3 - d * 2.)
    }
    fn raw(self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.0,
            top: self.1,
            right: self.0 + self.2,
            bottom: self.1 + self.3,
        }
    }
}
fn props(opts: D2D1_BITMAP_OPTIONS) -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_R16G16B16A16_FLOAT,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.,
        dpiY: 96.,
        bitmapOptions: opts,
        ..Default::default()
    }
}
// Match the per-output Windows "SDR content brightness" setting on an HDR desktop.
fn white(name: [u16; 32]) -> f32 {
    use windows::Win32::Devices::Display::*;
    unsafe {
        let mut n = 0;
        let mut m = 0;
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut m).is_err() {
            return 1.;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); m as usize];
        if QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut n,
            paths.as_mut_ptr(),
            &mut m,
            modes.as_mut_ptr(),
            None,
        )
        .is_err()
        {
            return 1.;
        }
        for path in &paths[..n as usize] {
            let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: path.sourceInfo.adapterId,
                    id: path.sourceInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut src.header) != 0 || src.viewGdiDeviceName != name {
                continue;
            }
            let mut level = DISPLAYCONFIG_SDR_WHITE_LEVEL {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
                    size: size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32,
                    adapterId: path.targetInfo.adapterId,
                    id: path.targetInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut level.header) == 0 {
                return (level.SDRWhiteLevel as f32 / 1000.).clamp(1., 10.);
            }
        }
    }
    1.
}
pub fn display(hwnd: isize) -> (f32, f32) {
    unsafe {
        let mon = MonitorFromWindow(HWND(hwnd as _), MONITOR_DEFAULTTONEAREST);
        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            for i in 0..16 {
                let Ok(a) = factory.EnumAdapters1(i) else {
                    break;
                };
                for n in 0..32 {
                    let Ok(out) = a.EnumOutputs(n) else { break };
                    if let Ok(desc) = out.cast::<IDXGIOutput6>().and_then(|o| o.GetDesc1())
                        && desc.Monitor == mon
                        && desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020
                    {
                        return (
                            if desc.MaxLuminance >= 200. {
                                desc.MaxLuminance.min(10000.)
                            } else {
                                1000.
                            },
                            white(desc.DeviceName),
                        );
                    }
                }
            }
        }
        (80., 1.)
    }
}
pub struct Bitmap {
    pub w: f32,
    pub h: f32,
    tiles: Vec<(Rect, ID2D1Bitmap1)>,
}
impl Bitmap {
    // Animation decoders return complete canvases. Reuse the GPU tiles
    // between draw calls, including large tiled animations.
    pub fn update(&mut self, photo: &Photo) -> Result<()> {
        anyhow::ensure!(
            (self.w, self.h) == (photo.w as f32, photo.h as f32)
                && photo.pixels.len() == photo.w as usize * photo.h as usize,
            "动画帧尺寸不一致"
        );
        for (r, tile) in &self.tiles {
            let offset = r.1 as usize * photo.w as usize + r.0 as usize;
            unsafe {
                tile.CopyFromMemory(None, photo.pixels[offset..].as_ptr().cast(), photo.w * 8)?;
            }
        }
        Ok(())
    }
}
type Masks = HashMap<(String, u8, u8, u32, u32), ID2D1Bitmap1>;
pub struct Canvas {
    mask_dc: ID2D1DeviceContext,
    mask_ink: ID2D1SolidColorBrush,
    masks: RefCell<Masks>,
    _comp: IDCompositionDevice,
    _target: IDCompositionTarget,
    _root: IDCompositionVisual,
    swap: IDXGISwapChain1,
    dc: ID2D1DeviceContext,
    back: Option<ID2D1Bitmap1>,
    brush: ID2D1SolidColorBrush,
    dw: IDWriteFactory,
    family: HSTRING,
    symbols: Option<IDWriteFontFace>,
    icons: RefCell<HashMap<(u32, u8), (ID2D1PathGeometry, Vector2)>>,
    fonts: RefCell<HashMap<(u8, u8), IDWriteTextFormat>>,
    dims: (u32, u32),
    pub dpi: f32,
    pub white: f32,
    pub max_readback: std::cell::Cell<f32>,
}
impl Canvas {
    pub fn new(hwnd: isize) -> Result<Self> {
        unsafe {
            let mut dev = None;
            let create = |driver, dev: &mut Option<ID3D11Device>| {
                D3D11CreateDevice(
                    None,
                    driver,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(dev),
                    None,
                    None,
                )
            };
            create(D3D_DRIVER_TYPE_HARDWARE, &mut dev)
                .or_else(|_| create(D3D_DRIVER_TYPE_WARP, &mut dev))?;
            let dev = dev.unwrap();
            let dx: IDXGIDevice = dev.cast()?;
            let comp: IDCompositionDevice = DCompositionCreateDevice(&dx)?;
            let f: IDXGIFactory2 = CreateDXGIFactory1()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: 1,
                Height: 1,
                Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let swap = f.CreateSwapChainForComposition(&dev, &desc, None)?;
            swap.cast::<IDXGISwapChain3>()?
                .SetColorSpace1(DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709)?;
            let root = comp.CreateVisual()?;
            root.SetContent(&swap)?;
            let target = comp.CreateTargetForHwnd(HWND(hwnd as _), true)?;
            target.SetRoot(&root)?;
            comp.Commit()?;
            let dc = D2D1CreateDevice(&dx, None)?
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = dc.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            // DirectWrite's coverage correction assumes brush channels are in
            // [0,1]. Windows SDR white on scRGB can be far above 1. Rasterize
            // coverage at unit white, then tint on the floating point surface.
            let mask_dc = dc
                .GetDevice()?
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            mask_dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let mask_ink = mask_dc.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.,
                    g: 1.,
                    b: 1.,
                    a: 1.,
                },
                None,
            )?;
            if let Ok(factory) = dw.cast::<IDWriteFactory2>()
                && let Ok(params) = factory.CreateCustomRenderingParams(
                    1.,
                    0.,
                    0.2,
                    0.,
                    DWRITE_PIXEL_GEOMETRY_FLAT,
                    DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
                    DWRITE_GRID_FIT_MODE_ENABLED,
                )
            {
                mask_dc.SetTextRenderingParams(&params);
            }
            Ok(Self {
                mask_dc,
                mask_ink,
                masks: Default::default(),
                _comp: comp,
                _target: target,
                _root: root,
                swap,
                dc,
                back: None,
                brush,
                symbols: symbol_face(&dw).ok(),
                icons: Default::default(),
                dw,
                family: HSTRING::from(crate::DEFAULT_FONT),
                fonts: Default::default(),
                dims: (0, 0),
                dpi: 1.,
                white: 1.,
                max_readback: Default::default(),
            })
        }
    }
    pub fn begin(&mut self, w: u32, h: u32, dpi: f32) -> Result<()> {
        unsafe {
            if self.dims != (w, h) {
                self.dc.SetTarget(None);
                self.back = None;
                self.swap
                    .ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
                let surface: IDXGISurface = self.swap.GetBuffer(0)?;
                let target = self.dc.CreateBitmapFromDxgiSurface(
                    &surface,
                    Some(&props(
                        D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    )),
                )?;
                self.dc.SetTarget(&target);
                self.back = Some(target);
                self.dims = (w, h);
            }
            if self.dpi != dpi {
                self.masks.get_mut().clear();
            }
            self.dpi = dpi;
            self.dc.SetDpi(96. * dpi, 96. * dpi);
            self.dc.BeginDraw();
            self.dc.Clear(None);
        }
        Ok(())
    }
    pub fn end(&self, snapshot: Option<&std::path::Path>) -> Result<()> {
        unsafe {
            self.dc.EndDraw(None, None)?;
            if let Some(path) = snapshot {
                let src = self.back.as_ref().unwrap();
                let size = src.GetPixelSize();
                let dst = self.dc.CreateBitmap(
                    size,
                    None,
                    0,
                    &props(D2D1_BITMAP_OPTIONS_CANNOT_DRAW | D2D1_BITMAP_OPTIONS_CPU_READ),
                )?;
                dst.CopyFromBitmap(None, src, None)?;
                let block = dst.Map(D2D1_MAP_OPTIONS_READ)?;
                let mut rgb = vec![];
                for y in 0..size.height as usize {
                    let row = std::slice::from_raw_parts(
                        block.bits.add(y * block.pitch as usize).cast::<[f16; 4]>(),
                        size.width as usize,
                    );
                    for p in row {
                        self.max_readback
                            .set(self.max_readback.get().max(p[0].to_f32()));
                        rgb.extend([0, 1, 2].map(|i| srgb(p[i].to_f32() / self.white)))
                    }
                }
                dst.Unmap()?;
                image::save_buffer(path, &rgb, size.width, size.height, image::ColorType::Rgb8)?;
            }
            self.swap.Present(1, DXGI_PRESENT(0)).ok()?;
        }
        Ok(())
    }
    pub fn upload(&self, im: &Photo) -> Result<Bitmap> {
        let mut tiles = vec![];
        unsafe {
            let max = self.dc.GetMaximumBitmapSize().min(8192);
            for y in (0..im.h).step_by(max as usize) {
                for x in (0..im.w).step_by(max as usize) {
                    let (w, h) = ((im.w - x).min(max), (im.h - y).min(max));
                    let p = &im.pixels[(y * im.w + x) as usize];
                    let bmp = self.dc.CreateBitmap(
                        D2D_SIZE_U {
                            width: w,
                            height: h,
                        },
                        Some(bytemuck::bytes_of(p).as_ptr().cast()),
                        im.w * 8,
                        &props(D2D1_BITMAP_OPTIONS_NONE),
                    )?;
                    tiles.push((Rect(x as _, y as _, w as _, h as _), bmp));
                }
            }
        }
        Ok(Bitmap {
            w: im.w as _,
            h: im.h as _,
            tiles,
        })
    }
    pub fn photo(&self, b: &Bitmap, (cx, cy): (f32, f32), scale: f32, turn: i32) {
        let actual = (scale * self.dpi - 1.).abs() < 0.00001;
        let snap = |p: f32, n: f32| ((p * self.dpi - n / 2.).round() + n / 2.) / self.dpi;
        let (cx, cy) = if actual {
            let (w, h) = if turn % 2 == 0 {
                (b.w, b.h)
            } else {
                (b.h, b.w)
            };
            (snap(cx, w), snap(cy, h))
        } else {
            (cx, cy)
        };
        unsafe {
            self.dc.SetTransform(&Matrix3x2::rotation_around(
                turn as f32 * 90.,
                Vector2 { X: cx, Y: cy },
            ));
            let x = cx - b.w * scale / 2.;
            let y = cy - b.h * scale / 2.;
            for (r, t) in &b.tiles {
                let dest = Rect(x + r.0 * scale, y + r.1 * scale, r.2 * scale, r.3 * scale);
                let filter = if actual {
                    D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR
                } else if scale * self.dpi < 0.65 {
                    D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR
                } else {
                    D2D1_INTERPOLATION_MODE_LINEAR
                };
                self.dc
                    .DrawBitmap(t, Some(&dest.raw()), 1., filter, None, None);
            }
            self.dc.SetTransform(&Matrix3x2::identity());
        }
    }
    pub fn clip(&self, r: Rect) {
        unsafe {
            self.dc
                .PushAxisAlignedClip(&r.raw(), D2D1_ANTIALIAS_MODE_ALIASED)
        }
    }
    pub fn pop(&self) {
        unsafe { self.dc.PopAxisAlignedClip() }
    }
    fn ink(&self, c: u32, alpha: f32) -> &ID2D1SolidColorBrush {
        let chan = |n: u32| self.white * linear(((c >> n) & 255) as f32 / 255.);
        unsafe {
            self.brush.SetColor(&D2D1_COLOR_F {
                r: chan(16),
                g: chan(8),
                b: chan(0),
                a: alpha,
            })
        }
        &self.brush
    }
    pub fn fill(&self, r: Rect, radius: f32, c: u32, a: f32) {
        unsafe {
            self.dc.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: r.raw(),
                    radiusX: radius,
                    radiusY: radius,
                },
                self.ink(c, a),
            )
        }
    }
    pub fn border(&self, r: Rect, radius: f32, c: u32, a: f32) {
        unsafe {
            self.dc.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: r.raw(),
                    radiusX: radius,
                    radiusY: radius,
                },
                self.ink(c, a),
                1.,
                None,
            )
        }
    }
    pub fn set_font(&mut self, family: &str) {
        self.family = HSTRING::from(family);
        self.fonts.get_mut().clear();
        self.masks.get_mut().clear();
    }
    pub fn families(&self) -> Result<Vec<String>> {
        unsafe {
            let mut collection = None;
            self.dw.GetSystemFontCollection(&mut collection, true)?;
            let collection = collection.context("无法读取系统字体")?;
            let mut list = Vec::new();
            for n in 0..collection.GetFontFamilyCount() {
                let Ok(names) = collection.GetFontFamily(n).and_then(|f| f.GetFamilyNames()) else {
                    continue;
                };
                let mut i = 0;
                let mut found = Default::default();
                names.FindLocaleName(w!("zh-cn"), &mut i, &mut found)?;
                if !found.as_bool() {
                    names.FindLocaleName(w!("en-us"), &mut i, &mut found)?;
                    if !found.as_bool() {
                        i = 0;
                    }
                }
                let mut buf = vec![0; names.GetStringLength(i)? as usize + 1];
                names.GetString(i, &mut buf)?;
                buf.pop();
                list.push(String::from_utf16_lossy(&buf));
            }
            list.sort_by_cached_key(|s| s.to_lowercase());
            list.dedup();
            Ok(list)
        }
    }
    fn mask(
        &self,
        fmt: &IDWriteTextFormat,
        s: &str,
        width: u32,
        height: u32,
    ) -> Result<ID2D1Bitmap1> {
        unsafe {
            let mut props = props(D2D1_BITMAP_OPTIONS_TARGET);
            props.pixelFormat.format = DXGI_FORMAT_B8G8R8A8_UNORM;
            props.dpiX = 96. * self.dpi;
            props.dpiY = props.dpiX;
            let dc = &self.mask_dc;
            let mask = dc.CreateBitmap(D2D_SIZE_U { width, height }, None, 0, &props)?;
            dc.SetDpi(props.dpiX, props.dpiY);
            dc.SetTarget(&mask);
            dc.BeginDraw();
            dc.Clear(None);
            let rect = Rect(0., 0., width as f32 / self.dpi, height as f32 / self.dpi);
            dc.DrawText(
                &s.encode_utf16().collect::<Vec<_>>(),
                fmt,
                &rect.raw(),
                &self.mask_ink,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            let result = dc.EndDraw(None, None);
            dc.SetTarget(None);
            result?;
            Ok(mask)
        }
    }
    // style flags: 1 bold, 2 centered, 4 icon, 8 right-aligned.
    pub fn text(&self, r: Rect, s: &str, sz: u8, style: u8, c: u32) {
        if s.is_empty() || r.2 <= 0. || r.3 <= 0. {
            return;
        }
        unsafe {
            let mut fonts = self.fonts.borrow_mut();
            let fmt = fonts.entry((sz, style)).or_insert_with(|| {
                let name = if style & 4 != 0 {
                    w!("Segoe MDL2 Assets")
                } else {
                    PCWSTR(self.family.as_ptr())
                };
                let weight = if style & 4 != 0 {
                    DWRITE_FONT_WEIGHT_NORMAL
                } else if style & 1 != 0 {
                    DWRITE_FONT_WEIGHT_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_SEMI_BOLD
                };
                let fmt = self
                    .dw
                    .CreateTextFormat(
                        name,
                        None,
                        weight,
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        sz as f32,
                        w!("zh-CN"),
                    )
                    .unwrap();
                let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                if style & 4 == 0
                    && let Ok(sign) = self.dw.CreateEllipsisTrimmingSign(&fmt)
                {
                    let trim = DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        ..Default::default()
                    };
                    let _ = fmt.SetTrimming(&trim, &sign);
                }
                if style & 2 != 0 {
                    let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                if style & 8 != 0 {
                    let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING);
                }
                fmt
            });
            let snap = |v: f32| (v * self.dpi).round() / self.dpi;
            let r = Rect(snap(r.0), snap(r.1), snap(r.2), snap(r.3));
            let (w, h) = (
                (r.2 * self.dpi).round() as u32,
                (r.3 * self.dpi).round() as u32,
            );
            let mut masks = self.masks.borrow_mut();
            if masks.len() >= 192 {
                masks.clear();
            }
            let key = (s.to_owned(), sz, style, w, h);
            if !masks.contains_key(&key)
                && let Ok(mask) = self.mask(fmt, s, w, h)
            {
                masks.insert(key.clone(), mask);
            }
            if let Some(mask) = masks.get(&key) {
                self.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                self.dc
                    .FillOpacityMask(mask, self.ink(c, 1.), Some(&r.raw()), None);
                self.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                return;
            }
            self.dc.DrawText(
                &s.encode_utf16().collect::<Vec<_>>(),
                &*fmt,
                &r.raw(),
                self.ink(c, 1.),
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
    pub fn folder(&self, r: Rect, c: u32) {
        let (x, y) = r.mid();
        let a = [
            (-8., 5.),
            (-8., -6.),
            (-2., -6.),
            (0., -4.),
            (6., -4.),
            (6., -1.),
        ];
        let b = [
            (-8., 5.),
            (-5., -1.),
            (9., -1.),
            (6., 6.),
            (-8., 6.),
            (-8., 4.),
        ];
        let point = |(u, v)| Vector2 { X: x + u, Y: y + v };
        unsafe {
            for segment in a.windows(2).chain(b.windows(2)) {
                self.dc.DrawLine(
                    point(segment[0]),
                    point(segment[1]),
                    self.ink(c, 1.),
                    1.65,
                    None,
                );
            }
        }
    }
    fn outline(&self, code: u32, sz: u8) -> Result<(ID2D1PathGeometry, Vector2)> {
        let face = self.symbols.as_ref().context("图标字体不可用")?;
        unsafe {
            let mut glyph = 0;
            face.GetGlyphIndices(&code, 1, &mut glyph)?;
            anyhow::ensure!(glyph != 0, "缺少图标");
            let path = self.dc.GetFactory()?.CreatePathGeometry()?;
            let sink = path.Open()?;
            face.GetGlyphRunOutline(sz as f32, &glyph, None, None, 1, false, false, &sink)?;
            sink.Close()?;
            let b = path.GetBounds(None)?;
            Ok((
                path,
                Vector2 {
                    X: (b.left + b.right) * 0.5,
                    Y: (b.top + b.bottom) * 0.5,
                },
            ))
        }
    }
    pub fn glyph(&self, r: Rect, code: u32, sz: u8, c: u32) {
        let mut icons = self.icons.borrow_mut();
        let (path, center) = match icons.entry((code, sz)) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => match self.outline(code, sz) {
                Ok(v) => e.insert(v),
                Err(_) => {
                    return self.text(r, &char::from_u32(code).unwrap().to_string(), sz, 6, c);
                }
            },
        };
        let (x, y) = r.mid();
        let snap = |v: f32| (v * self.dpi).round() / self.dpi;
        unsafe {
            self.dc.SetTransform(&Matrix3x2::translation(
                snap(x - center.X),
                snap(y - center.Y),
            ));
            self.dc.FillGeometry(&*path, self.ink(c, 1.), None);
            self.dc.DrawGeometry(&*path, self.ink(c, 1.), 0.52, None);
            self.dc.SetTransform(&Matrix3x2::identity());
        }
    }
}

fn symbol_face(dw: &IDWriteFactory) -> Result<IDWriteFontFace> {
    unsafe {
        let mut collection = None;
        dw.GetSystemFontCollection(&mut collection, false)?;
        let collection = collection.context("系统字体不可用")?;
        let (mut i, mut found) = (0, Default::default());
        collection.FindFamilyName(w!("Segoe MDL2 Assets"), &mut i, &mut found)?;
        anyhow::ensure!(found.as_bool(), "没有图标字体");
        Ok(collection
            .GetFontFamily(i)?
            .GetFirstMatchingFont(
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
            )?
            .CreateFontFace()?)
    }
}
