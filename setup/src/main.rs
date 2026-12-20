#![windows_subsystem = "windows"]
use anyhow::{Context, Result, ensure};
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use std::{env, fs, path::Path, process::Command};
fn extract(dir: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(fs::File::open(env::current_exe()?)?)?;
    fs::create_dir_all(dir)?;
    let files = [
        "GlassImage.exe",
        "glass_thumb.dll",
        "THIRD-PARTY.txt",
        "使用说明.md",
    ];
    for name in files {
        let mut file = zip.by_name(name)?;
        let mut tmp = fs::File::create(dir.join(format!("{name}.new")))?;
        std::io::copy(&mut file, &mut tmp)?;
        tmp.sync_all()?;
    }
    for name in files {
        fs::rename(dir.join(format!("{name}.new")), dir.join(name))
            .context("请关闭 GlassImage 和正在显示缩略图的资源管理器窗口后重试")?;
    }
    Ok(())
}
fn install() -> Result<()> {
    if env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--verify")) {
        let root = env::temp_dir().join(format!("GlassImage-payload-{}", std::process::id()));
        fs::create_dir(&root)?;
        return extract(&root);
    }
    let root = std::path::PathBuf::from(env::var_os("LOCALAPPDATA").context("缺少 LOCALAPPDATA")?)
        .join("GlassImage");
    let msg = format!(
        "安装到 {}\n\n将添加开始菜单快捷方式、右键菜单和图片缩略图支持。默认看图应用由你在 Windows 设置中选择。\n\n安装并打开 GlassImage？",
        root.display()
    );
    if MessageDialog::new()
        .set_title("安装 GlassImage")
        .set_description(msg)
        .set_buttons(MessageButtons::YesNo)
        .show()
        != MessageDialogResult::Yes
    {
        return Ok(());
    }
    extract(&root)?;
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
