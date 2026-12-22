//! Declare the user-selectable associations. Windows owns the final choice.
use crate::shell::{TYPES, cmd, get, notify, remove};
use anyhow::{Result, ensure};
use std::{env, ptr};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, KEY_SET_VALUE, REG_NONE},
};

const CAP: &str = r"Software\GlassReader\Capabilities";
const APPS: &str = r"Software\RegisteredApplications";
const APP: &str = r"Software\Classes\Applications\GlassReader.exe";
const NAME: &str = "GlassReader";
fn prog(ext: &str) -> String {
    format!("GlassReader.Document{ext}")
}
fn own(root: &RegKey, key: &str, command: &str) -> bool {
    get(root, &format!(r"{key}\shell\open\command")).as_deref() == Some(command)
}
fn delete_value(root: &RegKey, path: &str, name: &str) -> Result<()> {
    if let Ok(k) = root.open_subkey_with_flags(path, KEY_SET_VALUE)
        && let Err(e) = k.delete_value(name)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        return Err(e.into());
    }
    Ok(())
}
pub fn update(root: &RegKey, on: bool) -> Result<()> {
    let exe = env::current_exe()?;
    let command = cmd()?;
    let icon = format!("\"{}\",0", exe.display());
    if on {
        let cap = root.create_subkey(CAP)?.0;
        cap.set_value("ApplicationName", &NAME)?;
        cap.set_value("ApplicationIcon", &icon)?;
        cap.set_value(
            "ApplicationDescription",
            &"本地阅读 PDF、EPUB，阅读与编辑 Markdown 文档",
        )?;
        let mapping = cap.create_subkey("FileAssociations")?.0;
        let app = root.create_subkey(APP)?.0;
        app.set_value("FriendlyAppName", &NAME)?;
        app.create_subkey("DefaultIcon")?.0.set_value("", &icon)?;
        app.create_subkey(r"shell\open\command")?
            .0
            .set_value("", &command)?;
        let types = app.create_subkey("SupportedTypes")?.0;
        for ext in TYPES {
            let id = prog(ext);
            let k = root.create_subkey(format!(r"Software\Classes\{id}"))?.0;
            let desc = match ext {
                ".pdf" => "PDF 文档",
                ".epub" => "EPUB 电子书",
                _ => "Markdown 文稿",
            };
            k.set_value("", &desc)?;
            let app_meta = k.create_subkey("Application")?.0;
            app_meta.set_value("ApplicationName", &NAME)?;
            app_meta.set_value("ApplicationIcon", &icon)?;
            let file_icon = if ext.starts_with(".m") {
                format!("\"{}\",-101", exe.display())
            } else {
                icon.clone()
            };
            k.create_subkey("DefaultIcon")?
                .0
                .set_value("", &file_icon)?;
            k.create_subkey(r"shell\open\command")?
                .0
                .set_value("", &command)?;
            root.create_subkey(format!(r"Software\Classes\{ext}\OpenWithProgids"))?
                .0
                .set_raw_value(
                    &id,
                    &winreg::RegValue {
                        bytes: vec![].into(),
                        vtype: REG_NONE,
                    },
                )?;
            mapping.set_value(ext, &id)?;
            types.set_value(ext, &"")?;
        }
        root.create_subkey(APPS)?.0.set_value(NAME, &CAP)?;
    } else {
        for ext in TYPES {
            let id = prog(ext);
            let key = format!(r"Software\Classes\{id}");
            if own(root, &key, &command) {
                delete_value(
                    root,
                    &format!(r"Software\Classes\{ext}\OpenWithProgids"),
                    &id,
                )?;
                remove(root, &key)?;
            }
        }
        if own(root, APP, &command) {
            remove(root, APP)?;
            if root
                .open_subkey(APPS)
                .and_then(|k| k.get_value::<String, _>(NAME))
                .is_ok_and(|v| v == CAP)
            {
                delete_value(root, APPS, NAME)?;
            }
            remove(root, CAP)?;
        }
    }
    Ok(())
}
pub fn choose() -> Result<()> {
    update(&RegKey::predef(HKEY_CURRENT_USER), true)?;
    notify();
    let url: Vec<u16> = "ms-settings:defaultapps?registeredAppUser=GlassReader\0"
        .encode_utf16()
        .collect();
    let code = unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            ptr::null_mut(),
            ptr::null(),
            url.as_ptr(),
            ptr::null(),
            ptr::null(),
            1,
        )
    };
    ensure!(
        code as isize > 32,
        "请在 Windows 设置 → 应用 → 默认应用中搜索 GlassReader"
    );
    Ok(())
}
