//! RAW codecs are optional Windows Imaging Component extensions.
use super::*;
use image::metadata::Orientation;
use windows::Win32::{Foundation::RPC_E_CHANGED_MODE, Graphics::Imaging::*, System::Com::*};

pub(super) fn signature(data: &[u8]) -> bool {
    data.get(8..12) == Some(b"CR\x02\0")
        || data.get(4..12) == Some(b"ftypcrx ")
        || matches!(
            data.get(..4),
            Some(b"IIRO" | b"IIRS" | b"MMOR" | b"IIU\0" | b"FOVb" | b"FUJI")
        )
}
struct Apartment(bool);
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() }
        }
    }
}
fn wic(data: &[u8], limit: usize) -> Result<Raw> {
    // Release every interface before dropping the borrowed input buffer.
    let (w, h, bytes) = unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED);
        if init != RPC_E_CHANGED_MODE {
            init.ok()?;
        }
        let _apt = Apartment(init.is_ok());
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(data)?;
        let decoder = factory.CreateDecoderFromStream(
            &stream,
            std::ptr::null(),
            WICDecodeMetadataCacheOnDemand,
        )?;
        // A generic TIFF decoder can return a Bayer mosaic or tiny thumbnail.
        ensure!(
            decoder.GetContainerFormat()? != GUID_ContainerFormatTiff,
            "仅识别到 TIFF 容器"
        );
        let frame = decoder.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        check(w, h, limit)?;
        let rgb = WICConvertBitmapSource(&GUID_WICPixelFormat24bppRGB, &frame)?;
        let mut bytes = vec![0; w as usize * h as usize * 3];
        rgb.CopyPixels(std::ptr::null(), w * 3, &mut bytes)?;
        (w, h, bytes)
    };
    let mut img =
        DynamicImage::ImageRgb8(image::RgbImage::from_raw(w, h, bytes).context("RAW 尺寸不符")?);
    if let Some(o) = Orientation::from_exif_chunk(data) {
        img.apply_orientation(o)
    }
    let mut raw = Raw::new(
        img.width(),
        img.height(),
        bytemuck::allocation::cast_vec(img.into_rgba32f().into_raw()),
        1,
        13,
    );
    raw.label = "RAW · Windows".into();
    Ok(raw)
}

// Only probe bounded JPEG headers, then try the largest candidates first.
pub(super) fn preview(data: &[u8], limit: usize) -> Result<Raw> {
    let mut choices = Vec::new();
    for (start, _) in data
        .windows(4)
        .enumerate()
        .filter(|(_, p)| {
            p[..3] == [255, 216, 255] && matches!(p[3], 0xe0..=0xef | 0xdb | 0xc0 | 0xc2 | 0xfe)
        })
        .take(128)
    {
        let jpeg = &data[start..];
        let header = &jpeg[..jpeg.len().min(256 * 1024)];
        if let Ok((w, h)) =
            ImageReader::with_format(Cursor::new(header), ImageFormat::Jpeg).into_dimensions()
            && check(w, h, limit).is_ok()
        {
            choices.push((w as usize * h as usize, start));
        }
    }
    choices.sort_unstable_by(|a, b| b.cmp(a));
    for (_, start) in choices.into_iter().take(6) {
        let mut reader = ImageReader::with_format(Cursor::new(&data[start..]), ImageFormat::Jpeg);
        let mut limits = image::Limits::default();
        limits.max_alloc = Some((limit * 8) as u64);
        reader.limits(limits);
        let Ok(mut dec) = reader.into_decoder() else {
            continue;
        };
        let profile = dec.icc_profile().ok().flatten();
        let orientation = Orientation::from_exif_chunk(data).or_else(|| dec.orientation().ok());
        let Ok(mut img) = DynamicImage::from_decoder(dec) else {
            continue;
        };
        if let Some(o) = orientation {
            img.apply_orientation(o);
        }
        let mut raw = Raw::new(
            img.width(),
            img.height(),
            bytemuck::allocation::cast_vec(img.into_rgba32f().into_raw()),
            1,
            13,
        );
        raw.profile = profile;
        raw.label = "RAW · 内嵌预览".into();
        return Ok(raw);
    }
    if data.starts_with(b"FOVb") {
        return x3f(data, limit).context("没有可用的 X3F 预览");
    }
    anyhow::bail!("没有可用的 JPEG 预览")
}
// Older Foveon cameras store a padded, uncompressed RGB thumbnail (type 2:3).
fn x3f(data: &[u8], limit: usize) -> Option<Raw> {
    fn number(b: &[u8], i: usize) -> Option<usize> {
        Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
    }
    let directory = data.get(number(data, data.len().checked_sub(4)?)?..)?;
    if directory.get(..4)? != b"SECd" {
        return None;
    }
    let count = number(directory, 8)?.min(256);
    let mut best = None;
    for entry in directory.get(12..12 + count * 12)?.as_chunks::<12>().0 {
        if &entry[8..] != b"IMAG" {
            continue;
        }
        let i = number(entry, 0)?;
        let block = data.get(i..i + number(entry, 4)?)?;
        if block.get(..4)? != b"SECi" || number(block, 8)? != 2 || number(block, 12)? != 3 {
            continue;
        }
        let (w, h, stride) = (number(block, 16)?, number(block, 20)?, number(block, 24)?);
        if w == 0
            || h == 0
            || w * h > limit
            || stride < w * 3
            || block.len().checked_sub(28)? / stride < h
        {
            continue;
        }
        if best.as_ref().is_none_or(|(a, b, _, _)| w * h > a * b) {
            best = Some((w, h, stride, block));
        }
    }
    let (w, h, stride, block) = best?;
    let pixels = block[28..]
        .chunks_exact(stride)
        .take(h)
        .flat_map(|row| {
            row[..w * 3]
                .as_chunks::<3>()
                .0
                .iter()
                .map(|&[r, g, b]| [r as f32 / 255., g as f32 / 255., b as f32 / 255., 1.])
        })
        .collect();
    let mut raw = Raw::new(w as u32, h as u32, pixels, 1, 13);
    raw.label = "RAW · 内嵌预览".into();
    Some(raw)
}
pub(super) fn read(data: &[u8], limit: usize) -> Result<Raw> {
    wic(data, limit)
        .or_else(|_| preview(data, limit))
        .context("无法解码此 RAW，请在设置 → 关于中获取 RAW 扩展")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn embedded_jpeg() {
        let mut data = b"FUJIFILMCCD-RAW ".to_vec();
        data.extend(include_bytes!("../tests/data/rgb.jpg"));
        let r = preview(&data, 13000).unwrap();
        assert_eq!((r.w, r.h), (128, 96));
        assert!(preview(&data, 128).is_err());
        assert!(preview(b"II*\0\xff\xd8\xff\xe0", 100).is_err());
    }
    #[test]
    fn local_raw() {
        let Some(dir) = std::env::var_os("GLASS_TEST_RAW") else {
            return;
        };
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let p = entry.path();
            let ext = p
                .extension()
                .unwrap_or_default()
                .to_str()
                .unwrap_or_default();
            if !is_camera_raw(ext) {
                continue;
            }
            let data = std::fs::read(&p).unwrap();
            let mut worked = false;
            for (name, decode) in [
                ("wic", wic as fn(&[u8], usize) -> Result<Raw>),
                ("preview", preview),
            ] {
                match decode(&data, 100_000_000) {
                    Ok(r) => {
                        worked = true;
                        println!("{ext} {name} {} × {}", r.w, r.h);
                    }
                    Err(e) => println!("{ext} {name} {e:#}"),
                }
            }
            assert!(worked, "{ext}");
        }
    }
}
