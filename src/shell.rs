use anyhow::{Result, ensure};
use std::{env, io::ErrorKind};
use windows_sys::Win32::UI::Shell::*;
use winreg::{RegKey, enums::HKEY_CURRENT_USER};
const PDF: &str = "{5EDFBD71-EE91-41F8-A35C-D6A94CFEFB93}";
const BOOK: &str = "{B2E3AB61-9378-41D4-9223-864B39FE2719}";
const MD: &str = "{189AC473-50E9-4EC8-9E58-3C06AF2523FC}";
const THUMB: &str = "{e357fccd-a995-4576-b01f-234630154e96}";
pub(crate) const TYPES: [&str; 4] = [".pdf", ".epub", ".md", ".markdown"];
fn menu(ext: &str) -> String {
    format!(r"Software\Classes\SystemFileAssociations\{ext}\shell\GlassReader")
}
fn thumb(ext: &str) -> String {
    format!(r"Software\Classes\{ext}\ShellEx\{THUMB}")
}
fn class(id: &str) -> String {
    format!(r"Software\Classes\CLSID\{id}")
}
pub(crate) fn get(root: &RegKey, path: &str) -> Option<String> {
    root.open_subkey(path).ok()?.get_value("").ok()
}
pub(crate) fn remove(root: &RegKey, path: &str) -> Result<()> {
    if let Err(e) = root.delete_subkey_all(path)
        && e.kind() != ErrorKind::NotFound
    {
        return Err(e.into());
    }
    Ok(())
}
pub(crate) fn cmd() -> Result<String> {
    Ok(format!("\"{}\" \"%1\"", env::current_exe()?.display()))
}
fn providers() -> [(&'static str, &'static str); 6] {
    [
        (".pdf", PDF),
        (r"SystemFileAssociations\.pdf", PDF),
        ("GlassReader.Document.pdf", PDF),
        (".epub", BOOK),
        (".md", MD),
        (".markdown", MD),
    ]
}
pub fn active() -> bool {
    let root = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(command) = cmd() else {
        return false;
    };
    TYPES
        .iter()
        .all(|ext| get(&root, &(menu(ext) + r"\command")).as_ref() == Some(&command))
        && providers()
            .iter()
            .all(|(key, id)| get(&root, &thumb(key)).as_deref() == Some(*id))
}
pub fn set(on: bool) -> Result<()> {
    let root = RegKey::predef(HKEY_CURRENT_USER);
    let exe = env::current_exe()?;
    let dll = exe.with_file_name("reader_thumbnail.dll");
    let backup = root
        .create_subkey(r"Software\GlassReader\PreviousHandlers")?
        .0;
    let owned = |id: &str| {
        get(&root, &(class(id) + r"\InprocServer32")).as_deref()
            == Some(dll.to_string_lossy().as_ref())
    };
    if on {
        ensure!(
            dll.is_file() && exe.with_file_name("reader_pdfium.dll").is_file(),
            "请将 reader_thumbnail.dll 和 reader_pdfium.dll 与程序放在同一目录"
        );
        crate::associations::update(&root, true)?;
        for id in [BOOK, PDF, MD] {
            let k = root
                .create_subkey(format!(r"{}\InprocServer32", class(id)))?
                .0;
            k.set_value("", &dll.to_string_lossy().as_ref())?;
            k.set_value("ThreadingModel", &"Apartment")?;
        }
    }
    for ext in TYPES {
        if on {
            let k = root.create_subkey(menu(ext))?.0;
            k.set_value("", &"用GlassReader打开")?;
            k.set_value("Icon", &format!("\"{}\",0", exe.display()))?;
            k.set_value("MultiSelectModel", &"Document")?;
            k.create_subkey("command")?.0.set_value("", &cmd()?)?;
        } else if get(&root, &(menu(ext) + r"\command")) == Some(cmd()?) {
            remove(&root, &menu(ext))?;
        }
    }
    for (key, id) in providers() {
        let path = thumb(key);
        let old = get(&root, &path);
        if on {
            if old.as_deref() != Some(id) {
                // v0.2.0 used the book CLSID for both formats. Preserve its original backup.
                if !(key == ".pdf" && old.as_deref() == Some(BOOK)) {
                    backup.set_value(key, &old.unwrap_or_default())?;
                }
                root.create_subkey(path)?.0.set_value("", &id)?;
            }
        } else if old.as_deref() == Some(id) && owned(id) {
            let previous: String = backup.get_value(key).unwrap_or_default();
            let k = root.open_subkey_with_flags(&path, winreg::enums::KEY_SET_VALUE)?;
            if previous.is_empty() {
                k.delete_value("")?;
                drop(k);
                let _ = root.delete_subkey(&path);
            } else {
                k.set_value("", &previous)?;
            }
            let _ = backup.delete_value(key);
        }
    }
    if !on {
        for id in [BOOK, PDF, MD] {
            if owned(id) {
                remove(&root, &class(id))?;
            }
        }
        crate::associations::update(&root, false)?;
    }
    notify();
    Ok(())
}
pub(crate) fn notify() {
    unsafe {
        SHChangeNotify(
            SHCNE_ASSOCCHANGED as i32,
            SHCNF_IDLIST,
            std::ptr::null(),
            std::ptr::null(),
        )
    }
}
