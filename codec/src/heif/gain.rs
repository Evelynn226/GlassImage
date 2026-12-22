//! Apple Adaptive HDR and ISO 21496-1 gain maps over an SDR primary.
use super::*;
use exif::{In, Tag, Value};

#[derive(Clone, Copy, Default)]
struct Channel {
    min: f32,
    max: f32,
    inv_gamma: f32,
    base: f32,
    alt: f32,
}
enum Curve {
    Apple(f32),
    Iso {
        low: f32,
        high: f32,
        channels: [Channel; 3],
    },
}
pub(crate) struct Gain {
    curve: Curve,
    w: usize,
    h: usize,
    pixels: Vec<u16>,
    scale: [f32; 2],
}

fn headroom(note: &[u8]) -> Option<f32> {
    // Apple iOS MakerNote offsets are relative to the start of the note.
    if !note.starts_with(b"Apple iOS\0") {
        return None;
    }
    let le = match note.get(12..14)? {
        b"MM" => false,
        b"II" => true,
        _ => return None,
    };
    let word = |b: [u8; 2]| {
        if le {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        }
    };
    let long = |b: [u8; 4]| {
        if le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        }
    };
    let count = word(note.get(14..16)?.try_into().ok()?) as usize;
    let entries = note.get(16..16 + count * 12)?.as_chunks::<12>().0;
    let field = |key: u16| -> Option<f32> {
        let e = entries.iter().find(|e| word([e[0], e[1]]) == key)?;
        if long(e[4..8].try_into().ok()?) != 1 {
            return None;
        }
        let n = long(e[8..].try_into().ok()?);
        let v = match word([e[2], e[3]]) {
            11 => f32::from_bits(n),
            ty @ (5 | 10) => {
                let r = note.get(n as usize..n as usize + 8)?;
                let read = |p: [u8; 4]| {
                    if ty == 10 {
                        long(p) as i32 as f32
                    } else {
                        long(p) as f32
                    }
                };
                read(r[..4].try_into().ok()?) / read(r[4..].try_into().ok()?)
            }
            _ => return None,
        };
        v.is_finite().then_some(v)
    };
    // Apple, "Applying Apple HDR effect to your photos".
    let (a, b) = (field(33)?, field(48)?);
    let stops = match (a < 1., b <= 0.01) {
        (true, true) => 1.8 - 20. * b,
        (true, false) => 1.601 - 0.101 * b,
        (false, true) => 3. - 70. * b,
        (false, false) => 2.303 - 0.303 * b,
    };
    Some(stops.clamp(0., 16.).exp2())
}
fn apple(exif: &[u8], xmp: &[u8]) -> Option<Curve> {
    if exif.len() > 16 << 20
        || !xmp
            .windows(b"HDRGainMapVersion".len())
            .any(|s| s == b"HDRGainMapVersion")
    {
        return None;
    }
    let fields = exif::Reader::new()
        .continue_on_error(true)
        .read_raw(exif.to_vec())
        .or_else(|e| e.distill_partial_result(|_| {}))
        .ok()?;
    let Value::Undefined(note, _) = &fields.get_field(Tag::MakerNote, In::PRIMARY)?.value else {
        return None;
    };
    Some(Curve::Apple(headroom(note)?))
}

fn iso(data: &[u8]) -> Option<Curve> {
    // HEIF tmap version + minimum/writer versions + ISO gain map metadata.
    if !data.starts_with(&[0, 0, 0]) {
        return None;
    }
    let flags = *data.get(5)?;
    let count = if flags & 128 != 0 { 3 } else { 1 };
    let mut fields = data[6..].as_chunks::<8>().0.iter();
    let mut ratio = |signed: bool| -> Option<f32> {
        let f = fields.next()?;
        let n = u32::from_be_bytes(f[..4].try_into().ok()?);
        let d = u32::from_be_bytes(f[4..].try_into().ok()?);
        let n = if signed { n as i32 as f32 } else { n as f32 };
        (d != 0).then_some(n / d as f32)
    };
    let (low, high) = (ratio(false)?, ratio(false)?);
    if high <= low || high > 32. {
        return None;
    }
    let mut channels = [Channel::default(); 3];
    for c in &mut channels[..count] {
        *c = Channel {
            min: ratio(true)?,
            max: ratio(true)?,
            inv_gamma: ratio(false)?.recip(),
            base: ratio(true)?,
            alt: ratio(true)?,
        };
        if c.max < c.min
            || c.max > 32.
            || c.min < -32.
            || !c.inv_gamma.is_finite()
            || c.base.abs() > 1.
            || c.alt.abs() > 1.
        {
            return None;
        }
    }
    if count == 1 {
        channels = [channels[0]; 3];
    }
    // A per-channel operation in an unknown alternate gamut is ambiguous.
    if flags & 64 == 0 && count > 1 {
        return None;
    }
    Some(Curve::Iso {
        low,
        high,
        channels,
    })
}

pub(super) fn read(
    file: &[u8],
    exif: Option<&[u8]>,
    size: (u32, u32),
    limit: usize,
) -> Option<Gain> {
    let item = items::find(file)?;
    let info = heic_decoder::probe(&item.image).ok()?;
    if info.coded_width.checked_mul(info.coded_height)? > limit
        || info.width.checked_mul(info.height)? > limit
        || info.width == 0
        || info.height == 0
    {
        return None;
    }
    let (sx, sy) = (
        info.width as f32 / size.0 as f32,
        info.height as f32 / size.1 as f32,
    );
    if (sx / sy - 1.).abs() > 0.03 {
        return None;
    }
    let image = heic_decoder::decode(&item.image).ok()?;
    let curve = match item.iso {
        Some(data) => iso(data)?,
        None => apple(exif?, image.metadata.xmp.as_deref()?)?,
    };
    let pixels = image.to_rgb16().ok()?.data;
    Some(Gain {
        curve,
        pixels,
        w: image.width,
        h: image.height,
        scale: [sx, sy],
    })
}
impl Gain {
    pub(crate) fn name(&self) -> &'static str {
        match self.curve {
            Curve::Apple(_) => "Apple 增益图",
            Curve::Iso { .. } => "ISO 增益图",
        }
    }
    pub(crate) fn weight(&self, available: f32) -> f32 {
        match self.curve {
            Curve::Apple(max) => available.min(max).max(1.) - 1.,
            Curve::Iso { low, high, .. } => ((available.log2() - low) / (high - low)).clamp(0., 1.),
        }
    }
    pub(crate) fn apply(
        &self,
        base: [f32; 3],
        index: usize,
        width: usize,
        weight: f32,
    ) -> [f32; 3] {
        if weight <= 0. {
            return base;
        }
        let axis = |pos: usize, scale: f32, len: usize| {
            let x = ((pos as f32 + 0.5) * scale - 0.5).clamp(0., (len - 1) as f32);
            (x as usize, (x as usize + 1).min(len - 1), x.fract())
        };
        let (x, x1, dx) = axis(index % width, self.scale[0], self.w);
        let (y, y1, dy) = axis(index / width, self.scale[1], self.h);
        let sample = |c: usize| {
            let at = |i, j| self.pixels[(j * self.w + i) * 3 + c] as f32;
            let row = |j| at(x, j) * (1. - dx) + at(x1, j) * dx;
            (row(y) * (1. - dy) + row(y1) * dy) / 65535.
        };
        match &self.curve {
            Curve::Apple(_) => {
                let gain = 1. + weight * crate::eotf(sample(0), 1);
                base.map(|v| v * gain)
            }
            Curve::Iso { channels, .. } => std::array::from_fn(|i| {
                let c = channels[i];
                let log_gain = c.min + (c.max - c.min) * sample(i).powf(c.inv_gamma);
                (base[i] + c.base) * (log_gain * weight).exp2() - c.alt
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn iso_gain_and_range() {
        let mut bytes = vec![0, 0, 0, 0, 0, 64];
        for v in [0u32, 2, 0, 2, 1, 0, 0] {
            bytes.extend(v.to_be_bytes());
            bytes.extend(1u32.to_be_bytes());
        }
        let gain = Gain {
            curve: iso(&bytes).unwrap(),
            w: 1,
            h: 1,
            scale: [1., 1.],
            pixels: vec![65535; 3],
        };
        for headroom in [1., 2., 4., 8.] {
            assert_eq!(
                gain.apply([1.; 3], 0, 1, gain.weight(headroom)),
                [headroom.min(4.); 3]
            );
        }
        bytes[13] = 0;
        assert!(iso(&bytes).is_none());
        assert!(iso(&bytes[..30]).is_none());
    }
    #[test]
    fn apple_sample() {
        let Some(path) = std::env::var_os("GLASS_TEST_APPLE_GAIN") else {
            return;
        };
        let data = std::fs::read(path).unwrap();
        let item = items::find(&data).unwrap();
        let meta = heic_decoder::read_metadata(&data).unwrap();
        let aux = heic_decoder::read_metadata(&item.image).unwrap();
        let gain = apple(meta.exif.as_deref().unwrap(), aux.xmp.as_deref().unwrap()).unwrap();
        let Curve::Apple(h) = gain else { panic!() };
        assert!(h > 1.);
        let pic = crate::load_with_white(&data, "heic", 1107., 4.75).unwrap();
        assert!(pic.hdr && pic.label.contains("Apple"));
        let high = pic.pixels.iter().map(|p| p[0].to_f32()).fold(0., f32::max);
        println!("Apple gain headroom {h}, max red {high}");
        assert!(high > 4.75);
    }
}
