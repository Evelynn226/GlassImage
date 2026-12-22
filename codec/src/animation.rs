//! Streaming animation decoder. Frame composition/disposal is handled by image.
use super::*;
use image::{
    AnimationDecoder, Frames,
    codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder},
    metadata::{LoopCount, Orientation},
};
use std::time::Duration;

pub fn candidate(data: &[u8]) -> bool {
    match image::guess_format(data) {
        Ok(ImageFormat::Gif) => true,
        Ok(ImageFormat::WebP) => {
            data.get(12..16) == Some(b"VP8X") && data.get(20).is_some_and(|flags| flags & 2 != 0)
        }
        Ok(ImageFormat::Png) => {
            let mut chunks = &data[8..];
            while chunks.len() >= 12 {
                match &chunks[4..8] {
                    b"IDAT" | b"IEND" => break,
                    b"acTL" => return true,
                    _ => (),
                }
                let len = u32::from_be_bytes(chunks[..4].try_into().unwrap()) as usize;
                let Some(next) = chunks.get(12 + len..) else {
                    break;
                };
                chunks = next;
            }
            false
        }
        _ => false,
    }
}

struct Stream<'a> {
    frames: Frames<'a>,
    loops: Option<u32>,
    orientation: Orientation,
    profile: Option<Vec<u8>>,
}
fn open(data: &[u8]) -> Result<Stream<'_>> {
    let reader = Cursor::new(data);
    fn inspect(d: &mut impl ImageDecoder) -> Result<(Orientation, Option<Vec<u8>>)> {
        let (w, h) = d.dimensions();
        check(w, h, 100_000_000)?;
        d.set_limits(image::Limits::default())?;
        Ok((
            d.orientation().unwrap_or(Orientation::NoTransforms),
            d.icc_profile().ok().flatten(),
        ))
    }
    fn stream<'a>(
        d: impl AnimationDecoder<'a>,
        (orientation, profile): (Orientation, Option<Vec<u8>>),
    ) -> Stream<'a> {
        let loops = match d.loop_count() {
            LoopCount::Infinite => None,
            LoopCount::Finite(n) => Some(n.get()),
        };
        Stream {
            frames: d.into_frames(),
            loops,
            orientation,
            profile,
        }
    }
    Ok(match image::guess_format(data)? {
        ImageFormat::Gif => {
            let mut d = GifDecoder::new(reader)?;
            let info = inspect(&mut d)?;
            let mut s = stream(d, info);
            // GIF stores additional repetitions, unlike APNG and WebP.
            s.loops = if data
                .windows(11)
                .any(|s| s == b"NETSCAPE2.0" || s == b"ANIMEXTS1.0")
            {
                s.loops.map(|n| n + 1)
            } else {
                Some(1)
            };
            s
        }
        ImageFormat::WebP => {
            let mut d = WebPDecoder::new(reader)?;
            ensure!(d.has_animation(), "静态 WebP");
            let info = inspect(&mut d)?;
            stream(d, info)
        }
        ImageFormat::Png => {
            let mut d = PngDecoder::new(reader)?;
            let info = inspect(&mut d)?;
            stream(d.apng()?, info)
        }
        _ => anyhow::bail!("不支持的动画格式"),
    })
}

pub fn play(
    data: &[u8],
    peak: f32,
    white: f32,
    mut send: impl FnMut(Photo, Duration) -> bool,
) -> Result<()> {
    let mut pass = 0u64;
    let linear = std::array::from_fn::<_, 256, _>(|i| super::linear(i as f32 / 255.) * white);
    loop {
        let stream = open(data)?;
        let mut count = 0;
        for frame in stream.frames {
            let frame = frame?;
            let delay = Duration::from(frame.delay()).max(Duration::from_millis(10));
            let mut img = DynamicImage::ImageRgba8(frame.into_buffer());
            img.apply_orientation(stream.orientation);
            let (w, h) = (img.width(), img.height());
            let photo = if stream.profile.is_some() {
                let mut raw = Raw::new(
                    w,
                    h,
                    bytemuck::allocation::cast_vec(img.into_rgba32f().into_raw()),
                    1,
                    13,
                );
                raw.profile = stream.profile.clone();
                convert(raw, peak, white)
            } else {
                let bytes = img.into_rgba8();
                let pixel = |p: &[u8; 4]| {
                    let a = p[3] as f32 / 255.;
                    let c = |i: usize| f16::from_f32(linear[p[i] as usize] * a);
                    [c(0), c(1), c(2), f16::from_f32(a)]
                };
                let pixels = if bytes.len() > 1_200_000 {
                    bytes.as_chunks::<4>().0.par_iter().map(pixel).collect()
                } else {
                    bytes.as_chunks::<4>().0.iter().map(pixel).collect()
                };
                Photo {
                    w,
                    h,
                    pixels,
                    label: "sRGB".into(),
                    icc_name: None,
                    hdr: false,
                }
            };
            if !send(photo, delay) {
                return Ok(());
            }
            count += 1;
        }
        pass += 1;
        if count < 2 || stream.loops.is_some_and(|n| pass >= u64::from(n)) {
            return Ok(());
        }
    }
}
