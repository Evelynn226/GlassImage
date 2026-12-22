//! ISO BMFF dispatch shared by the viewer and the shell provider.
mod gain;
mod items;
use super::{Raw, check};
use anyhow::{Context, Result, ensure};
pub(crate) use gain::Gain;
use std::borrow::Cow;

// ISO/IEC 14496-12: a zero-sized top-level box extends to EOF. avif-parse
// expects the size to be explicit. Keep the header width and all iloc offsets.
fn normalize(data: &[u8]) -> Result<(Cow<'_, [u8]>, bool)> {
    let mut offset = 0;
    let mut av1 = false;
    let mut hevc = false;
    while offset < data.len() {
        let remaining = &data[offset..];
        ensure!(remaining.len() >= 8, "不完整的 HEIF 数据块");
        let size = u32::from_be_bytes(remaining[..4].try_into()?);
        let (len, header) = match size {
            0 => (remaining.len(), 8),
            1 => {
                let bytes = remaining.get(8..16).context("缺少扩展长度")?;
                (usize::try_from(u64::from_be_bytes(bytes.try_into()?))?, 16)
            }
            n => (n as usize, 8),
        };
        ensure!(
            (header..=remaining.len()).contains(&len),
            "HEIF 数据块长度无效"
        );
        if &remaining[4..8] == b"ftyp" {
            let brands = &remaining[header..len];
            ensure!(brands.len() >= 8, "无效的 HEIF 文件类型");
            for (i, brand) in brands.as_chunks::<4>().0.iter().enumerate() {
                if i == 1 {
                    continue;
                } // minor_version
                av1 |= matches!(brand, b"avif" | b"avis");
                hevc |= matches!(
                    brand,
                    b"heic" | b"heix" | b"hevc" | b"hevx" | b"heim" | b"heis" | b"mif1" | b"msf1"
                );
            }
        }
        if size == 0 {
            let mut copy = data.to_vec();
            copy[offset..offset + 4].copy_from_slice(&u32::try_from(len)?.to_be_bytes());
            return Ok((Cow::Owned(copy), hevc && !av1));
        }
        offset += len;
    }
    Ok((Cow::Borrowed(data), hevc && !av1))
}

pub(super) fn decode(data: &[u8], limit: usize, with_gain: bool) -> Result<Raw> {
    let (data, hevc) = normalize(data)?;
    if !hevc {
        return super::avif(&data, limit);
    }
    let info = heic_decoder::probe(&data)?;
    check(
        info.coded_width.try_into()?,
        info.coded_height.try_into()?,
        limit,
    )?;
    check(info.width.try_into()?, info.height.try_into()?, limit)?;
    let mut image = heic_decoder::decode(&data)?;
    let w = image.width.try_into()?;
    let h = image.height.try_into()?;
    check(w, h, limit)?;
    let color = image.color_info.unwrap_or_default();
    let rgba = image.to_rgba16()?;
    let profile = image.metadata.icc_profile.take();
    let exif = image.metadata.exif.take();
    drop(image);
    let pixels = rgba
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            let [r, g, b, a] = p.map(|s| s as f32 / 65535.);
            let scale = if rgba.premultiplied && a > 0. {
                a.recip()
            } else {
                1.
            };
            [r * scale, g * scale, b * scale, a]
        })
        .collect();
    let mut raw = Raw::new(
        w,
        h,
        pixels,
        color.color_primaries,
        color.transfer_characteristics,
    );
    raw.profile = profile;
    if with_gain && !raw.hdr {
        raw.gain = gain::read(&data, exif.as_deref(), (w, h), limit);
    }
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn eof_box_does_not_shift_offsets() {
        let original = include_bytes!("../tests/data/pq.avif");
        let mut zero = original.to_vec();
        let start = zero.windows(4).position(|s| s == b"mdat").unwrap() - 4;
        zero[start..start + 4].fill(0);
        let (normalized, hevc) = normalize(&zero).unwrap();
        assert!(!hevc);
        assert_eq!(&*normalized, original.as_slice());
        assert_eq!(&zero[start..start + 4], &[0; 4]);
        let im = decode(&zero, 128 * 96, true).unwrap();
        assert!(im.hdr && im.pri == 9 && im.trc == 16);
    }
    #[test]
    fn invalid_extended_sizes() {
        for n in [0u64, 1, 15, 99, u64::MAX] {
            let mut data = b"\0\0\0\x01mdat".to_vec();
            data.extend(n.to_be_bytes());
            assert!(normalize(&data).is_err());
        }
    }
}
