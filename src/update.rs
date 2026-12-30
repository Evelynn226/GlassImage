//! Read-only release checks. Browser destinations are fixed locally.
use anyhow::{Result, ensure};
use semver::Version;
use std::{
    ffi::c_void,
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    ptr,
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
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

const DAY: Duration = Duration::from_secs(24 * 3600);
const RETRY: Duration = Duration::from_secs(3600);

// Share a successful check across separate viewer processes. Keep this file
// separate from the settings so a background reply never overwrites edits.
fn cached(file: &mut File) -> Option<(Version, Duration)> {
    let age = file.metadata().ok()?.modified().ok()?.elapsed().ok()?;
    if age >= DAY {
        return None;
    }
    let mut tag = String::new();
    file.take(256).read_to_string(&mut tag).ok()?;
    let v = Version::parse(tag.trim()).ok()?;
    v.pre.is_empty().then_some((v, DAY - age))
}

fn query(
    home: &Path,
    automatic: bool,
    fetch: impl FnOnce() -> Result<Version>,
) -> Result<(Version, Duration)> {
    let file = fs::create_dir_all(home).and_then(|()| {
        File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(home.join("latest-version.txt"))
    });
    let Ok(mut file) = file else {
        return fetch().map(|v| (v, DAY));
    };
    // Only the worker waits for another instance. Manual checks always query GitHub.
    file.lock()?;
    if automatic && let Some(hit) = cached(&mut file) {
        return Ok(hit);
    }
    let v = fetch()?;
    use std::io::Seek;
    let _ = file
        .rewind()
        .and_then(|()| file.set_len(0))
        .and_then(|()| write!(file, "{v}"));
    Ok((v, DAY))
}

#[derive(Default)]
pub struct Check {
    due: Option<Instant>,
    pending: Option<Receiver<Result<(Version, Duration)>>>,
    automatic: bool,
    last: Option<Version>,
    failed: bool,
}
impl Check {
    pub fn schedule(&mut self, enabled: bool) {
        self.due = enabled.then(|| Instant::now() + Duration::from_secs(2));
        if !enabled && self.automatic {
            self.pending = None;
            self.last = None;
        }
    }
    pub fn start(&mut self, automatic: bool) -> Result<()> {
        if self.pending.is_some() {
            return Ok(());
        }
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("release-check".into())
            .spawn(move || {
                let _ = tx.send(query(&crate::system::home(), automatic, latest));
            })?;
        self.automatic = automatic;
        self.pending = Some(rx);
        Ok(())
    }
    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }
    pub fn wake(&self, now: Instant) -> Option<Instant> {
        if self.pending() {
            Some(now + Duration::from_millis(80))
        } else {
            self.due
        }
    }
    pub fn poll(&mut self, now: Instant) -> bool {
        let Some(rx) = &self.pending else {
            if self.due.is_some_and(|due| now >= due) {
                self.due = Some(now + RETRY);
                return self.start(true).is_ok();
            }
            return false;
        };
        let delay = match rx.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Ok(Ok((v, delay))) => {
                self.last = Some(v);
                self.failed = false;
                delay
            }
            _ => {
                self.failed = true;
                RETRY
            }
        };
        self.pending = None;
        if self.due.is_some() {
            self.due = Some(now + delay);
        }
        true
    }
    pub fn available(&self) -> bool {
        self.last.as_ref().is_some_and(newer)
    }
    pub fn status(&self) -> String {
        if self.pending() {
            return "正在检查更新…".into();
        }
        if self.failed {
            return "检查失败，请重试或打开发布页".into();
        }
        match &self.last {
            Some(v) if newer(v) => format!("发现新版本  {v}"),
            Some(v) => format!("暂无更新  ·  最新正式版 {v}"),
            None => "仅检查正式版，下载将在浏览器中进行".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cache_and_manual_check() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let first = Version::new(1, 0, 0);
        assert_eq!(query(home, true, || Ok(first.clone())).unwrap().0, first);
        assert_eq!(query(home, true, || panic!("cached")).unwrap().0, first);
        let second = Version::new(2, 0, 0);
        assert_eq!(query(home, false, || Ok(second.clone())).unwrap().0, second);
        let path = home.join("latest-version.txt");
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(std::time::SystemTime::now() - DAY)
            .unwrap();
        assert!(query(home, true, || anyhow::bail!("offline")).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "2.0.0");
        fs::write(path, "invalid").unwrap();
        assert_eq!(query(home, true, || Ok(first.clone())).unwrap().0, first);
    }
    #[test]
    fn update_timer_and_disabled_state() {
        let mut check = Check::default();
        check.schedule(true);
        let now = Instant::now();
        assert!(check.wake(now).unwrap() > now);
        let (tx, rx) = mpsc::channel();
        check.automatic = true;
        check.pending = Some(rx);
        tx.send(Ok((Version::new(9, 0, 0), DAY))).unwrap();
        assert!(check.poll(now) && check.available());
        assert_eq!(check.wake(now), Some(now + DAY));
        check.schedule(false);
        assert!(!check.available() && check.wake(now).is_none());
        assert!(!check.poll(now + DAY));
    }
    #[test]
    fn stable_tags() {
        let check = |tag: &str| parse(&format!("{HOME}/releases/tag/{tag}"));
        for tag in ["0.1.3", "v0.4.0", "0.4.0+build.3"] {
            assert!(!newer(&check(tag).unwrap()));
        }
        for tag in ["0.4.1", "v0.10.0", "V1.0.0"] {
            assert!(newer(&check(tag).unwrap()));
        }
        for tag in ["0.4.0-beta", "latest", "https://example.com"] {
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
