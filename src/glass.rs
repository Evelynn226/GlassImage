use serde_json::{Value, json};
use std::collections::BTreeSet;
use windows_sys::Win32::Graphics::Gdi::*;
pub fn fonts() -> BTreeSet<String> {
    unsafe extern "system" fn add(
        l: *const LOGFONTW,
        _: *const TEXTMETRICW,
        _: u32,
        ctx: isize,
    ) -> i32 {
        let name = unsafe { (*l).lfFaceName };
        let s = String::from_utf16_lossy(
            &name[..name.iter().position(|&c| c == 0).unwrap_or(name.len())],
        );
        if !s.starts_with('@') && !s.is_empty() {
            unsafe { &mut *(ctx as *mut BTreeSet<String>) }.insert(s);
        }
        1
    }
    let mut out = BTreeSet::new();
    unsafe {
        let dc = GetDC(std::ptr::null_mut());
        if !dc.is_null() {
            let lf = LOGFONTW {
                lfCharSet: DEFAULT_CHARSET,
                ..Default::default()
            };
            EnumFontFamiliesExW(
                dc,
                &lf,
                Some(add),
                (&mut out as *mut BTreeSet<String>) as isize,
                0,
            );
            ReleaseDC(std::ptr::null_mut(), dc);
        }
    }
    out
}

pub fn look(hwnd: isize, v: &Value) {
    let dark = v["dark"] != false;
    let dwm = |id, n: i32| unsafe {
        windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
            hwnd as _,
            id,
            (&n as *const i32).cast(),
            4,
        )
    };
    dwm(20, dark as i32);
    dwm(33, 2);
    if v["glass"] == false {
        rf_glass::detach(hwnd);
        return;
    }
    let number = |k: &str, fallback: f64| v[k].as_f64().unwrap_or(fallback) as f32;
    rf_glass::set_look(
        rf_glass::LookParams {
            frost: number("frost", 55.),
            tint: number("tint", 65.),
            saturation: number("saturation", 50.),
            refraction: number("refraction", 52.),
        }
        .clamped(),
    );
    if matches!(
        rf_glass::state(hwnd),
        rf_glass::GlassState::Starting | rf_glass::GlassState::Running
    ) {
        rf_glass::set_dark(hwnd, dark)
    } else {
        rf_glass::attach(hwnd, dark);
    }
}
pub fn status(hwnd: isize) -> Value {
    use rf_glass::GlassState::*;
    let state = match rf_glass::state(hwnd) {
        Running => "running",
        Starting => "starting",
        Off => "off",
        Failed(_) => "failed",
    };
    json!({"state":state,"frames":rf_glass::present_seq(hwnd),"mode":format!("{:?}",rf_glass::capture_mode())})
}

// Let upstream render into a cloaked window while its first frame is pending.
pub fn opening(hwnd: isize, on: bool) -> bool {
    let cloak = on as i32;
    rf_glass::set_opening(hwnd, on);
    let ok = unsafe {
        windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
            hwnd as _,
            13,
            (&cloak as *const i32).cast(),
            4,
        )
    } >= 0;
    if !ok {
        rf_glass::set_opening(hwnd, false);
    }
    ok
}
