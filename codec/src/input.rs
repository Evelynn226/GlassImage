use anyhow::{Result, ensure};
/// Fetch only the header, resource block and merged image of layered files.
/// The read callback must fill the entire slice at the requested file offset.
pub fn read_input(
    len: u64,
    limit: u64,
    fetch: impl FnMut(u64, &mut [u8]) -> std::io::Result<()>,
) -> Result<Vec<u8>> {
    read(len, limit, fetch, false)
}
fn read(
    len: u64,
    limit: u64,
    mut fetch: impl FnMut(u64, &mut [u8]) -> std::io::Result<()>,
    thumb: bool,
) -> Result<Vec<u8>> {
    ensure!(len > 0 && len <= i64::MAX as u64, "无效的文件大小");
    let mut head = [0u8; 26];
    if len >= 26 {
        fetch(0, &mut head)?;
    }
    if &head[..4] != b"8BPS" {
        ensure!(len <= limit, "图片超过文件大小限制");
        let mut bytes = vec![0; len as usize];
        fetch(0, &mut bytes)?;
        return Ok(bytes);
    }
    let ver = u16::from_be_bytes([head[4], head[5]]) as usize;
    ensure!(matches!(ver, 1 | 2), "不支持的 Photoshop 版本");
    let mut out = head.to_vec();
    let mut pos = 26;
    for i in 0..3 {
        let width = if i == 2 { ver * 4 } else { 4 };
        let mut field = [0u8; 8];
        fetch(pos, &mut field[8 - width..])?;
        let size = u64::from_be_bytes(field);
        pos += width as u64;
        ensure!(pos <= len && size <= len - pos, "Photoshop 区块长度无效");
        // Layer count sign signals merged transparency. No other layer data is needed.
        let keep = match i {
            0 => 0,
            1 => size,
            _ => size.min(width as u64 + 2),
        };
        ensure!(keep <= limit.min(64 << 20), "图像资源块过大");
        out.extend_from_slice(&keep.to_be_bytes()[8 - width..]);
        if keep > 0 {
            let start = out.len();
            out.resize(start + keep as usize, 0);
            fetch(pos, &mut out[start..])?;
        }
        pos += size;
    }
    if thumb && ver == 2 {
        let h = u32::from_be_bytes(head[14..18].try_into()?) as usize;
        let w = u32::from_be_bytes(head[18..22].try_into()?) as usize;
        if w * h > 8_000_000 || len - pos > limit {
            let mut code = [0; 2];
            fetch(pos, &mut code)?;
            let compression = u16::from_be_bytes(code);
            if compression <= 1 {
                return sampled_psb(out, (w, h), pos + 2, compression == 1, fetch);
            }
        }
    }
    ensure!(
        len - pos <= limit.saturating_sub(out.len() as u64),
        "合成图数据超过大小限制"
    );
    let start = out.len();
    out.resize(start + (len - pos) as usize, 0);
    fetch(pos, &mut out[start..])?;
    Ok(out)
}
#[test]
fn large_psb_skips_layers() {
    let src = include_bytes!("../tests/data/rgb.psb");
    let mut prefix = src[..34].to_vec();
    let skip = 3u64 << 30;
    prefix.extend_from_slice(&skip.to_be_bytes());
    prefix.extend([0; 10]);
    let bytes = read_input(src.len() as u64 + skip, 1 << 20, |pos, buf| {
        let s = if pos < 52 {
            &prefix[pos as usize..]
        } else {
            &src[(pos - skip) as usize..]
        };
        buf.copy_from_slice(&s[..buf.len()]);
        Ok(())
    })
    .unwrap();
    let pic = super::load(&bytes, "psb", 80.).unwrap();
    assert_eq!((pic.w, pic.h), (128, 96));
}

/// Read Photoshop preview resource 1036 (or legacy 1033) by offset. This
/// also works when a PSB has no merged image or its layer block exceeds 4 GiB.
pub fn thumbnail_input(
    len: u64,
    limit: u64,
    mut fetch: impl FnMut(u64, &mut [u8]) -> std::io::Result<()>,
) -> Result<Vec<u8>> {
    if let Some(jpeg) = preview(len, &mut fetch) {
        return Ok(jpeg);
    }
    read(len, limit, fetch, true)
}
fn preview(
    len: u64,
    fetch: &mut impl FnMut(u64, &mut [u8]) -> std::io::Result<()>,
) -> Option<Vec<u8>> {
    let mut head = [0; 30];
    if len < 34 {
        return None;
    }
    fetch(0, &mut head).ok()?;
    if &head[..4] != b"8BPS" {
        return None;
    }
    let int = |s: &[u8]| u32::from_be_bytes(s.try_into().unwrap()) as u64;
    let mut pos = 30 + int(&head[26..]);
    let mut size = [0; 4];
    fetch(pos, &mut size).ok()?;
    pos += 4;
    let end = pos + int(&size);
    if end > len {
        return None;
    }
    for _ in 0..8192 {
        if pos + 12 > end {
            break;
        }
        let mut hdr = [0; 7];
        fetch(pos, &mut hdr).ok()?;
        if &hdr[..4] != b"8BIM" {
            break;
        }
        let id = u16::from_be_bytes([hdr[4], hdr[5]]);
        pos += 6 + (hdr[6] as u64 + 1).next_multiple_of(2);
        fetch(pos, &mut size).ok()?;
        pos += 4;
        let n = int(&size);
        if pos + n > end {
            break;
        }
        if matches!(id, 1036 | 1033) && (32..=16 << 20).contains(&n) {
            let mut meta = [0; 28];
            fetch(pos, &mut meta).ok()?;
            let compressed = int(&meta[20..24]);
            if int(&meta[..4]) == 1 && (4..=n - 28).contains(&compressed) {
                let mut jpeg = vec![0; compressed as usize];
                fetch(pos + 28, &mut jpeg).ok()?;
                if jpeg.starts_with(&[255, 216]) && jpeg.ends_with(&[255, 217]) {
                    return Some(jpeg);
                }
            }
        }
        pos += n.next_multiple_of(2);
    }
    None
}
#[test]
fn large_psb_embedded_preview() {
    let jpg = include_bytes!("../tests/data/rgb.jpg");
    let mut data = include_bytes!("../tests/data/rgb.psb")[..30].to_vec();
    let mut resource = b"8BIM\x04\x0c\0\0".to_vec();
    resource.extend(((28 + jpg.len()) as u32).to_be_bytes());
    resource.extend(1u32.to_be_bytes());
    resource.extend([0; 16]);
    resource.extend((jpg.len() as u32).to_be_bytes());
    resource.extend([0; 4]);
    resource.extend(jpg);
    data.extend((resource.len() as u32).to_be_bytes());
    data.extend(resource);
    let bytes = thumbnail_input(5 << 30, 256 << 20, |pos, dst| {
        dst.copy_from_slice(&data[pos as usize..][..dst.len()]);
        Ok(())
    })
    .unwrap();
    assert_eq!(bytes, jpg);
    assert_eq!(crate::thumbnail(&bytes, 64).unwrap().0, 64);
}

// Sample planar PSB rows without materializing every pixel. Preserve the
// original color mode, depth and ICC, then reuse the regular PSD decoder.
fn sampled_psb(
    mut out: Vec<u8>,
    (w, h): (usize, usize),
    mut pos: u64,
    rle: bool,
    mut fetch: impl FnMut(u64, &mut [u8]) -> std::io::Result<()>,
) -> Result<Vec<u8>> {
    let channels = u16::from_be_bytes(out[12..14].try_into()?) as usize;
    let depth = u16::from_be_bytes(out[22..24].try_into()?);
    ensure!(
        (1..=56).contains(&channels)
            && matches!(depth, 8 | 16 | 32)
            && (1..=300000).contains(&w)
            && (1..=300000).contains(&h),
        "PSB 尺寸无效"
    );
    let b = depth as usize / 8;
    let scale = 1024. / w.max(h) as f64;
    let nw = ((w as f64 * scale).round() as usize).clamp(1, w);
    let nh = ((h as f64 * scale).round() as usize).clamp(1, h);
    let count = channels.min(match u16::from_be_bytes(out[24..26].try_into()?) {
        1 => 2,
        3 => 4,
        4 => 5,
        _ => anyhow::bail!("不支持的 PSB 颜色模式"),
    });
    out[12..14].copy_from_slice(&(count as u16).to_be_bytes());
    out[14..18].copy_from_slice(&(nh as u32).to_be_bytes());
    out[18..22].copy_from_slice(&(nw as u32).to_be_bytes());
    out.extend([0, 0]);
    let mut table = vec![];
    if rle {
        table.resize(4 * h * count, 0);
        fetch(pos, &mut table)?;
        pos += (4 * h * channels) as u64;
    }
    let mut line = vec![0; w * b];
    let mut compressed = vec![];
    for ch in 0..count {
        let mut next = 0;
        for y in 0..h {
            let size = if rle {
                let idx = (ch * h + y) * 4;
                u32::from_be_bytes(table[idx..idx + 4].try_into()?) as usize
            } else {
                w * b
            };
            if next < nh && y == (2 * next + 1) * h / (2 * nh) {
                if rle {
                    ensure!(size <= w * b * 2 + 1024, "PSB 压缩行过大");
                    compressed.resize(size, 0);
                    fetch(pos, &mut compressed)?;
                    super::psd::unpack(&compressed, &mut line)?;
                } else {
                    fetch(pos, &mut line)?;
                }
                for x in 0..nw {
                    let i = ((2 * x + 1) * w / (2 * nw)) * b;
                    out.extend(&line[i..i + b]);
                }
                next += 1;
            }
            pos = pos
                .checked_add(size as u64)
                .ok_or_else(|| anyhow::anyhow!("PSB 偏移超限"))?;
        }
    }
    Ok(out)
}
#[test]
fn large_psb_without_preview() {
    let mut head = include_bytes!("../tests/data/rgb.psb")[..26].to_vec();
    head[12..14].copy_from_slice(&3u16.to_be_bytes());
    head[14..18].copy_from_slice(&4096u32.to_be_bytes());
    head[18..22].copy_from_slice(&8192u32.to_be_bytes());
    head.extend([0; 18]);
    let bytes = thumbnail_input(44 + 3 * 8192 * 4096, 256 << 20, |pos, buf| {
        if pos < 44 {
            buf.copy_from_slice(&head[pos as usize..][..buf.len()]);
        } else {
            buf.fill(if pos < 44 + 8192 * 4096 { 255 } else { 0 });
        }
        Ok(())
    })
    .unwrap();
    assert!(bytes.len() < 2 << 20);
    let (w, h, p) = crate::thumbnail(&bytes, 128).unwrap();
    assert_eq!((w, h), (128, 64));
    assert_eq!(&p[..4], &[0, 0, 255, 255]);
}
