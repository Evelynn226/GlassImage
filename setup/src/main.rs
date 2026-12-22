#![windows_subsystem = "windows"]
mod folders;
use anyhow::{Context, Result, ensure};
use rfd::{MessageDialog, MessageLevel};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::{HSTRING, PCWSTR, w},
};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

const FILES: [&str; 4] = [
    "GlassImage.exe",
    "glass_thumb.dll",
    "THIRD-PARTY.txt",
    "使用说明.md",
];

fn validate(dir: &Path) -> Result<()> {
    ensure!(
        dir.is_absolute() && dir.file_name().is_some(),
        "请输入完整的安装文件夹路径，不能直接使用磁盘根目录。"
    );
    if dir.exists() {
        ensure!(dir.is_dir(), "安装位置必须是文件夹。");
        let existing = dir.join(FILES[0]).is_file() && dir.join(FILES[1]).is_file();
        ensure!(
            existing || FILES.iter().all(|n| !dir.join(n).exists()),
            "该目录包含同名文件，请选择其他安装目录。"
        );
    }
    Ok(())
}
fn extract(dir: &Path) -> Result<()> {
    validate(dir)?;
    let mut zip = zip::ZipArchive::new(fs::File::open(env::current_exe()?)?)?;
    fs::create_dir_all(dir)?;
    let stage = tempfile::tempdir_in(dir)?;
    for name in FILES {
        let mut file = zip.by_name(name)?;
        let mut tmp = fs::File::create(stage.path().join(name))?;
        std::io::copy(&mut file, &mut tmp)?;
        tmp.sync_all()?;
    }
    commit(stage.path(), dir).context("请关闭 GlassImage 和正在显示缩略图的资源管理器窗口后重试")
}

fn commit(stage: &Path, dir: &Path) -> Result<()> {
    let backup = tempfile::tempdir_in(dir)?;
    let mut installed = Vec::new();
    let result = (|| -> Result<()> {
        for name in FILES {
            let target = dir.join(name);
            if target.exists() {
                fs::rename(&target, backup.path().join(name))?;
            }
            fs::rename(stage.join(name), target)?;
            installed.push(name);
        }
        Ok(())
    })();
    if let Err(err) = result {
        for name in installed {
            let _ = fs::remove_file(dir.join(name));
        }
        for name in FILES {
            let old = backup.path().join(name);
            if old.exists() && fs::rename(old, dir.join(name)).is_err() {
                anyhow::bail!("无法还原旧文件，备份位于 {}", backup.keep().display())
            }
        }
        return Err(err);
    }
    Ok(())
}
fn default_dir() -> Result<PathBuf> {
    if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\GlassImage")
        && let Ok(location) = key.get_value::<String, _>("InstallLocation")
        && Path::new(&location).is_absolute()
    {
        return Ok(location.into());
    }
    Ok(PathBuf::from(env::var_os("LOCALAPPDATA").context("缺少 LOCALAPPDATA")?).join("GlassImage"))
}

fn path_field(hwnd: HWND) -> PathBuf {
    let mut buf = vec![0u16; 32768];
    let n = unsafe { GetDlgItemTextW(hwnd, 101, &mut buf) } as usize;
    PathBuf::from(String::from_utf16_lossy(&buf[..n]).trim().trim_matches('"'))
}
unsafe extern "system" fn dialog(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    // DialogBoxParamW is modal. The caller keeps the path alive for the
    // entire dialog lifetime, including while the folder picker runs.
    unsafe {
        match msg {
            WM_INITDIALOG => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp.0);
                let initial = &*(lp.0 as *const PathBuf);
                let _ = SetDlgItemTextW(hwnd, 101, &HSTRING::from(initial.as_os_str()));
                1
            }
            WM_COMMAND => match wp.0 as u16 {
                102 => {
                    let current = path_field(hwnd);
                    if let Some(mut dir) = folders::pick(hwnd, &current) {
                        if !dir.join("GlassImage.exe").exists()
                            && !dir
                                .file_name()
                                .is_some_and(|n| n.eq_ignore_ascii_case("GlassImage"))
                        {
                            dir.push("GlassImage");
                        }
                        let _ = SetDlgItemTextW(hwnd, 101, &HSTRING::from(dir.as_os_str()));
                    }
                    1
                }
                1 => {
                    let path = path_field(hwnd);
                    if let Err(e) = validate(&path) {
                        MessageBoxW(
                            Some(hwnd),
                            &HSTRING::from(e.to_string()),
                            w!("检查安装位置"),
                            MB_ICONWARNING,
                        );
                    } else {
                        let output = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PathBuf;
                        *output = path;
                        let _ = EndDialog(hwnd, 1);
                    }
                    1
                }
                2 => {
                    let _ = EndDialog(hwnd, 0);
                    1
                }
                _ => 0,
            },
            _ => 0,
        }
    }
}
fn install() -> Result<()> {
    if env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--verify")) {
        let root = env::temp_dir().join(format!("GlassImage-payload-{}", std::process::id()));
        fs::create_dir(&root)?;
        return extract(&root);
    }
    let mut root = default_dir()?;
    let response = unsafe {
        DialogBoxParamW(
            Some(GetModuleHandleW(None)?.into()),
            PCWSTR(100 as *const u16),
            None,
            Some(dialog),
            LPARAM((&raw mut root) as isize),
        )
    };
    ensure!(response != -1, "无法打开安装界面");
    if response != 1 {
        return Ok(());
    }
    extract(&root)
        .with_context(|| format!("无法安装到 {}，请选择有写入权限的位置", root.display()))?;
    let exe = root.join("GlassImage.exe");
    ensure!(
        Command::new(&exe).arg("--register").status()?.success(),
        "无法完成注册"
    );
    Command::new(exe).spawn()?;
    Ok(())
}
fn main() {
    if let Err(e) = install() {
        if env::args_os().nth(1).is_none() {
            MessageDialog::new()
                .set_title("安装失败")
                .set_description(format!("{e:#}"))
                .set_level(MessageLevel::Error)
                .show();
        }
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_path_and_rollback() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("程序目录 020");
        assert!(validate(&dir).is_ok());
        assert!(validate(Path::new("relative")).is_err());
        assert!(validate(Path::new("B:\\")).is_err());
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join(FILES[2]), "private").unwrap();
        assert!(validate(&dir).is_err());
        let stage = tempfile::tempdir_in(&dir).unwrap();
        for n in FILES {
            fs::write(dir.join(n), "old").unwrap();
        }
        fs::write(stage.path().join(FILES[0]), "new").unwrap();
        assert!(commit(stage.path(), &dir).is_err());
        for n in FILES {
            assert_eq!(fs::read(dir.join(n)).unwrap(), b"old");
        }
        for n in FILES {
            fs::write(stage.path().join(n), "new").unwrap();
        }
        commit(stage.path(), &dir).unwrap();
        for n in FILES {
            assert_eq!(fs::read(dir.join(n)).unwrap(), b"new");
        }
    }
}
