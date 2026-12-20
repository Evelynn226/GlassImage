use serde::{Deserialize, Serialize};
use tao::platform::windows::WindowExtWindows;
use windows::Win32::{Foundation::HWND, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub enum Startup {
    #[default]
    Normal,
    Maximized,
    Image,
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
    fn follows_pixels_and_work_area() {
        let work = (1920., 1040.);
        assert_eq!(image_size((800., 600.), 1., work), (828, 794));
        assert_eq!(image_size((800., 600.), 1.25, work), (835, 843));
        assert_eq!(image_size((150., 100.), 1., work), (640, 490));
        assert_eq!(image_size((4000., 3000.), 1., work), (1114, 1008));
        assert_eq!(image_size((8000., 1000.), 1., work), (1888, 490));
    }
}
