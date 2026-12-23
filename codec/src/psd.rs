//! Photoshop composite image data, including the wider PSB length fields.
use super::{Raw, check};
use anyhow::{Result, bail, ensure};
use std::io::Read;

fn take<'a>(s: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (v, r) = s
        .split_at_checked(n)
        .ok_or_else(|| anyhow::anyhow!("Photoshop 文件不完整"))?;
    *s = r;
    Ok(v)
}
fn num(s: &mut &[u8], n: usize) -> Result<usize> {
    Ok(take(s, n)?.iter().fold(0, |v, &b| v << 8 | b as usize))
}
pub(super) fn unpack(mut r: &[u8], mut out: &mut [u8]) -> Result<()> {
    while !out.is_empty() {
        let k = num(&mut r, 1)?;
        if k == 128 {
            continue;
        }
        let n = if k < 128 { k + 1 } else { 257 - k };
        ensure!(n <= out.len(), "RLE 行越界");
        let (a, b) = out.split_at_mut(n);
        if k < 128 {
            a.copy_from_slice(take(&mut r, n)?)
        } else {
            a.fill(num(&mut r, 1)? as u8)
        }
        out = b;
    }
    Ok(())
}
fn icc(mut res: &[u8]) -> Result<Option<Vec<u8>>> {
    while res.len() >= 12 {
        if take(&mut res, 4)? != b"8BIM" {
            break;
        }
        let id = num(&mut res, 2)?;
        let n = num(&mut res, 1)?;
        take(&mut res, n + (n + 1) % 2)?;
        let len = num(&mut res, 4)?;
        let v = take(&mut res, len)?;
        if id == 1039 && len < 16 << 20 {
            return Ok(Some(v.to_vec()));
        }
        take(&mut res, len % 2)?;
    }
    Ok(None)
}
pub fn read(mut s: &[u8], limit: usize) -> Result<Raw> {
    ensure!(take(&mut s, 4)? == b"8BPS", "文件头无效");
    let v = num(&mut s, 2)?;
    ensure!(matches!(v, 1 | 2), "Photoshop 版本无效");
    take(&mut s, 6)?;
    let channels = num(&mut s, 2)?;
    let h = num(&mut s, 4)?;
    let w = num(&mut s, 4)?;
    check(w as u32, h as u32, limit)?;
    let depth = num(&mut s, 2)?;
    ensure!(matches!(depth, 8 | 16 | 32), "需要 8、16 或 32 位合成图");
    let mode = num(&mut s, 2)?;
    let colors = match mode {
        1 => 1,
        3 => 3,
        4 => 4,
        _ => bail!("暂不支持此 Photoshop 色彩模式"),
    };
    ensure!((colors..=56).contains(&channels), "通道数无效");
    let n = num(&mut s, 4)?;
    take(&mut s, n)?;
    let n = num(&mut s, 4)?;
    let profile = icc(take(&mut s, n)?).unwrap_or_default();
    let n = num(&mut s, 4 * v)?;
    let mut layers = take(&mut s, n)?;
    let merged_alpha = channels > colors
        && (layers.is_empty() || (num(&mut layers, 4 * v)? >= 2 && num(&mut layers, 2)? >= 32768));
    let compression = num(&mut s, 2)?;
    let b = depth / 8;
    let pitch = w * b;
    let count = colors + usize::from(merged_alpha);
    let mut table = if compression == 1 {
        take(&mut s, 2 * v * h * channels)?
    } else {
        &[][..]
    };
    let mut zip = flate2::read::ZlibDecoder::new(s);
    let mut row = vec![0; pitch];
    let mut tmp = vec![0; pitch];
    let mut rgba = vec![[0., 0., 0., 1.]; w * h];
    for c in 0..count {
        for line in rgba.chunks_exact_mut(w) {
            match compression {
                0 => row.copy_from_slice(take(&mut s, pitch)?),
                1 => {
                    let n = num(&mut table, 2 * v)?;
                    unpack(take(&mut s, n)?, &mut row)?
                }
                2 | 3 => {
                    zip.read_exact(&mut row)?;
                    if compression == 3 {
                        if b == 2 {
                            let mut last = 0u16;
                            for p in row.as_chunks_mut::<2>().0 {
                                last = last.wrapping_add(u16::from_be_bytes([p[0], p[1]]));
                                p.copy_from_slice(&last.to_be_bytes())
                            }
                        } else {
                            for x in 1..pitch {
                                row[x] = row[x].wrapping_add(row[x - 1]);
                            }
                            if b == 4 {
                                for i in 0..pitch {
                                    tmp[i] = row[i % 4 * w + i / 4]
                                }
                                row.copy_from_slice(&tmp);
                            }
                        }
                    }
                }
                _ => bail!("不支持的合成图压缩方式"),
            }
            for (p, x) in line.iter_mut().zip(row.chunks_exact(b)) {
                let f = match b {
                    1 => x[0] as f32 / 255.,
                    2 => u16::from_be_bytes([x[0], x[1]]) as f32 / 65535.,
                    _ => f32::from_be_bytes(x.try_into().unwrap()),
                };
                if c == colors {
                    p[3] = f
                } else if mode == 1 {
                    p[..3].fill(f)
                } else if c == 3 {
                    for a in &mut p[..3] {
                        *a *= f
                    }
                } else {
                    p[c] = f
                }
            }
        }
    }
    if merged_alpha && mode == 3 && depth != 32 {
        for p in &mut rgba {
            let a = p[3];
            if a > 0. && a < 1. {
                for f in &mut p[..3] {
                    *f = ((*f + a - 1.) / a).clamp(0., 1.)
                }
            }
        }
    }
    let mut raw = Raw::new(
        w as u32,
        h as u32,
        rgba,
        1,
        if depth == 32 { 8 } else { 13 },
    );
    raw.hdr = depth == 32;
    if mode == 3 && depth != 32 {
        raw.profile = profile
    }
    if mode == 4 {
        raw.label = "CMYK 近似".into();
    }
    Ok(raw)
}
#[test]
fn packbits() {
    let mut dst = [0; 6];
    unpack(&[128, 1, 8, 7, 253, 5], &mut dst).unwrap();
    assert_eq!(dst, [8, 7, 5, 5, 5, 5]);
    assert!(unpack(&[250, 1], &mut dst).is_err())
}
