use super::{KeyCode, Path, PathBuf, Result};
use anyhow::ensure;
use windows::Win32::{
    Foundation::HGLOBAL,
    System::{Com::CoTaskMemFree, DataExchange::*, Memory::*},
    UI::Shell::*,
};

pub const EXTENSIONS: [&str; 5] = ["png", "jpg", "webp", "bmp", "tiff"];

pub struct Destination {
    pub fields: [String; 2],
    pub focus: usize,
    pub selected: bool,
    pub format: usize,
    source_dir: String,
}
impl Destination {
    pub fn new(src: &Path) -> Self {
        let src = std::path::absolute(src).unwrap_or_else(|_| src.to_owned());
        let stem = src.file_stem().unwrap_or_default().to_string_lossy();
        let source_dir = src
            .parent()
            .unwrap_or(Path::new(""))
            .to_string_lossy()
            .into_owned();
        Self {
            fields: [format!("{stem}-编辑"), source_dir.clone()],
            source_dir,
            focus: 0,
            selected: true,
            format: 0,
        }
    }
    pub fn path(&self) -> Result<PathBuf> {
        let stem = self.fields[0].trim();
        ensure!(
            !stem.is_empty()
                && !stem.ends_with('.')
                && !stem.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']),
            "请填写有效文件名，不含路径和扩展名"
        );
        let dir = Path::new(self.fields[1].trim().trim_matches('"'));
        ensure!(
            dir.is_absolute() && dir.is_dir(),
            "请填写存在的完整文件夹路径"
        );
        Ok(dir.join(format!("{stem}.{}", EXTENSIONS[self.format])))
    }
    pub fn folder(&mut self, index: usize) -> Result<()> {
        self.fields[1] = match index {
            0 => self.source_dir.clone(),
            _ => unsafe {
                let id = if index == 1 {
                    FOLDERID_Pictures
                } else {
                    FOLDERID_Desktop
                };
                let raw = SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None)?;
                let s = raw.to_string();
                CoTaskMemFree(Some(raw.as_ptr().cast()));
                s?
            },
        };
        Ok(())
    }
    pub fn key(&mut self, key: KeyCode, ctrl: bool, text: Option<&str>) {
        use KeyCode::*;
        let field = &mut self.fields[self.focus];
        match key {
            Tab => {
                self.focus = 1 - self.focus;
                self.selected = true;
            }
            KeyA if ctrl => self.selected = true,
            ArrowRight | End => self.selected = false,
            Backspace | Delete => {
                if self.selected {
                    field.clear();
                } else {
                    field.pop();
                }
                self.selected = false;
            }
            _ => {
                let paste;
                let input = if key == KeyV && ctrl {
                    paste = clipboard_text();
                    paste.as_deref()
                } else if ctrl {
                    None
                } else {
                    text
                };
                if let Some(t) = input
                    && !t.is_empty()
                    && !t.chars().any(char::is_control)
                {
                    if self.selected {
                        field.clear();
                        self.selected = false;
                    }
                    field.extend(t.chars().take(4096usize.saturating_sub(field.len())));
                }
            }
        }
    }
}
// Only called on an explicit Ctrl+V while editing the destination.
fn clipboard_text() -> Option<String> {
    unsafe {
        OpenClipboard(None).ok()?;
        let s = GetClipboardData(13).ok().and_then(|handle| {
            let mem = HGLOBAL(handle.0);
            let len = (GlobalSize(mem) / 2).min(4096);
            let p = GlobalLock(mem);
            if p.is_null() {
                return None;
            }
            let data = std::slice::from_raw_parts(p.cast::<u16>(), len);
            let n = data.iter().position(|v| *v == 0).unwrap_or(len);
            let out = String::from_utf16_lossy(&data[..n]);
            let _ = GlobalUnlock(mem);
            Some(out)
        });
        let _ = CloseClipboard();
        s
    }
}

#[test]
fn path_and_format() {
    let dir = tempfile::tempdir().unwrap();
    let mut dest = Destination::new(&dir.path().join("原图.png"));
    assert_eq!(dest.path().unwrap(), dir.path().join("原图-编辑.png"));
    dest.key(KeyCode::KeyA, false, Some("a"));
    dest.format = 1;
    assert_eq!(dest.path().unwrap(), dir.path().join("a.jpg"));
    dest.fields[0] = "..\\abc".into();
    assert!(dest.path().is_err());
}
