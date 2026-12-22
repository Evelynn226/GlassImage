use image::{ImageDecoder, ImageFormat, ImageReader, Limits, RgbaImage};
use std::io::Cursor;
use std::mem;
use std::ptr;
use windows::core::HRESULT;
use windows::Win32::Foundation::{E_INVALIDARG, E_OUTOFMEMORY};
use windows::Win32::Graphics::Gdi::{
    CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::UI::Shell::WTS_E_FAILEDEXTRACTION;

const MAX_COVER_BYTES: usize = 16 * 1024 * 1024;
const MAX_SOURCE_EDGE: u32 = 4096;
const MAX_SOURCE_PIXELS: u64 = 12 * 1024 * 1024;
const MAX_DECODE_ALLOC: u64 = 128 * 1024 * 1024;
const MAX_THUMB_EDGE: u32 = 1024;
const INVALID_COVER: HRESULT = WTS_E_FAILEDEXTRACTION;

pub(crate) struct Bitmap(HBITMAP);

impl Bitmap {
    pub(crate) fn into_raw(self) -> HBITMAP {
        let raw = self.0;
        mem::forget(self);
        raw
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}

pub(crate) fn from_cover(bytes: &[u8], cx: u32) -> Result<Bitmap, HRESULT> {
    let image = pixels(bytes, cx)?;
    from_bgra(image)
}

pub(crate) fn from_bgra(image: RgbaImage) -> Result<Bitmap, HRESULT> {
    let (width, height) = image.dimensions();
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            // A negative height makes the first buffer row the top row of the DIB.
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = ptr::null_mut();
    let handle = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) }
        .map_err(|error| {
            if error.code().is_err() {
                error.code()
            } else {
                E_OUTOFMEMORY
            }
        })?;
    let bitmap = Bitmap(handle);
    if bits.is_null() {
        return Err(E_OUTOFMEMORY);
    }
    let pixels = image.as_raw();
    // A 32-bpp DIB has a DWORD-aligned stride of exactly width * 4, so the entire BGRA buffer
    // copies directly. The DIB is new, hasn't been selected into a DC and is owned by bitmap.
    unsafe { ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u8>(), pixels.len()) };
    Ok(bitmap)
}

fn check_dimensions(width: u32, height: u32) -> Result<(), HRESULT> {
    if width == 0
        || height == 0
        || width > MAX_SOURCE_EDGE
        || height > MAX_SOURCE_EDGE
        || u64::from(width) * u64::from(height) > MAX_SOURCE_PIXELS
    {
        Err(INVALID_COVER)
    } else {
        Ok(())
    }
}

// VP8X may declare a small WebP canvas with a larger VP8 bitstream. image-webp checks the
// dimensions match *after* allocating the VP8 buffers, so preflight actual VP8 frame headers in
// the RIFF container (including animation subchunks) before passing it to the decoder.
fn check_webp(bytes: &[u8]) -> Result<&[u8], HRESULT> {
    let riff_size = read_le_u32(bytes.get(4..8).ok_or(INVALID_COVER)?)? as usize;
    let end = riff_size.checked_add(8).ok_or(INVALID_COVER)?;
    let bytes = bytes.get(..end).ok_or(INVALID_COVER)?;
    check_webp_chunks(bytes.get(12..).ok_or(INVALID_COVER)?, true)?;
    Ok(bytes)
}

fn read_le_u32(bytes: &[u8]) -> Result<u32, HRESULT> {
    Ok(u32::from_le_bytes(
        bytes.try_into().map_err(|_| INVALID_COVER)?,
    ))
}

fn check_webp_chunks(mut bytes: &[u8], outer: bool) -> Result<(), HRESULT> {
    // Each chunk consumes at least 8 bytes. Only top-level ANMF chunks introduce another level.
    while !bytes.is_empty() {
        let header = bytes.get(..8).ok_or(INVALID_COVER)?;
        let size = read_le_u32(&header[4..])? as usize;
        let end = 8usize.checked_add(size).ok_or(INVALID_COVER)?;
        let payload = bytes.get(8..end).ok_or(INVALID_COVER)?;
        match &header[..4] {
            b"VP8 " => {
                let header = payload.get(..10).ok_or(INVALID_COVER)?;
                if header[0] & 1 != 0 || header[3..6] != [0x9d, 0x01, 0x2a] {
                    return Err(INVALID_COVER);
                }
                let width = u16::from_le_bytes([header[6], header[7]]) & 0x3fff;
                let height = u16::from_le_bytes([header[8], header[9]]) & 0x3fff;
                check_dimensions(width.into(), height.into())?;
            }
            b"ANMF" if outer => {
                check_webp_chunks(payload.get(16..).ok_or(INVALID_COVER)?, false)?;
            }
            _ => {}
        }
        let padded_end = end.checked_add(size & 1).ok_or(INVALID_COVER)?;
        bytes = bytes.get(padded_end..).ok_or(INVALID_COVER)?;
    }
    Ok(())
}

fn pixels(bytes: &[u8], cx: u32) -> Result<RgbaImage, HRESULT> {
    if cx == 0 {
        return Err(E_INVALIDARG);
    }
    if bytes.len() > MAX_COVER_BYTES {
        return Err(INVALID_COVER);
    }
    // EPUB media-type is advisory. Decode only the five supported raster signatures.
    let format = image::guess_format(bytes).map_err(|_| INVALID_COVER)?;
    let bytes = match format {
        ImageFormat::WebP => check_webp(bytes)?,
        ImageFormat::Bmp | ImageFormat::Gif | ImageFormat::Jpeg | ImageFormat::Png => bytes,
        _ => return Err(INVALID_COVER),
    };
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SOURCE_EDGE);
    limits.max_image_height = Some(MAX_SOURCE_EDGE);
    limits.max_alloc = Some(MAX_DECODE_ALLOC);

    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder().map_err(|_| INVALID_COVER)?;
    let (width, height) = decoder.dimensions();
    check_dimensions(width, height)?;
    // Explicitly reserve the decoded buffer in the allocation budget, as ImageReader::decode
    // does. The libimage per-codec allocation limit is best-effort; strict edges, pixel count,
    // compressed byte limits and the WebP bitstream check apply regardless of codec support.
    limits
        .reserve(decoder.total_bytes())
        .map_err(|_| INVALID_COVER)?;
    decoder.set_limits(limits).map_err(|_| INVALID_COVER)?;
    let mut image = image::DynamicImage::from_decoder(decoder)
        .map_err(|_| INVALID_COVER)?
        .into_rgba8();

    // The backing store is still an RgbaImage for the resizer (which operates on channels
    // independently), but the bytes become premultiplied BGRA before filtering to avoid halos.
    for pixel in image.as_mut().as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        pixel.swap(0, 2);
        for component in &mut pixel[..3] {
            *component = ((u16::from(*component) * alpha + 127) / 255) as u8;
        }
    }
    let long_edge = width.max(height);
    let target = cx.min(MAX_THUMB_EDGE);
    if long_edge <= target {
        return Ok(image);
    }
    let scale = |n: u32| ((n * target + long_edge / 2) / long_edge).max(1);
    Ok(image::imageops::thumbnail(
        &image,
        scale(width),
        scale(height),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageEncoder;

    fn png(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
        let mut bytes = vec![];
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(pixels, width, height, image::ExtendedColorType::Rgba8)
            .unwrap();
        bytes
    }

    #[test]
    fn computes_premultiplied_bgra_and_does_not_enlarge() {
        let bytes = png(1, 2, &[200, 100, 50, 128, 4, 5, 6, 255]);
        let image = pixels(&bytes, u32::MAX).unwrap();
        assert_eq!(image.dimensions(), (1, 2));
        assert_eq!(image.as_raw(), &[25, 50, 100, 128, 6, 5, 4, 255]);
    }

    #[test]
    fn scales_with_alpha_and_caps_size() {
        let bytes = png(2, 1, &[200, 0, 0, 255, 0, 0, 255, 0]);
        let image = pixels(&bytes, 1).unwrap();
        assert_eq!(image.dimensions(), (1, 1));
        assert_eq!(image.as_raw(), &[0, 0, 100, 128]);

        let width = MAX_THUMB_EDGE * 2;
        let bytes = png(width, 2, &vec![255; width as usize * 2 * 4]);
        assert_eq!(
            pixels(&bytes, u32::MAX).unwrap().dimensions(),
            (MAX_THUMB_EDGE, 1)
        );
    }

    #[test]
    fn rejects_invalid_data_and_excessive_dimensions() {
        assert!(pixels(b"not a picture", 256).is_err());
        assert!(pixels(b"invalid", 0).is_err());
        let width = MAX_SOURCE_EDGE + 1;
        let bytes = png(width, 1, &vec![0; width as usize * 4]);
        assert!(pixels(&bytes, 256).is_err());
        assert!(check_dimensions(MAX_SOURCE_EDGE, MAX_SOURCE_EDGE).is_err());
    }

    #[test]
    fn accepts_jpeg_gif_and_bmp() {
        for format in [ImageFormat::Jpeg, ImageFormat::Gif, ImageFormat::Bmp] {
            let source = image::RgbImage::from_pixel(2, 3, image::Rgb([240, 45, 20]));
            let mut bytes = Cursor::new(Vec::new());
            image::DynamicImage::ImageRgb8(source)
                .write_to(&mut bytes, format)
                .unwrap();
            let result = pixels(bytes.get_ref(), 256).unwrap();
            assert_eq!(result.dimensions(), (2, 3));
            let [b, g, r, a] = result.get_pixel(0, 0).0;
            assert!(b < 30 && g > 35 && g < 55 && r > 230);
            assert_eq!(a, 255);
        }
    }

    #[test]
    fn accepts_lossless_webp_and_rejects_oversized_vp8_frame_header() {
        let mut bytes = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut bytes)
            .write_image(&[20, 40, 60, 255], 1, 1, image::ExtendedColorType::Rgba8)
            .unwrap();
        assert_eq!(pixels(&bytes, 256).unwrap().as_raw(), &[60, 40, 20, 255]);
        // VP8 chunk with a keyframe signature and dimensions 8192 x 1.
        assert!(check_webp_chunks(
            b"VP8 \x0a\x00\x00\x00\x00\x00\x00\x9d\x01\x2a\x00\x20\x01\x00",
            true
        )
        .is_err());
    }
}
