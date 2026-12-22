//! PDF and local OCR. All WinRT blocking waits run on an MTA worker.
use anyhow::{Context, Result, ensure};
use std::path::Path;
use windows::{
    Data::Pdf::{PdfDocument, PdfPageRenderOptions},
    Globalization::Language,
    Graphics::Imaging::BitmapDecoder,
    Media::Ocr::OcrEngine,
    Storage::{
        StorageFile,
        Streams::{DataReader, DataWriter, InMemoryRandomAccessStream},
    },
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::HSTRING,
};

pub struct Apartment(std::marker::PhantomData<*mut ()>);
impl Apartment {
    pub fn enter() -> Result<Self> {
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED)?;
        }
        Ok(Self(std::marker::PhantomData))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}

#[derive(serde::Serialize, Debug)]
pub struct Word {
    pub text: String,
    // Normalized to the rendered page, independent of display scale or zoom.
    pub bounds: [f64; 4],
}

pub struct Pdf(PdfDocument);
impl Pdf {
    pub fn open(path: &Path) -> Result<Self> {
        let path = std::path::absolute(path)?;
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
        Ok(Self(
            PdfDocument::LoadFromFileAsync(&file)?
                .join()
                .context("PDF 打开失败，请确认文件完整且未加密")?,
        ))
    }
    pub fn count(&self) -> Result<u32> {
        Ok(self.0.PageCount()?)
    }
    pub fn aspect(&self, index: u32) -> Result<f32> {
        let page = self.0.GetPage(index)?;
        let size = page.Size()?;
        page.Close()?;
        let aspect = size.Width / size.Height;
        ensure!(aspect.is_finite() && aspect > 0., "无效页面尺寸");
        Ok(aspect)
    }
    fn render(
        &self,
        index: u32,
        edge: u32,
        tile: Option<[u32; 3]>,
    ) -> Result<InMemoryRandomAccessStream> {
        let page = self.0.GetPage(index)?;
        let size = page.Size()?;
        ensure!(
            size.Width > 0.
                && size.Height > 0.
                && size.Width.is_finite()
                && size.Height.is_finite(),
            "页面尺寸无效"
        );
        let edge = edge.clamp(32, if tile.is_some() { 8192 } else { 4096 });
        let scale = edge as f32 / size.Width.max(size.Height);
        let w = ((size.Width * scale).round() as u32).max(1);
        let h = ((size.Height * scale).round() as u32).max(1);
        let opts = PdfPageRenderOptions::new()?;
        if let Some([grid, x, y]) = tile {
            ensure!(
                matches!(grid, 2 | 4 | 8) && x < grid && y < grid && edge <= grid * 1024,
                "分块坐标无效"
            );
            let div = grid as f32;
            opts.SetSourceRect(windows::Foundation::Rect {
                X: size.Width * x as f32 / div,
                Y: size.Height * y as f32 / div,
                Width: size.Width / div,
                Height: size.Height / div,
            })?;
            opts.SetDestinationWidth(w.div_ceil(grid))?;
            opts.SetDestinationHeight(h.div_ceil(grid))?;
        } else {
            opts.SetDestinationWidth(w)?;
            opts.SetDestinationHeight(h)?;
        }
        let buf = InMemoryRandomAccessStream::new()?;
        page.RenderWithOptionsToStreamAsync(&buf, &opts)?.join()?;
        page.Close()?;
        buf.Seek(0)?;
        Ok(buf)
    }
    pub fn png(&self, index: u32, edge: u32) -> Result<Vec<u8>> {
        Self::bytes(self.render(index, edge, None)?)
    }
    pub fn tile(&self, index: u32, edge: u32, coords: [u32; 3]) -> Result<Vec<u8>> {
        Self::bytes(self.render(index, edge, Some(coords))?)
    }
    fn bytes(buf: InMemoryRandomAccessStream) -> Result<Vec<u8>> {
        let n = u32::try_from(buf.Size()?)?;
        let reader = DataReader::CreateDataReader(&buf.GetInputStreamAt(0)?)?;
        ensure!(reader.LoadAsync(n)?.join()? == n, "页面渲染不完整");
        let mut data = vec![0; n as usize];
        reader.ReadBytes(&mut data)?;
        Ok(data)
    }
    pub fn words(&self, index: u32, en: bool) -> Result<Vec<Vec<Word>>> {
        let tag = if en { "en-US" } else { "zh-Hans-CN" };
        let lang = Language::CreateLanguage(&HSTRING::from(tag))?;
        let engine = OcrEngine::TryCreateFromLanguage(&lang)
            .with_context(|| format!("请在 Windows 语言设置中安装 {tag} 的 OCR 功能"))?;
        let stream = self.render(index, 2400.min(OcrEngine::MaxImageDimension()?), None)?;
        let bitmap = BitmapDecoder::CreateAsync(&stream)?
            .join()?
            .GetSoftwareBitmapAsync()?
            .join()?;
        let lines = engine.RecognizeAsync(&bitmap)?.join()?.Lines()?;
        let (w, h) = (bitmap.PixelWidth()? as f64, bitmap.PixelHeight()? as f64);
        let mut result = Vec::new();
        for i in 0..lines.Size()? {
            let words = lines.GetAt(i)?.Words()?;
            let mut line = Vec::new();
            for j in 0..words.Size()? {
                let word = words.GetAt(j)?;
                let r = word.BoundingRect()?;
                let text = word.Text()?.to_string();
                if !text.is_empty() && r.Width > 0. && r.Height > 0. {
                    line.push(Word {
                        text,
                        bounds: [
                            r.X as f64 / w,
                            r.Y as f64 / h,
                            r.Width as f64 / w,
                            r.Height as f64 / h,
                        ],
                    });
                }
            }
            if !line.is_empty() {
                result.push(line);
            }
        }
        Ok(result)
    }
}

/// The shell owns the original STA stream. Only plain bytes cross apartments.
pub fn cover(bytes: Vec<u8>, edge: u32) -> Result<Vec<u8>> {
    std::thread::spawn(move || {
        let _apt = Apartment::enter()?;
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0)?)?;
        writer.WriteBytes(&bytes)?;
        writer.StoreAsync()?.join()?;
        writer.DetachStream()?;
        stream.Seek(0)?;
        let doc = Pdf(PdfDocument::LoadFromStreamAsync(&stream)?.join()?);
        doc.png(0, edge.min(1024))
    })
    .join()
    .map_err(|_| anyhow::anyhow!("封面渲染线程退出"))?
}
