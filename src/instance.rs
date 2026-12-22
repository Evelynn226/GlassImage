//! A per-profile lock and local inbox route Explorer launches into the active window.
//! A Win32 auto-reset event avoids polling the disk while the reader is idle.
use anyhow::{Result, ensure};
use std::{
    fs::{self, File},
    io::Write,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, SetEvent, WaitForSingleObject,
};

pub struct Instance {
    _lock: File,
    event: OwnedHandle,
    inbox: PathBuf,
}
impl Instance {
    pub fn acquire(dir: &Path, files: &[PathBuf]) -> Result<Option<Self>> {
        let inbox = dir.join("requests");
        fs::create_dir_all(&inbox)?;
        let name: Vec<u16> = r"Local\GlassReader.Request.8380C7DB"
            .encode_utf16()
            .chain([0])
            .collect();
        let raw = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
        ensure!(!raw.is_null(), "无法创建窗口通知");
        let event = unsafe { OwnedHandle::from_raw_handle(raw) };
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("window.lock"))?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(Self {
                _lock: lock,
                event,
                inbox,
            })),
            Err(std::fs::TryLockError::WouldBlock) => {
                let mut request = tempfile::NamedTempFile::new_in(&inbox)?;
                request.write_all(&serde_json::to_vec(files)?)?;
                let target = request.path().with_extension("json");
                request.persist_noclobber(target)?;
                ensure!(
                    unsafe { SetEvent(event.as_raw_handle()) } != 0,
                    "无法通知已有阅读窗口"
                );
                Ok(None)
            }
            Err(std::fs::TryLockError::Error(e)) => Err(e.into()),
        }
    }
    pub fn listen(self, notify: impl Fn(Vec<PathBuf>) -> bool) {
        loop {
            if let Ok(entries) = fs::read_dir(&self.inbox) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().is_none_or(|e| e != "json")
                        || !entry.file_type().is_ok_and(|t| t.is_file())
                    {
                        continue;
                    }
                    let Ok(data) = fs::read(&path) else { continue };
                    let Ok(files) = serde_json::from_slice::<Vec<PathBuf>>(&data) else {
                        continue;
                    };
                    if !notify(files) {
                        return;
                    }
                    let _ = fs::remove_file(path);
                }
            }
            if unsafe { WaitForSingleObject(self.event.as_raw_handle(), INFINITE) } != 0 {
                return;
            }
        }
    }
}
