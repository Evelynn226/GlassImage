//! Manual, read-only release check. Browser destinations are fixed locally.
use anyhow::{Result, ensure};
use semver::Version;
use std::{
    ffi::c_void,
    ptr,
    sync::mpsc::{self, Receiver, TryRecvError},
};
use windows::{
    Win32::{
        Networking::WinHttp::*,
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{HSTRING, PCWSTR, w},
};

pub const HOME: &str = "https://github.com/Evelynn226/GlassImage";
pub const RELEASES: &str = "https://github.com/Evelynn226/GlassImage/releases/latest";
pub const RAW_STORE: &str = "https://apps.microsoft.com/detail/9NCTDW2W1BH8";

pub fn browse(url: &'static str) -> Result<()> {
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(url),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    ensure!(result.0 as isize > 32, "无法打开默认浏览器，请访问 {url}");
    Ok(())
}

fn parse(location: &str) -> Result<Version> {
    let tag = location
        .strip_prefix("https://github.com/Evelynn226/GlassImage/releases/tag/")
        .or_else(|| location.strip_prefix("/Evelynn226/GlassImage/releases/tag/"))
        .ok_or_else(|| anyhow::anyhow!("无法识别发布页"))?;
    let version = Version::parse(tag.strip_prefix(['v', 'V']).unwrap_or(tag))?;
    ensure!(version.pre.is_empty(), "非正式版");
    Ok(version)
}
fn newer(v: &Version) -> bool {
    v.cmp_precedence(&Version::parse(env!("CARGO_PKG_VERSION")).unwrap())
        .is_gt()
}
struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> Result<Self> {
        ensure!(!raw.is_null(), "连接 GitHub 失败");
        Ok(Self(raw))
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}
fn latest() -> Result<Version> {
    // GitHub resolves this URL to the latest stable release. Only read the
    // redirect header so the check never downloads the page or a binary.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("GlassImage"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 8000)?;
        let connection = Handle::new(WinHttpConnect(session.0, w!("github.com"), 443, 0))?;
        let req = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("HEAD"),
            w!("/Evelynn226/GlassImage/releases/latest"),
            PCWSTR::null(),
            PCWSTR::null(),
            ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSetOption(
            Some(req.0),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&WINHTTP_DISABLE_REDIRECTS.to_ne_bytes()),
        )?;
        WinHttpSendRequest(req.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(req.0, ptr::null_mut())?;
        let mut code = 0u32;
        let mut size = 4;
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut code).cast()),
            &mut size,
            ptr::null_mut(),
        )?;
        ensure!(
            matches!(code, 301 | 302 | 303 | 307 | 308),
            "GitHub HTTP {code}"
        );
        let mut location = [0u16; 1024];
        size = size_of_val(&location) as u32;
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_LOCATION,
            PCWSTR::null(),
            Some(location.as_mut_ptr().cast()),
            &mut size,
            ptr::null_mut(),
        )?;
        parse(String::from_utf16(&location[..size as usize / 2])?.trim_end_matches('\0'))
    }
}

#[derive(Default)]
pub enum Check {
    #[default]
    Idle,
    Pending(Receiver<Result<Version>>),
    Done(Version),
    Failed,
}
impl Check {
    pub fn start(&mut self) -> Result<()> {
        if matches!(self, Self::Pending(_)) {
            return Ok(());
        }
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("release-check".into())
            .spawn(move || {
                let _ = tx.send(latest());
            })?;
        *self = Self::Pending(rx);
        Ok(())
    }
    pub fn poll(&mut self) -> bool {
        let Self::Pending(rx) = self else {
            return false;
        };
        *self = match rx.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Ok(Ok(v)) => Self::Done(v),
            _ => Self::Failed,
        };
        true
    }
    pub fn available(&self) -> bool {
        matches!(self,Self::Done(v) if newer(v))
    }
    pub fn status(&self) -> String {
        match self {
            Self::Idle => "手动检查正式版，下载将在浏览器中进行".into(),
            Self::Pending(_) => "正在查询 GitHub Releases…".into(),
            Self::Done(v) if newer(v) => format!("发现新版本  {v}"),
            Self::Done(v) => format!("暂无更新  ·  最新正式版 {v}"),
            Self::Failed => "检查失败，请重试或打开发布页".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_tags() {
        let check = |tag: &str| parse(&format!("{HOME}/releases/tag/{tag}"));
        for tag in ["0.1.3", "v0.3.0", "0.3.0+build.3"] {
            assert!(!newer(&check(tag).unwrap()));
        }
        for tag in ["0.3.1", "v0.10.0", "V1.0.0"] {
            assert!(newer(&check(tag).unwrap()));
        }
        for tag in ["0.3.0-beta", "latest", "https://example.com"] {
            assert!(check(tag).is_err());
        }
        assert!(parse("https://example.com/releases/tag/1.0.0").is_err());
    }
    #[test]
    #[ignore = "contacts GitHub"]
    fn live_check() {
        println!("GitHub latest: {}", latest().unwrap());
    }
}
