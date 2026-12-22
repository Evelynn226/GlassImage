//! A modal folder list keeps installation independent of Shell extensions.
use super::*;
use windows::Win32::Storage::FileSystem::GetLogicalDrives;

struct Browser {
    path: PathBuf,
    entries: Vec<PathBuf>,
}
impl Browser {
    fn show(&mut self, hwnd: HWND, path: PathBuf) {
        let mut entries = Vec::new();
        let drives = path.as_os_str().is_empty();
        if drives {
            let mask = unsafe { GetLogicalDrives() };
            for i in 0..26 {
                if mask & (1 << i) != 0 {
                    entries.push(PathBuf::from(format!("{}:\\", char::from(b'A' + i))));
                }
            }
        } else if let Ok(children) = fs::read_dir(&path) {
            entries.extend(
                children
                    .flatten()
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                    .map(|e| e.path()),
            );
            entries.sort_by_cached_key(|p| p.as_os_str().to_string_lossy().to_lowercase());
        } else {
            unsafe {
                MessageBoxW(
                    Some(hwnd),
                    w!("无法读取该文件夹。"),
                    w!("选择安装文件夹"),
                    MB_ICONWARNING,
                );
            }
            return;
        }
        self.path = path;
        self.entries = entries;
        unsafe {
            let title = if drives {
                HSTRING::from("此电脑")
            } else {
                HSTRING::from(self.path.as_os_str())
            };
            let _ = SetDlgItemTextW(hwnd, 201, &title);
            SendDlgItemMessageW(hwnd, 204, LB_RESETCONTENT, WPARAM(0), LPARAM(0));
            for item in &self.entries {
                let text = HSTRING::from(item.file_name().unwrap_or(item.as_os_str()));
                SendDlgItemMessageW(
                    hwnd,
                    204,
                    LB_ADDSTRING,
                    WPARAM(0),
                    LPARAM(text.as_ptr() as isize),
                );
            }
        }
    }
}

unsafe extern "system" fn dialog(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    unsafe {
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp.0);
            let browser = &mut *(lp.0 as *mut Browser);
            browser.show(hwnd, browser.path.clone());
            return 1;
        }
        if msg != WM_COMMAND {
            return 0;
        }
        let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Browser;
        if state.is_null() {
            return 0;
        }
        let browser = &mut *state;
        let selected = SendDlgItemMessageW(hwnd, 204, LB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
        let entry = browser.entries.get(selected as usize).cloned();
        match wp.0 as u16 {
            202 => browser.show(hwnd, PathBuf::new()),
            203 => browser.show(
                hwnd,
                browser
                    .path
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_default(),
            ),
            204 if (wp.0 >> 16) as u32 == LBN_DBLCLK => {
                if let Some(path) = entry {
                    browser.show(hwnd, path);
                }
            }
            1 => {
                if let Some(path) = entry {
                    browser.path = path;
                }
                if !browser.path.as_os_str().is_empty() {
                    let _ = EndDialog(hwnd, 1);
                }
            }
            2 => {
                let _ = EndDialog(hwnd, 0);
            }
            _ => return 0,
        }
        1
    }
}

pub fn pick(owner: HWND, current: &Path) -> Option<PathBuf> {
    let mut browser = Browser {
        path: current
            .parent()
            .filter(|p| p.is_dir())
            .map(Path::to_path_buf)
            .unwrap_or_default(),
        entries: vec![],
    };
    // DialogBoxParamW returns only after the modal child stops using browser.
    let result = unsafe {
        DialogBoxParamW(
            Some(GetModuleHandleW(None).ok()?.into()),
            PCWSTR(200 as *const u16),
            Some(owner),
            Some(dialog),
            LPARAM((&raw mut browser) as isize),
        )
    };
    (result == 1).then_some(browser.path)
}
