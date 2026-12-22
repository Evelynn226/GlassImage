use webview2_com::{
    CapturePreviewCompletedHandler,
    Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
};
use windows::{
    Win32::{
        System::Com::{IStream, STGM_CREATE, STGM_SHARE_EXCLUSIVE, STGM_WRITE},
        UI::Shell::SHCreateStreamOnFileEx,
    },
    core::HSTRING,
};
use wry::WebViewExtWindows;

pub fn snapshot(web: &wry::WebView, dir: &std::path::Path, name: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        name.chars().all(|c| c.is_ascii_alphanumeric()),
        "invalid file"
    );
    let path = dir.join(format!("{name}.png"));
    unsafe {
        let stream = SHCreateStreamOnFileEx(
            &HSTRING::from(path.as_os_str()),
            (STGM_WRITE | STGM_CREATE | STGM_SHARE_EXCLUSIVE).0,
            0,
            true,
            None::<&IStream>,
        )?;
        web.controller().CoreWebView2()?.CapturePreview(
            COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
            &stream,
            &CapturePreviewCompletedHandler::create(Box::new(|r| r)),
        )?;
    }
    Ok(())
}
