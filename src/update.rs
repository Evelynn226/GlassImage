//! Explicit, user-initiated checks only. Only open fixed HTTPS destinations.
use anyhow::{Context, Result, ensure};
use semver::Version;
use serde_json::{Value, json};
use windows::{Foundation::Uri, Web::Http::HttpClient, core::HSTRING};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const HOME: &str = "https://github.com/Evelynn226/GlassReader";

pub fn browse(releases: bool) -> Result<()> {
    let url = if releases {
        format!("{HOME}/releases/latest")
    } else {
        HOME.into()
    };
    let url: Vec<_> = url.encode_utf16().chain([0]).collect();
    let code = unsafe {
        use std::ptr::null_mut;
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            null_mut(),
            std::ptr::null(),
            url.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    ensure!(code as isize > 32, "请检查 Windows 默认浏览器设置");
    Ok(())
}
fn compare(tag: &str) -> Result<Value> {
    let latest =
        Version::parse(tag.trim().trim_start_matches(['v', 'V'])).context("无法解析发布版本")?;
    let current = Version::parse(VERSION)?;
    Ok(json!({"latest": latest.to_string(),"newer":latest.cmp_precedence(&current).is_gt()}))
}
pub fn check() -> Result<Value> {
    let _apt = paper::Apartment::enter()?;
    let client = HttpClient::new()?;
    let headers = client.DefaultRequestHeaders()?;
    for (name, value) in [
        (
            "User-Agent",
            concat!("GlassReader/", env!("CARGO_PKG_VERSION")),
        ),
        ("Cache-Control", "no-cache"),
    ] {
        headers.TryAppendWithoutValidation(&HSTRING::from(name), &HSTRING::from(value))?;
    }
    // GitHub resolves /latest to its stable release tag without consuming API quota.
    let endpoint = Uri::CreateUri(&HSTRING::from(format!("{HOME}/releases/latest")))?;
    let request = windows::Web::Http::HttpRequestMessage::Create(
        &windows::Web::Http::HttpMethod::Head()?,
        &endpoint,
    )?;
    let response = client.SendRequestAsync(&request)?.join()?;
    let status = response.StatusCode()?.0;
    ensure!(status == 200, "GitHub 返回 {status}，请稍后重试");
    let url = response
        .RequestMessage()?
        .RequestUri()?
        .AbsoluteUri()?
        .to_string();
    compare(
        url.strip_prefix(&format!("{HOME}/releases/tag/"))
            .context("未找到发布版本")?,
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_tags() {
        assert_eq!(compare("v0.10.0").unwrap()["newer"], true);
        assert_eq!(compare("0.2.1").unwrap()["newer"], false);
        assert_eq!(compare(VERSION).unwrap()["newer"], false);
        assert!(compare("invalid").is_err());
    }
    #[test]
    #[ignore = "live GitHub request"]
    fn live_release() -> Result<()> {
        println!("{}", check()?);
        Ok(())
    }
}
