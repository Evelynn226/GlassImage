use anyhow::{Result, ensure};
/// Fetch only the header, resource block and merged image of layered files.
/// The read callback must fill the entire slice at the requested file offset.
pub fn read_input(
    len: u64,
    limit: u64,
    mut fetch: impl FnMut(u64, &mut [u8]) -> std::io::Result<()>,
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
