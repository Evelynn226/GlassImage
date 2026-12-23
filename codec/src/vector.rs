//! Static vector and icon previews. Rasterize directly to the shell's size.
use super::*;
use resvg::{tiny_skia as sk, usvg};
use std::sync::{Arc, OnceLock};

pub(super) fn read(data: &[u8], ext: &str, edge: Option<u32>) -> Option<Result<Raw>> {
    let head = &data[..data.len().min(8192)];
    if data.starts_with(b"%PDF-") {
        // Some thumbnail hosts provide anonymous streams. Only accept those
        // when Illustrator's private dictionary identifies an AI document.
        let illustrator = ext.eq_ignore_ascii_case("ai")
            || (ext.is_empty()
                && edge.is_some()
                && [b"/Illustrator".as_slice(), b"/AIPrivateData"]
                    .iter()
                    .any(|tag| data.windows(tag.len()).any(|s| s == *tag)));
        return Some(if illustrator {
            ai(data, edge)
        } else {
            Err(anyhow::anyhow!("不支持 PDF 文件"))
        });
    }
    if data.starts_with(b"%!PS") || data.starts_with(&[0xc5, 0xd0, 0xd3, 0xc6]) {
        return Some(eps(data, edge));
    }
    if data.starts_with(b"icns") {
        return Some(icon(data));
    }
    if matches!(ext, "svg" | "svgz")
        || data.starts_with(&[31, 139])
        || (head
            .strip_prefix(&[239, 187, 191])
            .unwrap_or(head)
            .trim_ascii_start()
            .starts_with(b"<")
            && head.windows(4).any(|s| s == b"<svg"))
    {
        return Some(svg(data, edge));
    }
    None
}
fn dimensions(w: f32, h: f32, edge: Option<u32>) -> Result<(u32, u32)> {
    ensure!(
        w.is_finite() && h.is_finite() && w > 0. && h > 0.,
        "无效的画布尺寸"
    );
    let longest = w.max(h);
    let target = edge
        .map(|v| v as f32)
        .unwrap_or_else(|| longest.clamp(1600., 4096.));
    Ok((
        (w / longest * target).round().max(1.) as u32,
        (h / longest * target).round().max(1.) as u32,
    ))
}
fn image_raw(img: DynamicImage, label: &str) -> Raw {
    let mut raw = Raw::new(
        img.width(),
        img.height(),
        bytemuck::allocation::cast_vec(img.into_rgba32f().into_raw()),
        1,
        13,
    );
    raw.label = label.into();
    raw
}
fn icon(data: &[u8]) -> Result<Raw> {
    ensure!(data.len() <= 64 << 20, "图标文件过大");
    let n = u32::from_be_bytes(data.get(4..8).context("缺少图标目录")?.try_into()?) as usize;
    let mut blocks = data.get(8..n).context("无效的图标目录")?;
    let mut count = 0;
    while !blocks.is_empty() {
        let len =
            u32::from_be_bytes(blocks.get(4..8).context("图标数据缺失")?.try_into()?) as usize;
        count += 1;
        ensure!(len >= 8 && count <= 512, "图标区块异常");
        blocks = blocks.get(len..).context("图标数据越界")?;
    }
    let family = icns::IconFamily::read(Cursor::new(&data[..n]))?;
    let mut types = family.available_icons();
    types.sort_by_key(|ty| std::cmp::Reverse(ty.pixel_width()));
    for ty in types {
        if let Ok(im) = family.get_icon_with_type(ty) {
            let im = im.convert_to(icns::PixelFormat::RGBA);
            let buf =
                image::RgbaImage::from_raw(im.width(), im.height(), im.into_data().into_vec())
                    .context("图标数据不完整")?;
            return Ok(image_raw(DynamicImage::ImageRgba8(buf), "ICNS"));
        }
    }
    anyhow::bail!("缺少可读取的图标图层")
}
fn bitmap(canvas: sk::Pixmap, label: &str) -> Raw {
    let pixels = canvas
        .pixels()
        .iter()
        .map(|x| {
            let p = x.demultiply();
            [p.red(), p.green(), p.blue(), p.alpha()].map(|v| v as f32 / 255.)
        })
        .collect();
    let mut raw = Raw::new(canvas.width(), canvas.height(), pixels, 1, 13);
    raw.label = label.into();
    raw
}
fn svg(data: &[u8], edge: Option<u32>) -> Result<Raw> {
    use std::io::Read;
    let mut xml = vec![];
    let data = if data.starts_with(&[31, 139]) {
        flate2::read::GzDecoder::new(data)
            .take((32 << 20) + 1)
            .read_to_end(&mut xml)?;
        &xml
    } else {
        data
    };
    ensure!(data.len() <= 32 << 20, "SVG 文件过大");
    let mut opts = usvg::Options::default();
    opts.image_href_resolver.resolve_string = Box::new(|_, _| None);
    if data.windows(5).any(|s| s == b"<text") {
        static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
        opts.fontdb = FONTS
            .get_or_init(|| {
                let mut db = usvg::fontdb::Database::new();
                db.load_system_fonts();
                db.set_sans_serif_family("Microsoft YaHei UI");
                Arc::new(db)
            })
            .clone();
        opts.font_family = "Microsoft YaHei UI".into();
    }
    let tree = usvg::Tree::from_str(std::str::from_utf8(data)?, &opts)?;
    let size = tree.size();
    let (w, h) = dimensions(size.width(), size.height(), edge)?;
    let mut canvas = sk::Pixmap::new(w, h).context("SVG 画布过大")?;
    resvg::render(
        &tree,
        sk::Transform::from_scale(w as f32 / size.width(), h as f32 / size.height()),
        &mut canvas.as_mut(),
    );
    Ok(bitmap(canvas, "SVG · sRGB"))
}
// Only the compatible artboard inside an Illustrator file is rendered.
fn ai(data: &[u8], edge: Option<u32>) -> Result<Raw> {
    use hayro::{
        PixmapSettings, RenderCache, hayro_interpret::InterpreterSettings, hayro_syntax::Pdf,
    };
    let doc = Pdf::new(data.to_vec())
        .map_err(|_| anyhow::anyhow!("请在 Illustrator 存储 AI 时启用 PDF 兼容性"))?;
    let page = doc.pages().iter().next().context("AI 文件没有可用的画板")?;
    let (sw, sh) = page.render_dimensions();
    let (w, h) = dimensions(sw, sh, edge)?;
    let opt = PixmapSettings {
        x_scale: (w as f32 + 0.01) / sw,
        y_scale: (h as f32 + 0.01) / sh,
        bg_color: hayro::vello_cpu::color::palette::css::WHITE,
    };
    let settings = InterpreterSettings {
        font_resolver: Arc::new(|_| {
            static FONT: OnceLock<Option<Arc<Vec<u8>>>> = OnceLock::new();
            let font = FONT.get_or_init(|| {
                let path =
                    std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts/arial.ttf");
                std::fs::read(path).ok().map(Arc::new)
            });
            Some((font.clone()?, 0))
        }),
        ..Default::default()
    };
    let pixmap = hayro::render(
        page,
        &RenderCache::new(),
        &settings,
        &Default::default(),
        &opt,
    );
    ensure!(
        u32::from(pixmap.width()) == w && u32::from(pixmap.height()) == h,
        "AI 画板尺寸异常"
    );
    let px = pixmap
        .data_as_u8_slice()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| p.map(|c| c as f32 / 255.))
        .collect();
    let mut raw = Raw::new(w, h, px, 1, 13);
    raw.label = "AI · sRGB".into();
    Ok(raw)
}
fn path(p: &kurbo::BezPath) -> Option<sk::Path> {
    use kurbo::PathEl::*;
    let mut pb = sk::PathBuilder::new();
    for &e in p.elements() {
        match e {
            MoveTo(a) => pb.move_to(a.x as _, a.y as _),
            LineTo(a) => pb.line_to(a.x as _, a.y as _),
            QuadTo(a, b) => pb.quad_to(a.x as _, a.y as _, b.x as _, b.y as _),
            CurveTo(a, b, c) => {
                pb.cubic_to(a.x as _, a.y as _, b.x as _, b.y as _, c.x as _, c.y as _)
            }
            ClosePath => pb.close(),
        }
    }
    pb.finish()
}
fn eps(data: &[u8], edge: Option<u32>) -> Result<Raw> {
    use nakkash_postscript::{self as ps, Item};
    ensure!(data.len() <= 128 << 20, "EPS 文件过大");
    let page = ps::read(data)?;
    ensure!(
        !page.items.is_empty(),
        "EPS 没有可显示的图形，请将文字转为轮廓"
    );
    let (sw, sh) = (page.size.width as f32, page.size.height as f32);
    let (w, h) = dimensions(sw, sh, edge)?;
    let mut canvas = sk::Pixmap::new(w, h).context("EPS 画布过大")?;
    canvas.fill(sk::Color::WHITE);
    let scale = sk::Transform::from_scale(w as f32 / sw, h as f32 / sh);
    let matrix = |a: kurbo::Affine| {
        let [a, b, c, d, x, y] = a.as_coeffs().map(|v| v as f32);
        scale.pre_concat(sk::Transform::from_row(a, b, c, d, x, y))
    };
    let rule = |r: ps::FillRule| match r {
        ps::FillRule::NonZero => sk::FillRule::Winding,
        ps::FillRule::EvenOdd => sk::FillRule::EvenOdd,
    };
    let paint = |color: ps::Rgb| {
        let [r, g, b] = color.to_u8();
        let mut p = sk::Paint::default();
        p.set_color_rgba8(r, g, b, 255);
        p
    };
    let mut last = None;
    let mut mask = None;
    for item in &page.items {
        let clip = match item {
            Item::Fill { clip, .. } | Item::Stroke { clip, .. } | Item::Image { clip, .. } => *clip,
        };
        if last != clip {
            mask = None;
            let mut current = clip;
            while let Some(i) = current {
                let c = &page.clips[i];
                let p = path(&c.path).context("无效的 EPS 剪切路径")?;
                if let Some(m) = &mut mask {
                    sk::Mask::intersect_path(m, &p, rule(c.rule), true, scale);
                } else {
                    let mut m = sk::Mask::new(w, h).context("剪切区域过大")?;
                    m.fill_path(&p, rule(c.rule), true, scale);
                    mask = Some(m);
                }
                current = c.parent;
            }
            last = clip;
        }
        match item {
            Item::Fill {
                path: p,
                colour,
                rule: r,
                ..
            } => {
                if let Some(p) = path(p) {
                    canvas.fill_path(&p, &paint(*colour), rule(*r), scale, mask.as_ref());
                }
            }
            Item::Stroke {
                path: p,
                colour,
                style,
                transform,
                ..
            } => {
                if let Some(p) = path(p) {
                    let mut dash = style
                        .dash_pattern
                        .iter()
                        .map(|&v| v as f32)
                        .collect::<Vec<_>>();
                    if dash.len() % 2 == 1 {
                        dash.extend_from_within(..);
                    }
                    let stroke = sk::Stroke {
                        width: style.width as f32,
                        line_cap: match style.start_cap {
                            kurbo::Cap::Butt => sk::LineCap::Butt,
                            kurbo::Cap::Square => sk::LineCap::Square,
                            kurbo::Cap::Round => sk::LineCap::Round,
                        },
                        line_join: match style.join {
                            kurbo::Join::Bevel => sk::LineJoin::Bevel,
                            kurbo::Join::Miter => sk::LineJoin::Miter,
                            kurbo::Join::Round => sk::LineJoin::Round,
                        },
                        miter_limit: style.miter_limit as f32,
                        dash: sk::StrokeDash::new(dash, style.dash_offset as f32),
                    };
                    canvas.stroke_path(
                        &p,
                        &paint(*colour),
                        &stroke,
                        matrix(*transform),
                        mask.as_ref(),
                    );
                }
            }
            Item::Image {
                raster, transform, ..
            } => {
                let mut pix =
                    sk::Pixmap::new(raster.width, raster.height).context("无效的 EPS 位图")?;
                for (p, &[r, g, b, a]) in pix
                    .pixels_mut()
                    .iter_mut()
                    .zip(raster.pixels.as_chunks::<4>().0)
                {
                    *p = sk::ColorU8::from_rgba(r, g, b, a).premultiply();
                }
                canvas.draw_pixmap(
                    0,
                    0,
                    pix.as_ref(),
                    &sk::PixmapPaint::default(),
                    matrix(*transform),
                    mask.as_ref(),
                );
            }
        }
    }
    Ok(bitmap(
        canvas,
        if page.notes.is_empty() {
            "EPS · sRGB"
        } else {
            "EPS · 部分预览"
        },
    ))
}
