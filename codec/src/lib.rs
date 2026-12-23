pub mod animation;
mod camera;
mod heif;
mod input;
mod psd;
mod vector;
use anyhow::{Context, Result, ensure};
use half::f16;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
pub use input::{read_input, thumbnail_input};
use rayon::prelude::*;
use std::io::Cursor;

macro_rules! formats {
    ($($raw:literal),+) => {
        pub const RAW_EXT: &[&str] = &[$($raw),+];
        pub const EXT: &[&str] = &[
            "jpg", "jpeg", "jpe", "jfif", "png", "apng", "bmp", "gif", "webp", "ico", "avif", "heic",
            "heif", "hif", "jxl", "psd", "psb", "tif", "tiff", "hdr", "rgbe", "exr", "tga", "qoi", "dds", "ppm",
            "pbm", "pgm", "pam","svg","svgz","eps","ai","icon","icns", $($raw),+
        ];
    };
}
formats!(
    "cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "raf", "rw2", "orf", "ori", "pef",
    "dng", "rwl", "raw", "srw", "x3f", "3fr", "fff", "iiq", "mos", "mrw", "dcr", "kdc", "erf",
    "mef", "mdc", "gpr"
);
pub fn is_camera_raw(ext: &str) -> bool {
    RAW_EXT.iter().any(|s| s.eq_ignore_ascii_case(ext))
}
pub const CLSID: &str = "{5139C2BF-5B36-461C-A4C8-108667DF543D}";
pub const THUMB: &str = "{e357fccd-a995-4576-b01f-234630154e96}";
pub const MAX_BYTES: u64 = 1024 * 1024 * 1024;

pub struct Photo {
    pub w: u32,
    pub h: u32,
    pub label: String,
    pub icc_name: Option<String>,
    pub hdr: bool,
    pub pixels: Vec<[f16; 4]>,
}
struct Raw {
    w: u32,
    h: u32,
    rgba: Vec<[f32; 4]>,
    pri: u16,
    trc: u16,
    profile: Option<Vec<u8>>,
    gain: Option<heif::Gain>,
    hdr: bool,
    label: String,
}
impl Raw {
    fn new(w: u32, h: u32, rgba: Vec<[f32; 4]>, pri: u16, trc: u16) -> Self {
        Self {
            w,
            h,
            rgba,
            pri,
            trc,
            profile: None,
            gain: None,
            hdr: matches!(trc, 16 | 18),
            label: String::new(),
        }
    }
}
fn check(w: u32, h: u32, limit: usize) -> Result<()> {
    ensure!(
        w > 0 && h > 0 && w as usize * h as usize <= limit,
        "图片大小超限，最多 {} 万像素",
        limit / 10000
    );
    Ok(())
}
fn avif(data: &[u8], limit: usize) -> Result<Raw> {
    use avif_decode::Decoder;
    let dec = Decoder::from_avif(data)?;
    let (w, h) = dec.dimensions()?;
    check(w, h, limit)?;
    Ok(avif_pixels(data, dec.to_image()?))
}
fn avif_pixels(data: &[u8], (im, pri, trc): (avif_decode::Image, u16, u16)) -> Raw {
    use avif_decode::Image::*;
    macro_rules! convert {
        ($im:expr,$max:expr,$n:expr,$ty:ty) => {{
            let (buf, w, h) = $im.into_contiguous_buf();
            let px = bytemuck::cast_slice::<_, $ty>(&buf)
                .chunks_exact($n)
                .map(|c| {
                    let f = |i: usize| c[i] as f32 / $max;
                    if c.len() == 1 {
                        [f(0), f(0), f(0), 1.]
                    } else {
                        [f(0), f(1), f(2), if c.len() == 4 { f(3) } else { 1. }]
                    }
                })
                .collect();
            Raw::new(w as u32, h as u32, px, pri, trc)
        }};
    }
    let mut r = match im {
        Rgb8(i) => convert!(i, 255., 3, u8),
        Rgba8(i) => convert!(i, 255., 4, u8),
        Gray8(i) => convert!(i, 255., 1, u8),
        Rgb16(i) => convert!(i, 65535., 3, u16),
        Rgba16(i) => convert!(i, 65535., 4, u16),
        Gray16(i) => convert!(i, 65535., 1, u16),
    };
    // Read color properties from the HEIF item-property container only.
    fn boxes(mut s: &[u8], r: &mut Raw, depth: u8) {
        while s.len() >= 8 {
            let n = u32::from_be_bytes(s[..4].try_into().unwrap()) as usize;
            if n < 8 || n > s.len() {
                break;
            }
            let p = &s[8..n];
            match &s[4..8] {
                b"meta" if depth == 0 && p.len() >= 4 => boxes(&p[4..], r, 1),
                b"iprp" if depth == 1 => boxes(p, r, 2),
                b"ipco" if depth == 2 => boxes(p, r, 3),
                b"colr" if depth == 3 && p.len() >= 11 => match &p[..4] {
                    b"nclx" => {
                        let pri = u16::from_be_bytes([p[4], p[5]]);
                        let trc = u16::from_be_bytes([p[6], p[7]]);
                        if pri != 2 {
                            r.pri = pri
                        }
                        if trc != 2 {
                            r.trc = trc;
                            r.hdr = matches!(trc, 16 | 18)
                        }
                    }
                    b"prof" | b"rICC" if n < 16 << 20 => r.profile = Some(p[4..].to_vec()),
                    _ => (),
                },
                _ => (),
            }
            s = &s[n..];
        }
    }
    boxes(data, &mut r, 0);
    r
}
fn jxl(data: &[u8], limit: usize) -> Result<Raw> {
    use jxl_oxide::*;
    let mut im = JxlImage::builder()
        .alloc_tracker(AllocTracker::with_limit(limit * 20))
        .read(data)
        .map_err(anyhow::Error::from_boxed)?;
    check(im.width(), im.height(), limit)?;
    jxl_frame(&mut im, 0, limit)
}
fn jxl_frame(im: &mut jxl_oxide::JxlImage, index: usize, limit: usize) -> Result<Raw> {
    use jxl_oxide::*;
    let hdr = im.hdr_type();
    let mut code = im.rendered_cicp();
    if code.is_none() || im.pixel_format().has_black() {
        im.request_color_encoding(EnumColourEncoding::srgb_linear(RenderingIntent::Relative));
        code = Some([1, 8, 0, 1]);
    }
    let [pri, trc, ..] = code.unwrap();
    let frame = im.render_frame(index).map_err(anyhow::Error::from_boxed)?;
    let mut s = frame.stream();
    let (w, h, n) = (s.width(), s.height(), s.channels() as usize);
    check(w, h, limit)?;
    ensure!((1..=4).contains(&n), "不支持的 JXL 通道");
    let mut px = Vec::with_capacity(w as usize * h as usize);
    let mut line = vec![0f32; w as usize * n];
    for _ in 0..h {
        ensure!(s.write_to_buffer(&mut line) == line.len(), "JXL 数据不完整");
        px.extend(line.chunks_exact(n).map(|c| match *c {
            [v] => [v, v, v, 1.],
            [v, a] => [v, v, v, a],
            [r, g, b] => [r, g, b, 1.],
            _ => [c[0], c[1], c[2], c[3]],
        }));
    }
    let mut raw = Raw::new(w, h, px, pri.into(), trc.into());
    raw.hdr |= hdr.is_some();
    Ok(raw)
}
fn decode(data: &[u8], ext: &str, limit: usize, with_gain: bool) -> Result<Raw> {
    ensure!(!ext.eq_ignore_ascii_case("pdf"), "不支持 PDF 文件");
    if let Some(v) = vector::read(data, ext, None) {
        return v;
    }
    if is_camera_raw(ext) {
        return camera::read(data, limit);
    }
    if data.starts_with(b"8BPS") {
        return psd::read(data, limit);
    }
    if data.starts_with(&[0xff, 0x0a]) || data.get(4..8) == Some(b"JXL ") {
        return jxl(data, limit);
    }
    if data.get(4..8) == Some(b"ftyp") {
        return heif::decode(data, limit, with_gain).or_else(|err| {
            if animation::avis(data) {
                animation::poster(data, limit)
            } else {
                Err(err)
            }
        });
    }
    let mut reader = ImageReader::new(Cursor::new(data)).with_guessed_format()?;
    if reader.format().is_none() {
        reader.set_format(ImageFormat::from_extension(ext).context("未知图片格式")?)
    }
    let fmt = reader.format();
    let mut limits = image::Limits::default();
    limits.max_alloc = Some((limit * 16) as u64);
    reader.limits(limits);
    let mut dec = reader.into_decoder()?;
    let (w, h) = dec.dimensions();
    check(w, h, limit)?;
    let profile = dec.icc_profile().ok().flatten();
    let orientation = dec
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(dec)?;
    img.apply_orientation(orientation);
    let color = img.color_space();
    let (w, h) = (img.width(), img.height());
    let mut r = Raw::new(
        w,
        h,
        bytemuck::allocation::cast_vec(img.into_rgba32f().into_raw()),
        color.primaries as u16,
        color.transfer as u16,
    );
    r.profile = profile;
    if matches!(fmt, Some(ImageFormat::Hdr | ImageFormat::OpenExr)) {
        r.trc = 8;
        r.hdr = true;
        if fmt == Some(ImageFormat::OpenExr) {
            // OpenEXR attributes are little-endian. Only use a complete chromaticities attribute.
            let key = b"chromaticities\0chromaticities\0\x20\0\0\0";
            let hdr = &data[..data.len().min(65536)];
            if let Some(i) = hdr.windows(key.len()).position(|b| b == key)
                && let Some(bytes) = hdr.get(i + key.len()..i + key.len() + 32)
            {
                let xy = bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .copied()
                    .map(f32::from_le_bytes)
                    .collect::<Vec<_>>();
                let near = |reference: [f32; 8]| {
                    xy.iter().zip(reference).all(|(a, b)| (a - b).abs() < 0.001)
                };
                if near([0.708, 0.292, 0.17, 0.797, 0.131, 0.046, 0.3127, 0.329]) {
                    r.pri = 9;
                } else if near([0.68, 0.32, 0.265, 0.69, 0.15, 0.06, 0.3127, 0.329]) {
                    r.pri = 12;
                } else if near([0.713, 0.293, 0.165, 0.830, 0.128, 0.044, 0.32168, 0.33767]) {
                    r.pri = 100;
                    r.label = "ACEScg".into();
                }
            }
        }
    }
    if fmt == Some(ImageFormat::Png) {
        let mut s = &data[8..];
        while s.len() >= 12 {
            let n = u32::from_be_bytes(s[..4].try_into().unwrap()) as usize;
            if n + 12 > s.len() || &s[4..8] == b"IDAT" {
                break;
            }
            if &s[4..8] == b"cICP" && n == 4 {
                r.pri = s[8].into();
                r.trc = s[9].into();
                r.hdr = matches!(r.trc, 16 | 18);
                break;
            }
            s = &s[12 + n..]
        }
    }
    Ok(r)
}
pub fn linear(x: f32) -> f32 {
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}
pub fn srgb(v: f32) -> u8 {
    let x = if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1. / 2.4) - 0.055
    };
    (x * 255. + 0.5) as u8
}
fn eotf(v: f32, t: u16) -> f32 {
    match t {
        8 => v,
        16 => {
            let p = v.max(0.).powf(32. / 2523.);
            ((p - 3424. / 4096.).max(0.) / (2413. / 128. - 2392. / 128. * p)).powf(16384. / 2610.)
                * 125.
        }
        18 => {
            if v <= 0.5 {
                v * v / 3.
            } else {
                (((v - 0.5599107) / 0.17883277).exp() + 0.28466892) / 12.
            }
        }
        1 | 6 | 14 | 15 => {
            if v < 0.081 {
                v / 4.5
            } else {
                ((v + 0.099) / 1.099).powf(1. / 0.45)
            }
        }
        4 => v.powf(2.2),
        5 => v.powf(2.8),
        _ => linear(v),
    }
}
fn gamut([r, g, b]: [f32; 3], p: u16) -> [f32; 3] {
    match p {
        // ACEScg (AP1, D60) to D65 linear sRGB, including Bradford adaptation.
        100 => [
            1.70505 * r - 0.62179 * g - 0.08326 * b,
            -0.13026 * r + 1.1408 * g - 0.01054 * b,
            -0.024 * r - 0.12897 * g + 1.15297 * b,
        ],
        9 => [
            1.660491 * r - 0.587641 * g - 0.07285 * b,
            -0.12455 * r + 1.1329 * g - 0.00835 * b,
            -0.018151 * r - 0.100579 * g + 1.11873 * b,
        ],
        12 => [
            1.22494 * r - 0.22494 * g,
            -0.042057 * r + 1.042057 * g,
            -0.019638 * r - 0.078636 * g + 1.098274 * b,
        ],
        _ => [r, g, b],
    }
}
fn apply_icc(raw: &mut Raw) -> Result<Option<String>> {
    use moxcms::*;
    let src = ColorProfile::new_from_slice(raw.profile.as_ref().unwrap())?;
    let mut dst = ColorProfile::new_srgb();
    dst.cicp = None;
    let linear = Some(ToneReprCurve::Parametric(vec![1.]));
    dst.red_trc = linear.clone();
    dst.green_trc = linear.clone();
    dst.blue_trc = linear;
    let tx = src.create_transform_f32(Layout::Rgba, &dst, Layout::Rgba, Default::default())?;
    let mut result = vec![[0f32; 4]; raw.rgba.len()];
    tx.transform(
        bytemuck::cast_slice(&raw.rgba),
        bytemuck::cast_slice_mut(&mut result),
    )?;
    raw.rgba = result;
    raw.pri = 1;
    raw.trc = 8;
    if raw.label.is_empty() {
        raw.label = "ICC".into();
    }
    let description = src.description.and_then(|text| match text {
        ProfileText::PlainString(s) => Some(s),
        ProfileText::Description(d) => Some(if d.unicode_string.is_empty() {
            d.ascii_string
        } else {
            d.unicode_string
        }),
        ProfileText::Localizable(entries) => entries
            .into_iter()
            .min_by_key(|s| match s.language.as_str() {
                "zh" => 0,
                "en" => 1,
                _ => 2,
            })
            .map(|s| s.value),
    });
    Ok(description
        .map(|s| {
            s.chars()
                .filter(|c| !c.is_control())
                .take(64)
                .collect::<String>()
        })
        .filter(|s| !s.trim().is_empty()))
}
// scRGB uses 80 cd/m² for 1.0. A soft shoulder keeps luminance ratios through highlights.
fn map(mut c: [f32; 3], hdr: bool, peak: f32) -> [f32; 3] {
    let sdr = peak <= 80.;
    if hdr {
        let top = peak.max(80.) / 80.;
        let k = if sdr { 0.52 } else { top * 0.7 };
        let y = (0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]).max(0.);
        let gain = if sdr { 80. / 203. } else { 1. };
        let v = y * gain;
        let scale = if v > k {
            (k + (top - k) * (v - k) / (v + top - 2. * k)) / y
        } else {
            gain
        };
        c = c.map(|f| f * scale);
    }
    if sdr {
        let y = (0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]).clamp(0., 1.);
        let mut s = 1f32;
        for x in c {
            if x < 0. {
                s = s.min(y / (y - x))
            } else if x > 1. {
                s = s.min((1. - y) / (x - y))
            }
        }
        c = c.map(|x| (y + s * (x - y)).clamp(0., 1.));
    }
    c
}
fn convert(mut raw: Raw, peak: f32, white: f32) -> Photo {
    let mut icc_name = None;
    if !raw.hdr && raw.profile.is_some() {
        match apply_icc(&mut raw) {
            Ok(name) => icc_name = name,
            Err(_) => raw.label = "ICC 回退".into(),
        }
    }
    if raw.label.is_empty() {
        let space = match raw.pri {
            9 => "BT.2020",
            12 => "P3",
            _ => "sRGB",
        };
        raw.label = match raw.trc {
            16 => format!("PQ · {space}"),
            18 => format!("HLG · {space}"),
            8 => format!("线性 {space}"),
            _ => space.into(),
        };
    }
    let boost = raw
        .gain
        .as_ref()
        .map(|g| g.weight(peak / (80. * white.max(1.))))
        .unwrap_or(0.);
    if let Some(gain) = &raw.gain {
        if let Some(icc) = &icc_name {
            raw.label.clone_from(icc);
        }
        raw.label.push_str(" · ");
        raw.label.push_str(gain.name());
    }
    let f = |(index, p): (usize, &[f32; 4])| {
        let a = p[3].clamp(0., 1.);
        let mut c = [p[0], p[1], p[2]].map(|v| eotf(v, raw.trc));
        if raw.trc == 18 {
            let y = if raw.pri == 9 {
                0.2627 * c[0] + 0.678 * c[1] + 0.0593 * c[2]
            } else {
                0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
            };
            let scale = 12.5 * y.max(0.).powf(0.2);
            c = c.map(|x| x * scale);
        } else if raw.hdr && raw.trc == 8 {
            c = c.map(|x| x * 203. / 80.)
        }
        if let Some(gain) = &raw.gain
            && boost > 0.
        {
            c = gain
                .apply(c, index, raw.w as usize, boost)
                .map(|v| v * white);
        }
        let absolute = raw.hdr || boost > 0.;
        let [r, g, b] = map(gamut(c, raw.pri), absolute, peak);
        {
            let gain = if absolute && peak > 80. { a } else { a * white };
            [r * gain, g * gain, b * gain, a]
        }
        .map(|x| {
            f16::from_f32(if x.is_finite() {
                x.clamp(-125., 125.)
            } else {
                0.
            })
        })
    };
    let pixels = if raw.rgba.len() > 300000 {
        raw.rgba.par_iter().enumerate().map(f).collect()
    } else {
        raw.rgba.iter().enumerate().map(f).collect()
    };
    Photo {
        w: raw.w,
        h: raw.h,
        label: raw.label,
        icc_name,
        hdr: raw.hdr || raw.gain.is_some(),
        pixels,
    }
}
pub fn load(data: &[u8], ext: &str, peak: f32) -> Result<Photo> {
    load_with_white(data, ext, peak, 1.)
}
pub fn load_with_white(data: &[u8], ext: &str, peak: f32, white: f32) -> Result<Photo> {
    ensure!(data.len() as u64 <= MAX_BYTES, "文件超过 1 GiB");
    Ok(convert(decode(data, ext, 100_000_000, true)?, peak, white))
}
pub fn thumbnail(data: &[u8], edge: u32) -> Result<(u32, u32, Vec<u8>)> {
    thumbnail_named(data, edge, "")
}
pub fn thumbnail_named(data: &[u8], edge: u32, ext: &str) -> Result<(u32, u32, Vec<u8>)> {
    ensure!(!ext.eq_ignore_ascii_case("pdf"), "不支持 PDF 文件");
    ensure!((1..=4096).contains(&edge), "无效尺寸");
    let hint = if data.len() >= 18
        && matches!(data[2], 1 | 2 | 3 | 9 | 10 | 11)
        && matches!(data[16], 8 | 16 | 24 | 32)
    {
        "tga"
    } else {
        ""
    };
    let mut raw = if let Some(v) = vector::read(data, ext, Some(edge)) {
        v?
    } else if camera::signature(data) {
        camera::preview(data, 40_000_000).or_else(|_| camera::read(data, 40_000_000))?
    } else {
        decode(data, hint, 40_000_000, false).or_else(|e| {
            if matches!(data.get(..4), Some(b"II*\0" | b"MM\0*")) {
                camera::read(data, 40_000_000).or(Err(e))
            } else {
                Err(e)
            }
        })?
    };
    let scale = (edge as f64 / raw.w.max(raw.h) as f64).min(1.);
    if scale < 1. {
        let w = (raw.w as f64 * scale).round().max(1.) as u32;
        let h = (raw.h as f64 * scale).round().max(1.) as u32;
        let buf =
            image::Rgba32FImage::from_raw(raw.w, raw.h, bytemuck::allocation::cast_vec(raw.rgba))
                .unwrap();
        raw.rgba = bytemuck::allocation::cast_vec(
            image::imageops::resize(&buf, w, h, image::imageops::FilterType::Triangle).into_raw(),
        );
        raw.w = w;
        raw.h = h;
    }
    let p = convert(raw, 80., 1.);
    let mut out = Vec::with_capacity(p.pixels.len() * 4);
    for px in p.pixels {
        let [r, g, b, a] = px.map(f16::to_f32);
        let f = |v: f32| (srgb(v / a.max(0.00001)) as f32 * a).round() as u8;
        out.extend([f(b), f(g), f(r), (a * 255.).round() as u8]);
    }
    Ok((p.w, p.h, out))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pq_reference() {
        assert!((eotf(0.5080784, 16) * 80. - 100.).abs() < 0.05);
        assert_eq!(eotf(1., 16), 125.);
    }
    #[test]
    fn hlg_reference() {
        assert!((eotf(0.75, 18).powf(1.2) * 1000. - 203.).abs() < 1.)
    }
    #[test]
    fn gamut_white() {
        for id in [9, 12, 100] {
            for f in gamut([1.; 3], id) {
                assert!((f - 1.).abs() < 0.00001)
            }
        }
    }
    #[test]
    fn hdr_headroom() {
        assert!(map([6.; 3], true, 1000.)[0] > 5.);
        assert!(map([6.; 3], true, 80.)[0] < 1.)
    }
    #[test]
    fn srgb_roundtrip() {
        for v in 0..=255 {
            assert_eq!(srgb(linear(v as f32 / 255.)), v)
        }
    }
    #[test]
    fn malformed() {
        for x in [b"8BPS".as_slice(), &[255, 10], &[0; 12]] {
            assert!(load(x, "", 80.).is_err())
        }
    }
}
