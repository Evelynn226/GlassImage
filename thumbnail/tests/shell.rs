//! Integration test against the registered Windows Shell. Run after --register.
use windows::{
    core::HSTRING,
    Win32::{
        Foundation::SIZE,
        Graphics::Gdi::{DeleteObject, GetObjectW, BITMAP},
        System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
        UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_THUMBNAILONLY},
    },
};
#[test]
#[ignore = "requires local GlassReader integration"]
fn registered_covers() {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    let mut failures = 0;
    for name in ["渡口与灯.epub", "旷野来信.pdf", "阅读札记.md"] {
        let copy = dir
            .join(".work")
            .join(format!("{}-{}", std::process::id(), name));
        std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
        std::fs::copy(dir.join("tests/fixtures").join(name), &copy).unwrap();
        unsafe {
            let item: IShellItemImageFactory =
                SHCreateItemFromParsingName(&HSTRING::from(copy.as_os_str()), None).unwrap();
            match item.GetImage(SIZE { cx: 256, cy: 256 }, SIIGBF_THUMBNAILONLY) {
                Ok(bitmap) => {
                    let mut meta = BITMAP::default();
                    GetObjectW(
                        bitmap.into(),
                        std::mem::size_of::<BITMAP>() as i32,
                        Some(std::ptr::addr_of_mut!(meta).cast()),
                    );
                    println!("{name} {}x{}", meta.bmWidth, meta.bmHeight);
                    assert!(meta.bmWidth > 100 && meta.bmHeight > 100);
                    let _ = DeleteObject(bitmap.into());
                }
                Err(e) => {
                    eprintln!("{name}: {e}");
                    failures += 1;
                }
            }
        }
        std::fs::remove_file(copy).unwrap();
    }
    unsafe { CoUninitialize() }
    assert_eq!(failures, 0);
}

#[test]
#[ignore = "run after registering the current build"]
fn selectable_in_open_with() {
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{SHAssocEnumHandlers, ASSOC_FILTER_NONE},
    };
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        for ext in [".pdf", ".epub", ".md", ".markdown"] {
            let items = SHAssocEnumHandlers(&HSTRING::from(ext), ASSOC_FILTER_NONE).unwrap();
            let mut found = false;
            loop {
                let mut slot = [None];
                let mut count = 0;
                items.Next(&mut slot, Some(&mut count)).unwrap();
                if count == 0 {
                    break;
                }
                let app = slot[0].take().unwrap();
                if let Ok(ptr) = app.GetName() {
                    let name = ptr.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(ptr.0.cast()));
                    if name.to_lowercase().contains("glassreader") {
                        println!("{ext} {name}");
                        found = true;
                        break;
                    }
                }
            }
            assert!(
                found,
                "GlassReader missing from Windows Shell handlers for {ext}"
            );
        }
        CoUninitialize()
    }
}

#[test]
#[ignore = "requires local PDF thumbnail registration"]
fn pdf_thumbnail_cache() {
    use windows::Win32::{
        Graphics::Gdi::{CreateCompatibleDC, DeleteDC, GetPixel, SelectObject},
        System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
        UI::Shell::{
            AssocQueryStringW, IShellItem, IThumbnailCache, LocalThumbnailCache, ASSOCF_NONE,
            ASSOCSTR_SHELLEXTENSION, SIIGBF_BIGGERSIZEOK, SIIGBF_RESIZETOFIT, WTS_FORCEEXTRACTION,
        },
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    let normal = root.join("tests/fixtures/旷野来信.pdf");
    let extra = std::env::var_os("READER_LARGE_PDF").map(std::path::PathBuf::from);
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        let mut buf = [0u16; 64];
        let mut len = buf.len() as u32;
        AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR_SHELLEXTENSION,
            windows::core::w!(".pdf"),
            windows::core::w!("{E357FCCD-A995-4576-B01F-234630154E96}"),
            Some(windows::core::PWSTR(buf.as_mut_ptr())),
            &mut len,
        )
        .ok()
        .unwrap();
        let id = String::from_utf16_lossy(&buf[..len as usize - 1]);
        println!("PDF handler: {id}");
        assert!(id.eq_ignore_ascii_case("{5EDFBD71-EE91-41F8-A35C-D6A94CFEFB93}"));
        let cache: IThumbnailCache =
            CoCreateInstance(&LocalThumbnailCache, None, CLSCTX_INPROC_SERVER).unwrap();
        for file in std::iter::once(normal).chain(extra) {
            let item: IShellItem = SHCreateItemFromParsingName(
                &HSTRING::from(std::path::absolute(&file).unwrap().as_os_str()),
                None,
            )
            .unwrap();
            let factory: IShellItemImageFactory = windows::core::Interface::cast(&item).unwrap();
            for edge in [96, 256, 512] {
                let start = std::time::Instant::now();
                let mut result = None;
                cache
                    .GetThumbnail(
                        &item,
                        edge,
                        WTS_FORCEEXTRACTION,
                        Some(&mut result),
                        Some(&mut Default::default()),
                        Some(&mut Default::default()),
                    )
                    .unwrap();
                let shared = result.unwrap();
                let size = shared.GetSize().unwrap();
                println!(
                    "Shell fresh extraction, {} bytes: {}x{}",
                    file.metadata().unwrap().len(),
                    size.cx,
                    size.cy
                );
                assert!(size.cx > 40 && size.cy > size.cx);
                let bm = factory
                    .GetImage(
                        SIZE {
                            cx: edge as i32,
                            cy: edge as i32,
                        },
                        SIIGBF_THUMBNAILONLY | SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK,
                    )
                    .unwrap();
                let mut meta = BITMAP::default();
                GetObjectW(
                    bm.into(),
                    std::mem::size_of::<BITMAP>() as i32,
                    Some(std::ptr::addr_of_mut!(meta).cast()),
                );
                let dc = CreateCompatibleDC(None);
                let previous = SelectObject(dc, bm.into());
                let sun = GetPixel(dc, meta.bmWidth / 2, meta.bmHeight / 2).0;
                let sky = GetPixel(dc, meta.bmWidth / 2, meta.bmHeight / 12).0;
                SelectObject(dc, previous);
                let _ = DeleteDC(dc);
                let _ = DeleteObject(bm.into());
                println!(
                    "center/color sample {sun:06x}, {sky:06x} in {:?}",
                    start.elapsed()
                );
                assert_ne!(sky, sun);
                assert!(sun & 255 > 165 && (sun >> 16) & 255 < 150);
            }
        }
        drop(cache);
        CoUninitialize();
    }
}
