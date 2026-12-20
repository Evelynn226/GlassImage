//! Full-resolution export. The screen preview, zoom, glass, and UI never enter the file.
use super::{edit::Crop, extension};
use anyhow::{Context, Result, ensure};
use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageFormat as Format, ImageReader};
use std::{
    fs,
    io::{BufWriter, Cursor, Write},
    path::{Path, PathBuf},
    sync::mpsc,
    time::SystemTime,
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stamp(u64, SystemTime);
pub fn stamp(m: &fs::Metadata) -> Result<Stamp> {
    Ok(Stamp(m.len(), m.modified()?))
}
fn current(path: &Path) -> Result<Option<Stamp>> {
    match fs::metadata(path) {
        Ok(info) => Ok(Some(stamp(&info)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
pub fn format(path: &Path) -> Option<Format> {
    Some(match extension(path).as_str() {
        "png" => Format::Png,
        "jpg" | "jpeg" | "jfif" | "jpe" => Format::Jpeg,
        "webp" => Format::WebP,
        "bmp" => Format::Bmp,
        "tif" | "tiff" => Format::Tiff,
        _ => return None,
    })
}
pub fn replaceable(path: &Path, hdr: bool) -> bool {
    !hdr && matches!(
        format(path),
        Some(Format::Jpeg | Format::Png | Format::WebP | Format::Bmp)
    )
}

pub struct Export {
    pub source: PathBuf,
    pub original: Stamp,
    pub target: PathBuf,
    pub turn: i32,
    pub crop: Crop,
}
pub type Pending = mpsc::Receiver<Result<PathBuf>>;
impl Export {
    pub fn start(self) -> Result<Option<Pending>> {
        let existing = current(&self.target)?;
        let fmt = format(&self.target).context("请选择 PNG、JPEG、WebP、BMP 或 TIFF 扩展名")?;
        if existing.is_some() {
            use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
            let note = if fmt == Format::Jpeg {
                "JPEG 会重新压缩，透明区域将变为白色。"
            } else {
                ""
            };
            if MessageDialog::new().set_title("替换图片").set_level(MessageLevel::Warning)
                .set_description(format!("确定用编辑后的图片替换以下文件？\n{}\n\n将写入单张图片，不保留 EXIF、GPS 或图层。{note}此操作无法撤销。",self.target.display()))
                .set_buttons(MessageButtons::YesNo).show()!=MessageDialogResult::Yes{return Ok(None)}
        }
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("image-export".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(|| self.write(existing))
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("编码失败，原图未修改")));
                let _ = tx.send(result.map(|_| self.target));
            })?;
        Ok(Some(rx))
    }
    fn write(&self, existing: Option<Stamp>) -> Result<()> {
        let (data, meta) = super::read_source(&self.source)?;
        ensure!(
            stamp(&meta)? == self.original,
            "原图已更改，请重新打开后编辑"
        );
        let fmt = format(&self.target).context("不支持此输出格式")?;
        let replacing =
            existing.is_some() && self.source.canonicalize()? == self.target.canonicalize()?;
        let input = image::guess_format(&data).ok();
        if replacing {
            ensure!(
                input == Some(fmt) && replaceable(&self.source, false),
                "此格式请另存为新文件"
            );
            let animation = match fmt {
                Format::WebP => {
                    data.get(12..16) == Some(b"VP8X") && data.get(20).is_some_and(|f| f & 2 != 0)
                }
                Format::Png => data
                    .windows(4)
                    .take_while(|b| *b != b"IDAT")
                    .any(|b| b == b"acTL"),
                _ => false,
            };
            ensure!(!animation, "动图请另存为新文件，以保留原始帧");
        }
        let mut profile = None;
        // Keep exact channel values for ordinary PNG (including 16 bit) and ICC-tagged
        // photographs. Other sources use the viewer's SDR conversion at unit white.
        let keep = matches!(
            input,
            Some(Format::Png | Format::Jpeg | Format::WebP | Format::Bmp)
        ) && matches!(fmt, Format::Png | Format::Jpeg | Format::WebP)
            && !(input == Some(Format::Png)
                && data
                    .windows(4)
                    .take_while(|b| *b != b"IDAT")
                    .any(|b| b == b"cICP"));
        let image = if keep {
            let mut decoder = ImageReader::new(Cursor::new(&data))
                .with_guessed_format()?
                .into_decoder()?;
            let orientation = decoder
                .orientation()
                .unwrap_or(image::metadata::Orientation::NoTransforms);
            profile = decoder.icc_profile().ok().flatten();
            let mut img = DynamicImage::from_decoder(decoder)?;
            img.apply_orientation(orientation);
            img
        } else {
            let photo = glass_codec::load(&data, &extension(&self.source), 80.)?;
            ensure!(!replacing || !photo.hdr, "HDR 图片请另存为 SDR 副本");
            let rgba = image::RgbaImage::from_fn(photo.w, photo.h, |x, y| {
                let [r, g, b, a] = photo.pixels[(y * photo.w + x) as usize].map(half::f16::to_f32);
                let encode = |v: f32| glass_codec::srgb(v / a.max(1e-6));
                image::Rgba([encode(r), encode(g), encode(b), (a * 255.).round() as u8])
            });
            DynamicImage::ImageRgba8(rgba)
        };
        let image = transform(image, self.turn, self.crop)?;
        let parent = self.target.parent().context("无效的输出路径")?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        {
            let mut out = BufWriter::new(tmp.as_file_mut());
            match fmt {
                Format::Jpeg => {
                    let mut encoder =
                        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95);
                    if let Some(icc) = profile {
                        encoder.set_icc_profile(icc)?;
                    }
                    let rgba = image.into_rgba8();
                    let rgb = image::RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
                        let [r, g, b, a] = rgba.get_pixel(x, y).0.map(u32::from);
                        image::Rgb([r, g, b].map(|c| ((c * a + 255 * (255 - a) + 127) / 255) as u8))
                    });
                    encoder.encode_image(&rgb)?;
                }
                Format::Png => {
                    let mut enc = image::codecs::png::PngEncoder::new(&mut out);
                    if let Some(icc) = profile {
                        enc.set_icc_profile(icc)?;
                    }
                    image.write_with_encoder(enc)?;
                }
                Format::WebP => {
                    let mut enc = image::codecs::webp::WebPEncoder::new_lossless(&mut out);
                    if let Some(icc) = profile {
                        enc.set_icc_profile(icc)?;
                    }
                    DynamicImage::ImageRgba8(image.into_rgba8()).write_with_encoder(enc)?;
                }
                _ => image.write_to(&mut out, fmt)?,
            }
            out.flush()?;
        }
        tmp.as_file().sync_all()?;
        ensure!(
            current(&self.source)? == Some(self.original) && current(&self.target)? == existing,
            "保存期间文件已变化，请重新打开"
        );
        if existing.is_some() {
            tmp.persist(&self.target)?;
        } else {
            tmp.persist_noclobber(&self.target)?;
        }
        Ok(())
    }
}
fn transform(img: DynamicImage, turn: i32, c: Crop) -> Result<DynamicImage> {
    let img = match turn.rem_euclid(4) {
        1 => img.rotate90(),
        2 => img.rotate180(),
        3 => img.rotate270(),
        _ => img,
    };
    ensure!(
        c.left < c.right && c.top < c.bottom && c.right <= img.width() && c.bottom <= img.height(),
        "无效裁切范围"
    );
    let (w, h) = c.size();
    if (w, h) == (img.width(), img.height()) {
        Ok(img)
    } else {
        Ok(img.crop_imm(c.left, c.top, w, h))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crop_rotate_export_and_replace() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("原图.png");
        let image =
            image::RgbaImage::from_fn(16, 10, |x, y| image::Rgba([x as u8, y as u8, 42, 180]));
        image.save(&source).unwrap();
        let original = fs::read(&source).unwrap();
        let mut job = Export {
            source: source.clone(),
            original: current(&source).unwrap().unwrap(),
            turn: 1,
            crop: Crop {
                left: 2,
                top: 1,
                right: 8,
                bottom: 14,
            },
            target: source.clone(),
        };
        for ext in ["png", "jpg", "webp", "bmp", "tif"] {
            job.target = dir.path().join(format!("副本.{ext}"));
            job.write(None).unwrap();
            assert_eq!(image::image_dimensions(&job.target).unwrap(), (6, 13));
            assert_eq!(fs::read(&source).unwrap(), original);
        }
        job.target = source.clone();
        assert!(job.write(None).is_err());
        assert_eq!(fs::read(&source).unwrap(), original);
        job.write(Some(job.original)).unwrap();
        let saved = image::open(&source).unwrap().into_rgba8();
        assert_eq!(saved.get_pixel(0, 0), image.get_pixel(1, 7));
        assert_eq!(saved.get_pixel(5, 12), image.get_pixel(13, 2));
        assert!(job.write(Some(job.original)).is_err());
    }

    #[test]
    fn orientation_icc_and_sdr_copies() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "exif.jpg", "icc.jpg", "pq.avif", "rgb.heic", "rgb.psb", "hlg.png",
        ] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("codec/tests/data")
                .join(name);
            let source = dir.path().join(name);
            fs::copy(path, &source).unwrap();
            let (w, h) = if name == "exif.jpg" {
                (96, 128)
            } else {
                (128, 96)
            };
            let mut job = Export {
                original: current(&source).unwrap().unwrap(),
                source: source.clone(),
                turn: 0,
                crop: Crop::whole(w, h),
                target: dir.path().join(format!("{name}.png")),
            };
            job.write(None).unwrap();
            let photo = glass_codec::load(&fs::read(&job.target).unwrap(), "png", 80.).unwrap();
            assert_eq!((photo.w, photo.h, photo.hdr), (w, h, false));
            if name == "icc.jpg" {
                assert_eq!(photo.label, "ICC");
            }
            if name == "hlg.png" {
                job.target = source;
                assert!(job.write(Some(job.original)).is_err());
            }
        }
    }
}
