//! AVIF timed tracks. Keep references in rav1d across samples, never expand a
//! complete animation into a list of decoded bitmaps.
use super::*;
use mp4parse::{Track, TrackType};

pub(crate) fn avis(data: &[u8]) -> bool {
    if data.get(4..8) != Some(b"ftyp") {
        return false;
    }
    let len = u32::from_be_bytes(data[..4].try_into().unwrap()) as usize;
    data.get(8..len).is_some_and(|brands| {
        brands
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .any(|(i, b)| i != 1 && b == b"avis")
    })
}
struct Sample<'a> {
    bytes: &'a [u8],
    delay: Duration,
}
fn samples<'a>(data: &'a [u8], track: &Track) -> Result<Vec<Sample<'a>>> {
    let scale = track.timescale.context("缺少时间基准")?.0;
    ensure!(scale != 0, "无效的 AVIF 时间基准");
    let sizes = track.stsz.as_ref().context("缺少 stsz")?;
    let chunks = &track.stco.as_ref().context("缺少 stco")?.offsets;
    let map = &track.stsc.as_ref().context("缺少 stsc")?.samples;
    let times = &track.stts.as_ref().context("缺少 stts")?.samples;
    let mut durations = times
        .iter()
        .flat_map(|t| std::iter::repeat_n(t.sample_delta, t.sample_count as usize));
    let mut out = Vec::new();
    let mut entry = 0;
    for (i, &start) in chunks.iter().enumerate() {
        while map
            .get(entry + 1)
            .is_some_and(|next| next.first_chunk as usize <= i + 1)
        {
            entry += 1;
        }
        let chunk = map.get(entry).context("空 AVIF 块")?;
        let mut pos = usize::try_from(start)?;
        for _ in 0..chunk.samples_per_chunk {
            ensure!(out.len() < 1_000_000, "AVIF 帧数过多");
            let len = if sizes.sample_size == 0 {
                *sizes.sample_sizes.get(out.len()).context("缺少帧长度")?
            } else {
                sizes.sample_size
            };
            ensure!(len > 0, "空 AVIF 帧");
            let end = pos.checked_add(len as usize).context("帧偏移越界")?;
            let bytes = data.get(pos..end).context("AVIF 帧越界")?;
            let t = durations.next().context("缺少帧时长")?;
            let delay = Duration::from_secs_f64((t as f64 / scale as f64).clamp(0.001, 86400.));
            out.push(Sample { bytes, delay });
            pos = end;
        }
    }
    ensure!(
        !out.is_empty() && durations.next().is_none(),
        "AVIF 帧数不符"
    );
    Ok(out)
}
struct Sequence<'a> {
    color: Vec<Sample<'a>>,
    alpha: Option<Vec<Sample<'a>>>,
    loops: Option<u64>,
}
fn parse(mut data: &[u8]) -> Result<Sequence<'_>> {
    let bytes = data;
    let ctx =
        mp4parse::read_mp4(&mut data).map_err(|e| anyhow::anyhow!("AVIF 轨道读取失败 {e:?}"))?;
    let track = ctx
        .tracks
        .iter()
        .find(|t| matches!(t.track_type, TrackType::Picture | TrackType::Video))
        .context("缺少 AVIF 图像轨道")?;
    let color = samples(bytes, track)?;
    let alpha = ctx
        .tracks
        .iter()
        .find(|t| {
            t.track_type == TrackType::AuxiliaryVideo
                && t.tref
                    .as_ref()
                    .is_some_and(|r| r.has_auxl_reference(track.track_id.unwrap_or(0)))
        })
        .map(|t| samples(bytes, t))
        .transpose()?;
    if let Some(a) = &alpha {
        ensure!(a.len() == color.len(), "AVIF 透明轨道长度不符");
    }
    let loops = match (track.looped, track.tkhd.as_ref(), track.edited_duration) {
        (Some(false), _, _) => Some(1),
        (Some(true), Some(header), Some(duration))
            if duration.0 != 0 && !matches!(header.duration, 0 | u64::MAX | 4294967295) =>
        {
            Some(header.duration.div_ceil(duration.0))
        }
        _ => None,
    };
    Ok(Sequence {
        color,
        alpha,
        loops,
    })
}
impl Sequence<'_> {
    fn frame(
        &self,
        data: &[u8],
        decoder: &mut avif_decode::Sequence,
        i: usize,
        limit: usize,
    ) -> Result<Raw> {
        let mask = self.alpha.as_ref().map(|a| a[i].bytes);
        let raw = avif_pixels(data, decoder.frame(self.color[i].bytes, mask)?);
        check(raw.w, raw.h, limit)?;
        Ok(raw)
    }
}
pub(crate) fn poster(data: &[u8], limit: usize) -> Result<Raw> {
    parse(data)?.frame(data, &mut avif_decode::Sequence::new()?, 0, limit)
}
pub(super) fn play(
    data: &[u8],
    peak: f32,
    white: f32,
    mut send: impl FnMut(Photo, Duration) -> bool,
) -> Result<()> {
    let seq = parse(data)?;
    for pass in 1u64.. {
        let mut decoder = avif_decode::Sequence::new()?;
        for (i, sample) in seq.color.iter().enumerate() {
            let raw = seq.frame(data, &mut decoder, i, 100_000_000)?;
            if !send(convert(raw, peak, white), sample.delay) {
                return Ok(());
            }
        }
        if seq.color.len() < 2 || seq.loops.is_some_and(|n| pass >= n) {
            break;
        }
    }
    Ok(())
}
