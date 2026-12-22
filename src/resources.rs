//! Local, memory-only image responses for WebView2. Never serve arbitrary files.
use anyhow::{Context, Result, bail, ensure};
use paper::Pdf;
use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    sync::{Arc, RwLock, mpsc},
};
use wry::{RequestAsyncResponder, http::Response};

#[derive(Clone)]
pub enum Source {
    Pdf(Arc<Pdf>),
    Markdown(PathBuf),
}
#[derive(Default, Clone)]
pub struct Resources(Arc<RwLock<Option<(u64, Source)>>>);
impl Resources {
    pub fn set(&self, token: u64, source: Option<Source>) {
        *self.0.write().unwrap() = source.map(|s| (token, s));
    }
    pub fn words(&self, token: u64, index: u32, en: bool) -> Result<serde_json::Value> {
        let Some((active, Source::Pdf(pdf))) = self.0.read().unwrap().clone() else {
            bail!("PDF 已关闭")
        };
        ensure!(active == token, "文档已切换");
        Ok(serde_json::to_value(pdf.words(index, en)?)?)
    }
    fn load(&self, path: &str) -> Result<(&'static str, Vec<u8>)> {
        let mut parts = path.trim_start_matches('/').splitn(3, '/');
        let token = parts.next().context("文档")?.parse::<u64>()?;
        let kind = parts.next().context("类型")?;
        let arg = parts.next().context("资源")?;
        let (active, source) = self.0.read().unwrap().clone().context("已关闭")?;
        ensure!(token == active, "文档已切换");
        match (kind, source) {
            ("page", Source::Pdf(pdf)) => {
                let (n, edge) = arg.split_once('/').context("页码")?;
                Ok(("image/png", pdf.png(n.parse()?, edge.parse()?)?))
            }
            ("tile", Source::Pdf(pdf)) => {
                let parts = arg
                    .split('/')
                    .map(str::parse::<u32>)
                    .collect::<Result<Vec<_>, _>>()?;
                let [n, edge, grid, x, y] = parts[..] else {
                    bail!("分块参数")
                };
                Ok(("image/png", pdf.tile(n, edge, [grid, x, y])?))
            }
            ("image", Source::Markdown(path)) => {
                let raw = percent_encoding::percent_decode_str(arg).decode_utf8()?;
                local_image(&path, &raw)
            }
            _ => bail!("未知资源"),
        }
    }
    pub fn handler(
        &self,
    ) -> impl Fn(&str, wry::http::Request<Vec<u8>>, RequestAsyncResponder) + Send + Sync + 'static
    {
        let (tx, rx) = mpsc::channel::<(String, RequestAsyncResponder)>();
        let rx = Arc::new(std::sync::Mutex::new(rx));
        for _ in 0..2 {
            let rx = rx.clone();
            let resources = self.clone();
            std::thread::spawn(move || {
                let _apt = paper::Apartment::enter();
                loop {
                    let job = rx.lock().unwrap().recv();
                    let Ok((path, response)) = job else { break };
                    let (status, mime, data) = match resources.load(&path) {
                        Ok((mime, data)) => (200, mime, data),
                        Err(_) => (404, "text/plain", Vec::new()),
                    };
                    response.respond(
                        Response::builder()
                            .status(status)
                            .header("Content-Type", mime)
                            .header("Cache-Control", "no-store")
                            .header("X-Content-Type-Options", "nosniff")
                            .body(data)
                            .unwrap(),
                    );
                }
            });
        }
        move |_, request, reply| {
            let _ = tx.send((request.uri().path().to_owned(), reply));
        }
    }
}

fn local_image(md: &Path, src: &str) -> Result<(&'static str, Vec<u8>)> {
    let raw = src.split(['?', '#']).next().unwrap_or("").trim();
    let decoded = percent_encoding::percent_decode_str(raw).decode_utf8()?;
    let path = decoded.replace('\\', "/");
    let path = if path.to_ascii_lowercase().starts_with("file:///") {
        &path[8..]
    } else {
        path.as_str()
    };
    let path = if path.starts_with('/') && path.as_bytes().get(2) == Some(&b':') {
        &path[1..]
    } else {
        path
    };
    let volume = path.as_bytes().get(1) == Some(&b':')
        && path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && path.as_bytes().get(2) == Some(&b'/');
    let tail = if volume { &path[3..] } else { path };
    ensure!(
        !tail.starts_with('/') && !tail.contains(':') && !path.is_empty(),
        "仅支持本机文件"
    );
    let p = md.parent().context("文稿目录")?.join(path);
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    ensure!(
        matches!(
            ext.as_str(),
            "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "svg"
        ),
        "图片类型"
    );
    let meta = fs::metadata(&p)?;
    ensure!(
        meta.is_file() && meta.len() <= 24 * 1024 * 1024,
        "图片超过大小限制"
    );
    let bytes = fs::read(&p)?;
    if ext == "svg" {
        let svg = std::str::from_utf8(&bytes)?
            .trim_start_matches('\u{feff}')
            .trim_start();
        ensure!(
            svg.starts_with("<svg") || svg.starts_with("<?xml") && svg.contains("<svg"),
            "SVG 格式"
        );
        return Ok(("image/svg+xml", bytes));
    }
    let fmt = image::guess_format(&bytes)?;
    use image::ImageFormat::*;
    ensure!(matches!(fmt, Png | Jpeg | Gif | WebP | Bmp), "格式不支持");
    let (w, h) = image::ImageReader::with_format(Cursor::new(&bytes), fmt).into_dimensions()?;
    ensure!(u64::from(w) * u64::from(h) <= 48_000_000, "图片像素过多");
    Ok((fmt.to_mime_type(), bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_markdown_paths() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        let img = root.join("图 1.png");
        fs::write(&img, include_bytes!("../assets/md.png"))?;
        fs::create_dir(root.join("notes"))?;
        let md = root.join("notes/test.md");
        for s in [
            "../图%201.png".to_string(),
            r"..\图 1.png".into(),
            img.to_string_lossy().to_string(),
            format!("file:///{}", img.display().to_string().replace('\\', "/")),
        ] {
            assert_eq!(local_image(&md, &s)?.0, "image/png");
        }
        for s in [
            "https://example.com/x.png",
            "file://server/x.png",
            r"\\server\file.png",
            "../notes/test.md",
            "data:abc",
        ] {
            assert!(local_image(&md, s).is_err());
        }
        Ok(())
    }
}
