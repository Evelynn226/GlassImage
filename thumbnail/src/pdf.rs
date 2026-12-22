//! Synchronous, bounded, seekable PDFium access to the Shell-owned IStream.
//! The Shell may host other PDF viewers. Load our own binary by absolute path.
use image::RgbaImage;
use libloading::os::windows::Library;
use std::{
    ffi::{c_void, OsString},
    io::{Read, Seek, SeekFrom},
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    sync::Mutex,
};
use windows::{
    core::PCWSTR,
    Win32::{Foundation::HMODULE, System::LibraryLoader::*},
};

type Handle = *mut c_void;
static LOCK: Mutex<()> = Mutex::new(());

// FPDF_FILEACCESS uses Windows unsigned long (32 bits even on x64).
#[repr(C)]
struct Access {
    len: u32,
    read: unsafe extern "C" fn(Handle, u32, *mut u8, u32) -> i32,
    data: Handle,
}

unsafe extern "C" fn block<T: Read + Seek>(
    data: Handle,
    pos: u32,
    dst: *mut u8,
    count: u32,
) -> i32 {
    if dst.is_null() || data.is_null() || pos.checked_add(count).is_none() {
        return 0;
    }
    std::panic::catch_unwind(|| {
        // PDFium calls this synchronously on the originating COM apartment.
        let stream = unsafe { &mut *data.cast::<T>() };
        let buf = unsafe { std::slice::from_raw_parts_mut(dst, count as usize) };
        stream
            .seek(SeekFrom::Start(pos.into()))
            .and_then(|_| stream.read_exact(buf))
            .is_ok() as i32
    })
    .unwrap_or(0)
}

fn load() -> Option<Library> {
    let mut module = HMODULE::default();
    let mut path = vec![0u16; 32768];
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(load as *const () as *const u16),
            &mut module,
        )
        .ok()?;
        let n = GetModuleFileNameW(Some(module), &mut path) as usize;
        if n == 0 || n >= path.len() {
            return None;
        }
        let dll =
            PathBuf::from(OsString::from_wide(&path[..n])).with_file_name("reader_pdfium.dll");
        Library::load_with_flags(dll, LOAD_LIBRARY_SEARCH_SYSTEM32.0).ok()
    }
}

struct Owned(Handle, unsafe extern "C" fn(Handle));
impl Owned {
    fn new(ptr: Handle, close: unsafe extern "C" fn(Handle)) -> Option<Self> {
        if ptr.is_null() {
            None
        } else {
            Some(Self(ptr, close))
        }
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { (self.1)(self.0) }
    }
}
struct Session(unsafe extern "C" fn());
impl Drop for Session {
    fn drop(&mut self) {
        unsafe { (self.0)() }
    }
}

pub fn render<T: Read + Seek>(stream: &mut T, cx: u32) -> Option<RgbaImage> {
    let len = u32::try_from(stream.seek(SeekFrom::End(0)).ok()?).ok()?;
    let mut file = Access {
        len,
        read: block::<T>,
        data: std::ptr::from_mut(stream).cast(),
    };
    // No PDFium calls may overlap. Fail fast if a COM stream re-enters on this thread.
    thread_local! { static ACTIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
    if ACTIVE.replace(true) {
        return None;
    }
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            ACTIVE.set(false)
        }
    }
    let _reset = Reset;
    let _lock = LOCK.lock().ok()?;
    let dll = load()?;
    // PDFium 159 public fpdfview.h ABI. Drop bitmap, page, document and library
    // in reverse order, before unmapping the DLL or releasing the input.
    unsafe {
        macro_rules! api {
            ($name:ident, $sig:ty) => {
                *dll.get::<$sig>(stringify!($name).as_bytes()).ok()?
            };
        }
        let destroy = api!(FPDF_DestroyLibrary, unsafe extern "C" fn());
        api!(FPDF_InitLibrary, unsafe extern "C" fn())();
        let _session = Session(destroy);
        let close_document = api!(FPDF_CloseDocument, unsafe extern "C" fn(Handle));
        let doc = Owned::new(
            api!(
                FPDF_LoadCustomDocument,
                unsafe extern "C" fn(*mut Access, *const i8) -> Handle
            )(&mut file, std::ptr::null()),
            close_document,
        )?;
        let close_page = api!(FPDF_ClosePage, unsafe extern "C" fn(Handle));
        let page = Owned::new(
            api!(FPDF_LoadPage, unsafe extern "C" fn(Handle, i32) -> Handle)(doc.0, 0),
            close_page,
        )?;
        let w = api!(FPDF_GetPageWidthF, unsafe extern "C" fn(Handle) -> f32)(page.0);
        let h = api!(FPDF_GetPageHeightF, unsafe extern "C" fn(Handle) -> f32)(page.0);
        if !(w.is_finite() && h.is_finite() && w > 0. && h > 0.) {
            return None;
        }
        let scale = |n: f32| ((n / w.max(h) * cx.clamp(1, 1024) as f32).round() as i32).max(1);
        let (width, height) = (scale(w), scale(h));
        let mut image = RgbaImage::from_pixel(width as u32, height as u32, image::Rgba([255; 4]));
        let free = api!(FPDFBitmap_Destroy, unsafe extern "C" fn(Handle));
        // BGRx into an opaque white DIB. Repair the unused alpha byte below.
        let bitmap = Owned::new(
            api!(
                FPDFBitmap_CreateEx,
                unsafe extern "C" fn(i32, i32, i32, Handle, i32) -> Handle
            )(width, height, 3, image.as_mut_ptr().cast(), width * 4),
            free,
        )?;
        api!(
            FPDF_RenderPageBitmap,
            unsafe extern "C" fn(Handle, Handle, i32, i32, i32, i32, i32, i32)
        )(bitmap.0, page.0, 0, 0, width, height, 0, 1);
        drop(bitmap);
        for px in image.pixels_mut() {
            px.0[3] = 255;
        }
        Some(image)
    }
}
