//! Optional EXIF is read in the decode worker. A bad tag must never prevent viewing.
use exif::{In, Tag, Value};
use std::{io::Cursor, os::windows::fs::MetadataExt};
use windows::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::Time::*,
};

#[derive(Default)]
pub struct Details {
    pub bytes: u64,
    pub stamp: Option<crate::save::Stamp>,
    pub modified: String,
    pub camera: String,
    pub exposure: String,
    pub rows: Vec<(&'static str, String)>,
}

fn local_time(t: u64) -> Option<String> {
    let ft = FILETIME {
        dwLowDateTime: t as u32,
        dwHighDateTime: (t >> 32) as u32,
    };
    let (mut utc, mut dt) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        FileTimeToSystemTime(&ft, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTimeEx(None, &utc, &mut dt).ok()?;
    }
    Some(format!(
        "{:04}/{:02}/{:02}  {:02}:{:02}:{:02}",
        dt.wYear, dt.wMonth, dt.wDay, dt.wHour, dt.wMinute, dt.wSecond
    ))
}

pub fn read(data: &[u8], file: &std::fs::Metadata) -> Details {
    let mut result = std::panic::catch_unwind(|| parse(data))
        .ok()
        .flatten()
        .unwrap_or_default();
    result.bytes = file.len();
    result.stamp = crate::save::stamp(file).ok();
    result.modified = local_time(file.last_write_time()).unwrap_or_default();
    result
}

fn coordinate(v: &Value, dir: &str) -> Option<String> {
    let Value::Rational(r) = v else { return None };
    let [d, m, s] = r.as_slice() else { return None };
    let limit = match dir {
        "N" | "S" => 90.,
        "W" | "E" => 180.,
        _ => return None,
    };
    let value = d.to_f64() + m.to_f64() / 60. + s.to_f64() / 3600.;
    if !(0.0..=limit).contains(&value) {
        return None;
    }
    let cs = (value * 360000.).round() as u64;
    Some(format!(
        "{dir} {}°{:02}′{:05.2}″",
        cs / 360000,
        cs / 6000 % 60,
        (cs % 6000) as f64 / 100.
    ))
}

fn parse(data: &[u8]) -> Option<Details> {
    // Avoid duplicating the pixel data of a very large TIFF in the EXIF reader.
    let data = &data[..data.len().min(32 << 20)];
    let e = exif::Reader::new()
        .continue_on_error(true)
        .read_from_container(&mut Cursor::new(data))
        .or_else(|e| e.distill_partial_result(|_| {}))
        .ok()?;
    let field = |tag| e.get_field(tag, In::PRIMARY).map(|f| &f.value);
    let text = |tag| -> Option<String> {
        let Value::Ascii(v) = field(tag)? else {
            return None;
        };
        let b = v.first()?;
        let s = String::from_utf8_lossy(&b[..b.len().min(256)])
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(80)
            .collect::<String>();
        (!s.is_empty()).then_some(s)
    };
    let uint = |tag| field(tag)?.get_uint(0);
    let num = |tag| {
        let n = match field(tag)? {
            Value::Rational(r) => r.first()?.to_f64(),
            Value::SRational(r) => r.first()?.to_f64(),
            v => v.get_uint(0)? as f64,
        };
        n.is_finite().then_some(n)
    };
    let mut details = Details::default();
    let mut row = |key, value: String| details.rows.push((key, value));
    let mut compact = Vec::new();
    let make = text(Tag::Make).unwrap_or_default();
    let model = text(Tag::Model).unwrap_or_default();
    details.camera = if model.to_lowercase().starts_with(&make.to_lowercase()) {
        model.clone()
    } else {
        format!("{make}  {model}").trim().into()
    };
    if let Some(s) = text(Tag::DateTimeOriginal) {
        let mut date = s.replacen(':', "/", 2);
        if let Some(tz) = text(Tag::OffsetTimeOriginal) {
            date.push_str(&format!("  {tz}"));
        }
        row("拍摄时间", date);
    }
    if let Some(s) = text(Tag::LensModel) {
        let lens = s.strip_prefix(&model).unwrap_or(&s).trim();
        let lens = lens
            .strip_prefix("back dual wide camera ")
            .map(|spec| format!("后置广角  {spec}"))
            .unwrap_or_else(|| lens.to_owned());
        row("镜头", if lens.is_empty() { s } else { lens })
    }
    if let Some(f) = num(Tag::FocalLength) {
        let mm = format!("{f:.1} mm");
        compact.push(mm.clone());
        let equivalent = uint(Tag::FocalLengthIn35mmFilm)
            .filter(|n| *n > 0)
            .map(|n| format!("   ·   等效 {n} mm"))
            .unwrap_or_default();
        row("焦距", mm + &equivalent);
    }
    if let Some(f) = num(Tag::FNumber).filter(|n| *n > 0.) {
        compact.push(format!("f/{f:.1}"));
    }
    if let Some(t) = num(Tag::ExposureTime).filter(|n| *n > 0.) {
        compact.push(
            if t <= 0.5 && (t.recip() - t.recip().round()).abs() < 0.01 {
                format!("1/{:.0} s", 1. / t)
            } else {
                let value = format!("{t:.6}");
                format!("{} s", value.trim_end_matches('0').trim_end_matches('.'))
            },
        );
    }
    if let Some(iso) = uint(Tag::ISOSpeed).or_else(|| uint(Tag::PhotographicSensitivity)) {
        compact.push(format!("ISO {iso}"));
    }
    details.exposure = compact.join("  ·  ");
    if let Some(ev) = num(Tag::ExposureBiasValue) {
        row("曝光补偿", format!("{ev:.2} EV"))
    }
    if let Some(n) = uint(Tag::Flash) {
        let mode = match n >> 3 & 3 {
            1 => "强制闪光",
            2 => "禁止闪光",
            3 => "自动闪光",
            _ => "闪光灯",
        };
        row(
            "闪光灯",
            format!(
                "{mode}   ·   {}",
                if n & 1 == 1 { "已触发" } else { "未触发" }
            ),
        );
    }
    for (tag, key, values) in [
        (
            Tag::ExposureProgram,
            "曝光程序",
            &[
                "未定义",
                "手动",
                "标准程序",
                "光圈优先",
                "快门优先",
                "创意程序",
                "运动",
                "肖像",
                "风景",
            ][..],
        ),
        (
            Tag::MeteringMode,
            "测光模式",
            &[
                "未知",
                "平均",
                "中央重点",
                "点测光",
                "多点",
                "多区评价",
                "局部",
            ][..],
        ),
        (
            Tag::Orientation,
            "原始方向",
            &[
                "未知",
                "正常",
                "水平翻转",
                "旋转 180°",
                "垂直翻转",
                "转置",
                "顺时针 90°",
                "反转置",
                "逆时针 90°",
            ][..],
        ),
    ] {
        if let Some(n) = uint(tag) {
            row(key, values.get(n as usize).unwrap_or(&"其他").to_string());
        }
    }
    if let Some(s) = text(Tag::Software) {
        row("软件", s)
    }
    if let (Some(lat), Some(lon)) = (
        field(Tag::GPSLatitude).and_then(|v| coordinate(v, &text(Tag::GPSLatitudeRef)?)),
        field(Tag::GPSLongitude).and_then(|v| coordinate(v, &text(Tag::GPSLongitudeRef)?)),
    ) {
        row("GPS", format!("{lat}  {lon}"))
    }
    if let Some(h) = num(Tag::GPSAltitude) {
        row(
            "海拔",
            format!(
                "{:.1} m",
                if uint(Tag::GPSAltitudeRef) == Some(1) {
                    -h
                } else {
                    h
                }
            ),
        );
    }
    Some(details)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn orientation_and_missing_data() {
        let d = parse(include_bytes!("../codec/tests/data/exif.jpg")).unwrap();
        assert!(d.rows.iter().any(|(key, _)| *key == "原始方向"));
        assert!(parse(b"bad").is_none());
    }
    #[test]
    fn local_camera() {
        let Some(p) = std::env::var_os("GLASS_TEST_CAMERA") else {
            return;
        };
        let details = parse(&std::fs::read(p).unwrap()).unwrap();
        assert!(details.camera.contains("iPhone 12"));
        assert!(details.exposure.contains("ISO 250") && details.exposure.contains("1/50 s"));
        assert!(details.rows.iter().any(|(key, _)| *key == "GPS"));
        assert!(
            details
                .rows
                .iter()
                .any(|(key, v)| *key == "拍摄时间" && v.contains("+08:00"))
        );
    }
}
