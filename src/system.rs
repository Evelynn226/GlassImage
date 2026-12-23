use anyhow::{Result, ensure};
use glass_codec::{CLSID, EXT, THUMB};
use std::{
    env, fs,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        System::Com::*,
        UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{HSTRING, Interface, w},
};
use winreg::{RegKey, enums::*};
const CAP: &str = r"Software\GlassImage\Capabilities";
const UN: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\GlassImage";
const REG: &str = r"Software\RegisteredApplications";
const PROG: &str = "GlassImage.Picture";
pub fn home() -> PathBuf {
    PathBuf::from(env::var_os("LOCALAPPDATA").unwrap()).join("GlassImage")
}
pub fn prefs() -> PathBuf {
    home().join("appearance.json")
}
fn link() -> PathBuf {
    PathBuf::from(env::var_os("APPDATA").unwrap())
        .join(r"Microsoft\Windows\Start Menu\Programs\GlassImage.lnk")
}
fn set(key: &RegKey, path: &str, name: &str, val: &str) -> Result<()> {
    key.create_subkey(path)?.0.set_value(name, &val)?;
    Ok(())
}
fn remove_if(key: &RegKey, path: &str, name: &str, val: &str) {
    if let Ok(k) = key.open_subkey_with_flags(path, KEY_READ | KEY_WRITE)
        && k.get_value::<String, _>(name).as_deref().ok() == Some(val)
    {
        let _ = k.delete_value(name);
    }
}
fn register(user: &RegKey, exe: &Path, existing: &RegKey, install: bool) -> Result<()> {
    let class = user.create_subkey(r"Software\Classes")?.0;
    let dll = exe.with_file_name("glass_thumb.dll");
    ensure!(dll.exists(), "未找到同目录中的 glass_thumb.dll，请重新安装");
    let icon = format!(r#""{}",0"#, exe.display());
    let open = format!(r#""{}" "%1""#, exe.display());
    for key in [PROG, r"Applications\GlassImage.exe"] {
        set(&class, key, "", "GlassImage 图片")?;
        set(&class, &format!(r"{key}\DefaultIcon"), "", &icon)?;
        set(&class, &format!(r"{key}\shell\open\command"), "", &open)?;
    }
    set(user, CAP, "ApplicationName", "GlassImage")?;
    set(
        user,
        CAP,
        "ApplicationDescription",
        "GlassImage • 图片与 HDR 查看器",
    )?;
    set(user, CAP, "ApplicationIcon", &icon)?;
    set(user, REG, "GlassImage", CAP)?;
    let cls = format!(r"CLSID\{CLSID}\InprocServer32");
    set(&class, &cls, "", &dll.to_string_lossy())?;
    set(&class, &cls, "ThreadingModel", "Apartment")?;
    for ext in EXT {
        let dot = format!(".{ext}");
        set(user, &format!(r"{CAP}\FileAssociations"), &dot, PROG)?;
        set(
            &class,
            r"Applications\GlassImage.exe\SupportedTypes",
            &dot,
            "",
        )?;
        class
            .create_subkey(format!(r"{dot}\OpenWithProgids"))?
            .0
            .set_raw_value(
                PROG,
                &winreg::RegValue {
                    bytes: vec![].into(),
                    vtype: REG_NONE,
                },
            )?;
        let k = format!(r"SystemFileAssociations\{dot}\shell\GlassImage");
        set(&class, &k, "", "用GlassImage打开")?;
        set(&class, &k, "Icon", &icon)?;
        set(&class, &format!(r"{k}\command"), "", &open)?;
        let sh = format!(r"{dot}\ShellEx\{THUMB}");
        if existing
            .open_subkey(&sh)
            .and_then(|x| x.get_value::<String, _>(""))
            .unwrap_or_default()
            .is_empty()
        {
            set(&class, &sh, "", CLSID)?;
        }
    }
    if install {
        set(
            user,
            UN,
            "InstallLocation",
            &exe.parent().unwrap().to_string_lossy(),
        )?;
        set(user, UN, "DisplayName", "GlassImage")?;
        set(user, UN, "DisplayIcon", &icon)?;
        set(user, UN, "DisplayVersion", env!("CARGO_PKG_VERSION"))?;
        set(
            user,
            UN,
            "UninstallString",
            &format!(r#""{}" --uninstall"#, exe.display()),
        )?;
    }
    Ok(())
}
fn unregister(user: &RegKey) -> Result<()> {
    let class = user.open_subkey_with_flags(r"Software\Classes", KEY_READ | KEY_WRITE)?;
    for ext in EXT {
        let _ = class.delete_subkey_all(format!(r"SystemFileAssociations\.{ext}\shell\GlassImage"));
        if let Ok(k) = class.open_subkey_with_flags(format!(r".{ext}\OpenWithProgids"), KEY_WRITE) {
            let _ = k.delete_value(PROG);
        }
        let sh = format!(r".{ext}\ShellEx\{THUMB}");
        if let Ok(k) = class.open_subkey_with_flags(&sh, KEY_READ | KEY_WRITE)
            && k.get_value::<String, _>("").as_deref().ok() == Some(CLSID)
            && k.delete_value("").is_ok()
            && k.query_info()
                .is_ok_and(|i| i.values == 0 && i.sub_keys == 0)
        {
            let _ = class.delete_subkey(&sh);
        }
    }
    let _ = class.delete_subkey_all(format!(r"CLSID\{CLSID}"));
    for k in [PROG, r"Applications\GlassImage.exe"] {
        let _ = class.delete_subkey_all(k);
    }
    remove_if(user, REG, "GlassImage", CAP);
    for k in [CAP, UN] {
        let _ = user.delete_subkey_all(k);
    }
    Ok(())
}
pub fn reveal(path: &Path) -> Result<()> {
    unsafe {
        let item = ILCreateFromPathW(&HSTRING::from(path.as_os_str()));
        ensure!(!item.is_null(), "文件已移动或不可用");
        let result = SHOpenFolderAndSelectItems(item, None, 0);
        ILFree(Some(item));
        result?;
    }
    Ok(())
}
fn notify() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) }
}
pub fn enable(install: bool) -> Result<()> {
    let exe = env::current_exe()?;
    let user = RegKey::predef(HKEY_CURRENT_USER);
    register(&user, &exe, &RegKey::predef(HKEY_CLASSES_ROOT), install)?;
    if install {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            shortcut.SetPath(&HSTRING::from(exe.as_os_str()))?;
            shortcut
                .cast::<IPersistFile>()?
                .Save(&HSTRING::from(link().as_os_str()), true)?;
        }
    }
    notify();
    Ok(())
}
pub fn associate() -> Result<()> {
    enable(false)?;
    unsafe {
        let res = ShellExecuteW(
            None,
            w!("open"),
            w!("ms-settings:defaultapps?registeredAppUser=GlassImage"),
            None,
            None,
            SW_SHOWNORMAL,
        );
        ensure!(
            res.0 as isize > 32,
            "请在 Windows 设置 → 应用 → 默认应用中搜索 GlassImage"
        );
    }
    Ok(())
}
pub fn disable() -> Result<()> {
    unregister(&RegKey::predef(HKEY_CURRENT_USER))?;
    let _ = fs::remove_file(link());
    notify();
    Ok(())
}
pub fn uninstall() -> Result<()> {
    let exe = env::current_exe()?;
    let dir = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(UN)?
        .get_value::<String, _>("InstallLocation")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home());
    ensure!(exe == dir.join("GlassImage.exe"), "请从已安装的程序中卸载");
    if rfd::MessageDialog::new()
        .set_title("卸载 GlassImage")
        .set_description("移除程序、右键菜单与缩略图扩展？将保留个人设置。")
        .set_buttons(rfd::MessageButtons::YesNo)
        .show()
        != rfd::MessageDialogResult::Yes
    {
        return Ok(());
    }
    let dll = dir.join("glass_thumb.dll");
    if dll.exists() {
        fs::remove_file(dll).map_err(|e| anyhow::anyhow!("请关闭缩略图预览后重试。{e}"))?;
    }
    disable()?;
    for file in ["THIRD-PARTY.txt", "使用说明.md"] {
        let p = dir.join(file);
        if p.exists() {
            fs::remove_file(p)?;
        }
    }
    self_replace::self_delete()?;
    let _ = fs::remove_dir(&dir);
    Ok(())
}
#[test]
fn registration_roundtrip() {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let name = format!(r"Software\GlassImageTest_{}", std::process::id());
    let root = user.create_subkey(&name).unwrap().0;
    let cls = root.create_subkey(r"Software\Classes").unwrap().0;
    let sh = format!(r".png\ShellEx\{THUMB}");
    set(&cls, &sh, "", "prior").unwrap();
    let exe = std::env::current_exe().unwrap();
    let dir = std::env::temp_dir().join(format!("GlassImage-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("glass_thumb.dll"), []).unwrap();
    register(&root, &dir.join(exe.file_name().unwrap()), &cls, true).unwrap();
    let location: String = root
        .open_subkey(UN)
        .unwrap()
        .get_value("InstallLocation")
        .unwrap();
    assert_eq!(PathBuf::from(location), dir);
    let count = root
        .open_subkey(format!(r"{CAP}\FileAssociations"))
        .unwrap()
        .query_info()
        .unwrap()
        .values;
    assert_eq!(count as usize, EXT.len());
    for ext in ["svg", "svgz", "ai", "eps", "ico", "icon", "icns", "psb"] {
        let key = cls.open_subkey(format!(r".{ext}\ShellEx\{THUMB}")).unwrap();
        assert_eq!(key.get_value::<String, _>("").unwrap(), CLSID);
    }
    assert!(cls.open_subkey(".pdf").is_err());
    let psb = format!(r".psb\ShellEx\{THUMB}");
    assert_eq!(
        cls.open_subkey(&psb)
            .unwrap()
            .get_value::<String, _>("")
            .unwrap(),
        CLSID
    );
    unregister(&root).unwrap();
    assert!(cls.open_subkey(&psb).is_err());
    assert_eq!(
        cls.open_subkey(sh)
            .unwrap()
            .get_value::<String, _>("")
            .unwrap(),
        "prior"
    );
    user.delete_subkey_all(name).unwrap();
    fs::remove_file(dir.join("glass_thumb.dll")).unwrap();
    fs::remove_dir(dir).unwrap();
}

pub fn shift_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 }
}
fn file_object(path: &Path) -> Result<IDataObject> {
    ensure!(path.is_file(), "原文件已移动");
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)?;
        Ok(item.BindToHandler(None, &BHID_DataObject)?)
    }
}
// tao initializes OLE on the UI thread. Let Shell supply CF_HDROP and the
// standard drag cursor. Only offer copy, never remove the original.
pub fn drag_file(hwnd: isize, path: &Path) -> Result<()> {
    use windows::Win32::{
        Foundation::HWND, System::Ole::DROPEFFECT_COPY, UI::Input::KeyboardAndMouse::ReleaseCapture,
    };
    let data = file_object(path)?;
    unsafe {
        let _ = ReleaseCapture();
        SHDoDragDrop(Some(HWND(hwnd as _)), &data, None, DROPEFFECT_COPY)?;
    }
    Ok(())
}
