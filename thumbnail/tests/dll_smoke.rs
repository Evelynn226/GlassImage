//! Calls the real DLL's exports and COM vtables without COM registration or Explorer.
//!
//! Run from the workspace root:
//! `cargo build -p reader-thumbnail`, then
//! `cargo test -p reader-thumbnail --test dll_smoke -- --ignored`.
//! Use `--release` on both commands for a release DLL, or set `READER_THUMBNAIL_DLL`
//! explicitly. `READER_THUMBNAIL_FIXTURE` optionally adds a real EPUB with a raster cover.

#![cfg(windows)]

use image::ImageEncoder;
use libloading::Library;
use std::ffi::{c_void, OsString};
use std::io::{Cursor, Write};
use std::mem;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr;
use windows::core::{IUnknown, Interface, GUID, HRESULT, PCWSTR};
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, ERROR_ALREADY_INITIALIZED, E_INVALIDARG,
    E_NOINTERFACE, E_POINTER, E_UNEXPECTED, STG_E_ACCESSDENIED, S_FALSE, S_OK,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetObjectW, GetPixel, SelectObject, DIBSECTION,
    HBITMAP,
};
use windows::Win32::System::Com::{
    CoInitializeEx, CoUninitialize, IClassFactory, IStream, COINIT_APARTMENTTHREADED, STGM_READ,
    STGM_SHARE_DENY_WRITE, STGM_WRITE,
};
use windows::Win32::UI::Shell::PropertiesSystem::IInitializeWithStream;
use windows::Win32::UI::Shell::{
    IThumbnailProvider, SHCreateMemStream, SHCreateStreamOnFileEx, WTSAT_ARGB, WTSAT_UNKNOWN,
    WTS_E_FAILEDEXTRACTION,
};
use zip::{write::SimpleFileOptions, ZipWriter};

const CLSID: GUID = GUID::from_u128(0xb2e3ab61_9378_41d4_9223_864b39fe2719);
const SIZE: u32 = 256;
type GetClass = unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;
type CanUnload = unsafe extern "system" fn() -> HRESULT;

struct Apartment;
impl Apartment {
    fn new() -> Self {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .ok()
            .expect("initialize COM STA");
        Self
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct OwnedBitmap(HBITMAP);
impl OwnedBitmap {
    fn section(&self) -> DIBSECTION {
        assert!(!self.0.is_invalid());
        let mut section = DIBSECTION::default();
        let size = mem::size_of_val(&section) as i32;
        let got = unsafe {
            GetObjectW(
                self.0.into(),
                size,
                Some(ptr::from_mut(&mut section).cast()),
            )
        };
        assert_eq!(got, size, "GetThumbnail should return a DIB section");
        assert_eq!(section.dsBm.bmBitsPixel, 32);
        assert!(!section.dsBm.bmBits.is_null());
        section
    }
}
impl Drop for OwnedBitmap {
    fn drop(&mut self) {
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}

fn dll_path() -> PathBuf {
    if let Some(path) = std::env::var_os("READER_THUMBNAIL_DLL") {
        return std::fs::canonicalize(&path)
            .expect("READER_THUMBNAIL_DLL should specify a DLL file");
    }
    // Supports target/debug and target/<triple>/debug, including Cargo's deps/build subdirs.
    let test_exe = std::env::current_exe().unwrap();
    test_exe
        .ancestors()
        .skip(1)
        .flat_map(|dir| {
            [
                dir.join("reader_thumbnail.dll"),
                dir.join("deps/reader_thumbnail.dll"),
            ]
        })
        .find(|path| path.is_file())
        .expect("build reader-thumbnail first or set READER_THUMBNAIL_DLL")
}

#[test]
#[ignore = "requires the built DLL; see the commands at the top of this file"]
fn exports_class_factory_and_thumbnails_without_registry() {
    let _apartment = Apartment::new();
    let path = dll_path();
    let dll =
        unsafe { Library::new(&path) }.unwrap_or_else(|e| panic!("load {}: {e}", path.display()));
    // Keep Library alive until all interfaces from the DLL have been released.
    let get_class = unsafe { dll.get::<GetClass>(b"DllGetClassObject\0") }.unwrap();
    let can_unload = unsafe { dll.get::<CanUnload>(b"DllCanUnloadNow\0") }.unwrap();
    assert_eq!(unsafe { can_unload() }, S_OK);
    let invalid = GUID::from_u128(1);
    let mut raw = ptr::dangling_mut::<c_void>();
    assert_eq!(
        unsafe { get_class(&invalid, &IClassFactory::IID, &mut raw) },
        CLASS_E_CLASSNOTAVAILABLE
    );
    assert!(raw.is_null());
    raw = ptr::dangling_mut();
    assert_eq!(
        unsafe { get_class(&CLSID, &invalid, &mut raw) },
        E_NOINTERFACE
    );
    assert!(raw.is_null());
    assert_eq!(
        unsafe { get_class(&CLSID, &IClassFactory::IID, ptr::null_mut()) },
        E_POINTER
    );
    unsafe { get_class(&CLSID, &IClassFactory::IID, &mut raw) }
        .ok()
        .unwrap();
    let factory = unsafe { IClassFactory::from_raw(raw) };
    assert_eq!(unsafe { can_unload() }, S_FALSE);
    assert_eq!(
        unsafe { factory.LockServer(false) }.unwrap_err().code(),
        E_UNEXPECTED
    );
    unsafe { factory.LockServer(true) }.unwrap();
    let outer = factory.cast::<IUnknown>().unwrap();
    assert_eq!(
        unsafe { factory.CreateInstance::<_, IThumbnailProvider>(&outer) }
            .unwrap_err()
            .code(),
        CLASS_E_NOAGGREGATION
    );
    drop(outer);

    let thumbnail: IThumbnailProvider = unsafe { factory.CreateInstance(None) }.unwrap();
    let initializer: IInitializeWithStream = thumbnail.cast().unwrap();
    assert_eq!(
        thumbnail.cast::<IUnknown>().unwrap().as_raw(),
        initializer.cast::<IUnknown>().unwrap().as_raw()
    );
    assert_eq!(
        thumbnail.cast::<IClassFactory>().unwrap_err().code(),
        E_NOINTERFACE
    );
    assert_eq!(
        unsafe { initializer.Initialize(None::<&IStream>, STGM_READ.0) }
            .unwrap_err()
            .code(),
        E_POINTER
    );
    assert_thumbnail_failure(&thumbnail, 0, E_INVALIDARG);
    assert_thumbnail_failure(&thumbnail, SIZE, E_UNEXPECTED);

    let bytes = synthetic_epub(true);
    let stream = unsafe { SHCreateMemStream(Some(&bytes)) }.unwrap();
    assert_eq!(
        unsafe { initializer.Initialize(&stream, STGM_WRITE.0) }
            .unwrap_err()
            .code(),
        STG_E_ACCESSDENIED
    );
    unsafe { initializer.Initialize(&stream, STGM_READ.0) }.unwrap();
    assert_eq!(
        unsafe { initializer.Initialize(&stream, STGM_READ.0) }
            .unwrap_err()
            .code(),
        HRESULT::from_win32(ERROR_ALREADY_INITIALIZED.0)
    );
    drop(stream); // Verify Initialize retained its own reference.
    drop(initializer);

    let bitmap = thumbnail_at(&thumbnail, SIZE);
    let section = bitmap.section();
    assert_eq!(section.dsBm.bmWidth, 1);
    assert_eq!(section.dsBm.bmHeight, 2);
    assert_eq!(section.dsBm.bmWidthBytes, 4);
    let pixels = unsafe { std::slice::from_raw_parts(section.dsBm.bmBits.cast::<u8>(), 8) };
    assert_eq!(pixels, [25, 50, 100, 128, 6, 5, 4, 255]);
    // Some Windows versions normalize dsBmih.biHeight to its absolute value on GetObjectW.
    // Check orientation by comparing GDI's logical row order with the raw physical row order.
    let dc = unsafe { CreateCompatibleDC(None) };
    assert!(!dc.is_invalid());
    let previous = unsafe { SelectObject(dc, bitmap.0.into()) };
    let rows = unsafe { [GetPixel(dc, 0, 0).0, GetPixel(dc, 0, 1).0] };
    if !previous.is_invalid() {
        unsafe { SelectObject(dc, previous) };
    }
    let _ = unsafe { DeleteDC(dc) };
    assert!(!previous.is_invalid());
    assert_eq!(rows, [0x0019_3264, 0x0006_0504], "top-down DIB");

    let tiny_bitmap = thumbnail_at(&thumbnail, 1);
    let tiny = tiny_bitmap.section();
    assert_eq!((tiny.dsBm.bmWidth, tiny.dsBm.bmHeight), (1, 1));
    assert_thumbnail_failure(&thumbnail, 0, E_INVALIDARG);

    for bytes in [synthetic_epub(false), b"invalid ZIP".to_vec()] {
        let init: IInitializeWithStream = unsafe { factory.CreateInstance(None) }.unwrap();
        let stream = unsafe { SHCreateMemStream(Some(&bytes)) }.unwrap();
        unsafe { init.Initialize(&stream, STGM_READ.0) }.unwrap();
        assert_thumbnail_failure(&init.cast().unwrap(), SIZE, WTS_E_FAILEDEXTRACTION);
    }
    if let Some(path) = std::env::var_os("READER_THUMBNAIL_FIXTURE") {
        real_fixture(&factory, path);
    }

    unsafe { factory.LockServer(false) }.unwrap();
    drop(factory);
    assert_eq!(unsafe { can_unload() }, S_FALSE, "provider is still alive");
    drop(thumbnail);
    assert_eq!(unsafe { can_unload() }, S_OK);
    // A server lock can outlive its factory and be released through another factory.
    for locked in [true, false] {
        unsafe { get_class(&CLSID, &IClassFactory::IID, &mut raw) }
            .ok()
            .unwrap();
        let factory = unsafe { IClassFactory::from_raw(raw) };
        unsafe { factory.LockServer(locked) }.unwrap();
        drop(factory);
        assert_eq!(unsafe { can_unload() }, if locked { S_FALSE } else { S_OK });
    }
    // The caller owns the bitmap independently of all COM references.
    assert_eq!(bitmap.section().dsBm.bmWidth, 1);
}

fn assert_thumbnail_failure(provider: &IThumbnailProvider, cx: u32, hr: HRESULT) {
    let mut handle = HBITMAP(ptr::dangling_mut());
    let mut alpha = WTSAT_ARGB;
    assert_eq!(
        unsafe { provider.GetThumbnail(cx, &mut handle, &mut alpha) }
            .unwrap_err()
            .code(),
        hr
    );
    assert!(handle.0.is_null());
    assert_eq!(alpha, WTSAT_UNKNOWN);
}

fn thumbnail_at(provider: &IThumbnailProvider, cx: u32) -> OwnedBitmap {
    let mut handle = HBITMAP::default();
    let mut alpha = WTSAT_UNKNOWN;
    unsafe { provider.GetThumbnail(cx, &mut handle, &mut alpha) }.unwrap();
    let bitmap = OwnedBitmap(handle);
    assert_eq!(alpha, WTSAT_ARGB);
    assert!(!bitmap.0.is_invalid());
    bitmap
}

fn real_fixture(factory: &IClassFactory, path: OsString) {
    let mut wide: Vec<_> = path.encode_wide().collect();
    wide.push(0);
    let stream = unsafe {
        SHCreateStreamOnFileEx(
            PCWSTR(wide.as_ptr()),
            STGM_READ.0 | STGM_SHARE_DENY_WRITE.0,
            0,
            false,
            None::<&IStream>,
        )
    }
    .unwrap_or_else(|e| panic!("open fixture {}: {e}", PathBuf::from(&path).display()));
    let init: IInitializeWithStream = unsafe { factory.CreateInstance(None) }.unwrap();
    unsafe { init.Initialize(&stream, STGM_READ.0) }.unwrap();
    let bitmap = thumbnail_at(&init.cast().unwrap(), SIZE);
    let section = bitmap.section();
    for dimension in [section.dsBm.bmWidth, section.dsBm.bmHeight] {
        assert!((1..=SIZE as i32).contains(&dimension));
    }
}

fn synthetic_epub(with_cover: bool) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut entry = |path, bytes: &[u8]| {
        zip.start_file(path, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    };
    entry("mimetype", b"application/epub+zip");
    entry("META-INF/container.xml", br#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="EPUB/book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#);
    const OPF: &str = r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">urn:epub:thumbnail-smoke</dc:identifier><dc:title>Thumbnail smoke</dc:title><dc:language>en</dc:language><meta property="dcterms:modified">2024-01-01T00:00:00Z</meta></metadata><manifest><item id="page" href="page.xhtml" media-type="application/xhtml+xml"/><item id="nav" href="nav.xhtml" properties="nav" media-type="application/xhtml+xml"/>{cover}</manifest><spine><itemref idref="page"/></spine></package>"#;
    let cover = if with_cover {
        r#"<item id="cover" href="cover.png" properties="cover-image" media-type="image/png"/>"#
    } else {
        ""
    };
    entry("EPUB/book.opf", OPF.replace("{cover}", cover).as_bytes());
    entry("EPUB/page.xhtml", br#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Page</title></head><body><p>Test</p></body></html>"#);
    entry("EPUB/nav.xhtml", br#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>Contents</title></head><body><nav epub:type="toc"><ol><li><a href="page.xhtml">Page</a></li></ol></nav></body></html>"#);
    if with_cover {
        let mut png = Vec::new();
        let pixels = [200, 100, 50, 128, 4, 5, 6, 255];
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&pixels, 1, 2, image::ExtendedColorType::Rgba8)
            .unwrap();
        entry("EPUB/cover.png", &png);
    }
    zip.finish().unwrap().into_inner()
}
