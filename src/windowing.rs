use serde::{Deserialize, Serialize};
use std::fs;
use tao::{
    monitor::MonitorHandle,
    platform::windows::{MonitorHandleExtWindows, WindowExtWindows},
    window::Window,
};
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::{Foundation::HWND, Graphics::Gdi::*, UI::WindowsAndMessaging::*};
use windows::core::HSTRING;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub enum Startup {
    #[default]
    Normal,
    Maximized,
    Image,
}

// Store monitor-relative logical pixels. The virtual desktop's origin and the
// monitor's DPI can both change between launches.
#[derive(Serialize, Deserialize, Debug)]
struct Placement {
    screen: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    maximized: bool,
}

struct Screen {
    id: String,
    work: windows::Win32::Foundation::RECT,
    dpi: f64,
    offset: (i32, i32),
}
impl Screen {
    fn read(m: MonitorHandle) -> Option<Self> {
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        let mut device = DISPLAY_DEVICEW {
            cb: std::mem::size_of::<DISPLAY_DEVICEW>() as _,
            ..Default::default()
        };
        let mut id = m.name()?;
        unsafe {
            GetMonitorInfoW(HMONITOR(m.hmonitor() as _), &mut info)
                .ok()
                .ok()?;
            // The monitor interface path also survives DISPLAY1/2 renumbering.
            if EnumDisplayDevicesW(&HSTRING::from(&id), 0, &mut device, 1).as_bool()
                && device.DeviceID[0] != 0
            {
                let end = device
                    .DeviceID
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(device.DeviceID.len());
                id = String::from_utf16_lossy(&device.DeviceID[..end]);
            }
        }
        let r = info.rcWork;
        Some(Self {
            id,
            work: r,
            dpi: m.scale_factor(),
            offset: (r.left - info.rcMonitor.left, r.top - info.rcMonitor.top),
        })
    }

    fn layout(&self, saved: Option<&Placement>) -> (i32, i32, f64, f64, bool) {
        let r = self.work;
        let d = self.dpi;
        let (mw, mh) = ((r.right - r.left) as f64 / d, (r.bottom - r.top) as f64 / d);
        let p = saved.filter(|p| p.screen == self.id);
        let w = p
            .map_or_else(|| 1120f64.min(mw - 42.), |p| p.width)
            .clamp(640., mw.max(640.));
        let h = p
            .map_or_else(|| 740f64.min(mh - 42.), |p| p.height)
            .clamp(490., mh.max(490.));
        let x = p.map_or((mw - w) / 2., |p| p.x).clamp(0., (mw - w).max(0.));
        let y = p.map_or((mh - h) / 2., |p| p.y).clamp(0., (mh - h).max(0.));
        (
            r.left + (x * d).round() as i32,
            r.top + (y * d).round() as i32,
            w,
            h,
            p.is_some_and(|p| p.maximized),
        )
    }
}

// WINDOWPLACEMENT measures the outer rectangle. Tao's with_inner_size
// includes a DPI-dependent resize border, so apply exact outer bounds once
// while the window is still hidden, before any maximization.
pub fn set_bounds(
    win: &Window,
    x: i32,
    y: i32,
    width: f64,
    height: f64,
) -> windows::core::Result<()> {
    let d = win.scale_factor();
    unsafe {
        SetWindowPos(
            HWND(win.hwnd() as _),
            None,
            x,
            y,
            (width * d).round() as i32,
            (height * d).round() as i32,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
    }
}

pub fn restore(
    primary: MonitorHandle,
    monitors: impl Iterator<Item = MonitorHandle>,
    remember: bool,
) -> Option<(i32, i32, f64, f64, bool)> {
    let p: Option<Placement> = if remember {
        fs::read(crate::system::home().join("window.json"))
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok())
    } else {
        None
    };
    let screen = p
        .as_ref()
        .and_then(|p| monitors.filter_map(Screen::read).find(|m| m.id == p.screen))
        .or_else(|| Screen::read(primary))?;
    Some(screen.layout(p.as_ref()))
}

pub fn save(win: &Window) {
    if win.is_minimized() || win.fullscreen().is_some() {
        return;
    }
    let Some(screen) = win.current_monitor().and_then(Screen::read) else {
        return;
    };
    let mut pos = WINDOWPLACEMENT {
        length: std::mem::size_of::<WINDOWPLACEMENT>() as _,
        ..Default::default()
    };
    if unsafe { GetWindowPlacement(HWND(win.hwnd() as _), &mut pos) }.is_err() {
        return;
    }
    // rcNormalPosition is in workspace coordinates even when maximized.
    let r = pos.rcNormalPosition;
    let d = screen.dpi;
    let p = Placement {
        screen: screen.id,
        x: (r.left + screen.offset.0 - screen.work.left) as f64 / d,
        y: (r.top + screen.offset.1 - screen.work.top) as f64 / d,
        width: (r.right - r.left) as f64 / d,
        height: (r.bottom - r.top) as f64 / d,
        maximized: win.is_maximized(),
    };
    let dir = crate::system::home();
    if fs::create_dir_all(&dir).is_ok()
        && let Ok(data) = serde_json::to_vec(&p)
        && let Ok(tmp) = tempfile::NamedTempFile::new_in(&dir)
        && fs::write(tmp.path(), data).is_ok()
    {
        let _ = tmp.persist(dir.join("window.json"));
    }
}

pub fn cloak(hwnd: isize, on: bool) -> bool {
    let flag = i32::from(on);
    unsafe {
        let set = |attr| DwmSetWindowAttribute(HWND(hwnd as _), attr, (&raw const flag).cast(), 4);
        if on {
            let _ = set(DWMWA_TRANSITIONS_FORCEDISABLED);
        }
        let ok = set(DWMWA_CLOAK).is_ok();
        if !on || !ok {
            let off = 0i32;
            let _ = DwmSetWindowAttribute(
                HWND(hwnd as _),
                DWMWA_TRANSITIONS_FORCEDISABLED,
                (&raw const off).cast(),
                4,
            );
        }
        ok
    }
}

// Reserve title bar, controls and the photo margins in logical pixels.
// Keep small images at 1:1 even if the minimum window leaves extra space.
fn image_size((w, h): (f32, f32), dpi: f32, work: (f32, f32)) -> (i32, i32) {
    let max_w = (work.0 - 32. * dpi).max(640. * dpi);
    let max_h = (work.1 - 32. * dpi).max(490. * dpi);
    let margin = (28. * dpi, 194. * dpi);
    let scale = ((max_w - margin.0) / w).min((max_h - margin.1) / h).min(1.);
    (
        (w * scale + margin.0).max(640. * dpi).ceil() as i32,
        (h * scale + margin.1).max(490. * dpi).ceil() as i32,
    )
}

pub fn follow(win: &tao::window::Window, image: (f32, f32)) {
    if win.is_maximized() || win.is_minimized() || win.fullscreen().is_some() {
        return;
    }
    let hwnd = HWND(win.hwnd() as _);
    let mut monitor = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as _,
        ..Default::default()
    };
    unsafe {
        if !GetMonitorInfoW(
            MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        )
        .as_bool()
        {
            return;
        }
        let r = monitor.rcWork;
        let (mw, mh) = (r.right - r.left, r.bottom - r.top);
        // SetWindowPos accepts outer pixels. Tao's borderless resize frame still
        // occupies space on Windows and varies with monitor DPI.
        let outer = win.outer_size();
        let inner = win.inner_size();
        let dx = outer.width.saturating_sub(inner.width) as i32;
        let dy = outer.height.saturating_sub(inner.height) as i32;
        let (cw, ch) = image_size(
            image,
            win.scale_factor() as _,
            ((mw - dx) as _, (mh - dy) as _),
        );
        let (w, h) = (cw + dx, ch + dy);
        let _ = SetWindowPos(
            hwnd,
            None,
            r.left + (mw - w) / 2,
            r.top + (mh - h) / 2,
            w,
            h,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn secondary_dpi_and_disconnect() {
        use windows::Win32::Foundation::RECT;
        let second = Screen {
            id: "B".into(),
            work: RECT {
                left: -2560,
                top: -500,
                right: 0,
                bottom: 900,
            },
            dpi: 2.,
            offset: (0, 0),
        };
        let mut p = Placement {
            screen: "B".into(),
            x: 100.,
            y: 45.,
            width: 900.,
            height: 600.,
            maximized: true,
        };
        assert_eq!(second.layout(Some(&p)), (-2360, -410, 900., 600., true));
        p.x = 9999.;
        p.y = -1000.;
        assert_eq!(second.layout(Some(&p)), (-1800, -500, 900., 600., true));
        let primary = Screen {
            id: "A".into(),
            work: RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            },
            dpi: 1.,
            offset: (0, 0),
        };
        assert_eq!(primary.layout(Some(&p)), primary.layout(None));
    }

    #[test]
    fn follows_pixels_and_work_area() {
        let work = (1920., 1040.);
        assert_eq!(image_size((800., 600.), 1., work), (828, 794));
        assert_eq!(image_size((800., 600.), 1.25, work), (835, 843));
        assert_eq!(image_size((150., 100.), 1., work), (640, 490));
        assert_eq!(image_size((4000., 3000.), 1., work), (1114, 1008));
        assert_eq!(image_size((8000., 1000.), 1., work), (1888, 490));
    }
}
