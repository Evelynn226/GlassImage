//! Windows Shell PDF/EPUB/MD thumbnail COM server. Registration is handled externally.

#![cfg(windows)]
#![deny(unsafe_op_in_unsafe_fn)]

mod bitmap;
mod pdf;
mod stream;

use std::cell::RefCell;
use std::ffi::c_void;
use std::io::BufReader;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr::{self, NonNull};
use std::sync::atomic::{AtomicU32, Ordering};
use windows::core::{IUnknown, IUnknown_Vtbl, Interface, BOOL, GUID, HRESULT};
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, ERROR_ALREADY_INITIALIZED, E_INVALIDARG,
    E_NOINTERFACE, E_OUTOFMEMORY, E_POINTER, E_UNEXPECTED, RPC_E_CALL_REJECTED, STG_E_ACCESSDENIED,
    S_FALSE, S_OK,
};
use windows::Win32::Graphics::Gdi::HBITMAP;
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Vtbl, IStream, STGM_WRITE};
use windows::Win32::UI::Shell::PropertiesSystem::{
    IInitializeWithStream, IInitializeWithStream_Vtbl,
};
use windows::Win32::UI::Shell::{
    IThumbnailProvider, IThumbnailProvider_Vtbl, WTSAT_ARGB, WTSAT_UNKNOWN, WTS_ALPHATYPE,
    WTS_E_FAILEDEXTRACTION,
};

const CLSID_MD: GUID = GUID::from_u128(0x189ac473_50e9_4ec8_9e58_3c06af2523fc);
const CLSID_BOOK: GUID = GUID::from_u128(0xb2e3ab61_9378_41d4_9223_864b39fe2719);
const CLSID_PDF: GUID = GUID::from_u128(0x5edfbd71_ee91_41f8_a35c_d6a94cfefb93);
const ALREADY_INITIALIZED: HRESULT = HRESULT::from_win32(ERROR_ALREADY_INITIALIZED.0);

// Sum of live COM objects and outstanding LockServer locks. A single counter makes the unload
// decision an atomic snapshot; use a separate, checked lock count to reject unbalanced unlocks.
static MODULE_REFS: AtomicU32 = AtomicU32::new(0);
static SERVER_LOCKS: AtomicU32 = AtomicU32::new(0);

fn increment(count: &AtomicU32) -> Result<u32, u32> {
    update(count, |n| n.checked_add(1))
}

fn decrement(count: &AtomicU32) -> Result<u32, u32> {
    update(count, |n| n.checked_sub(1))
}

// Use a CAS loop rather than the renamed fetch_update/try_update method to remain compatible
// with the same Rust minimum version as the image dependency.
fn update(count: &AtomicU32, checked: impl Fn(u32) -> Option<u32>) -> Result<u32, u32> {
    let mut current = count.load(Ordering::Acquire);
    loop {
        let next = checked(current).ok_or(current)?;
        match count.compare_exchange_weak(current, next, Ordering::AcqRel, Ordering::Acquire) {
            Ok(old) => return Ok(old),
            Err(old) => current = old,
        }
    }
}

struct ModuleRef;

impl ModuleRef {
    fn new() -> Result<Self, HRESULT> {
        increment(&MODULE_REFS).map_err(|_| E_OUTOFMEMORY)?;
        Ok(Self)
    }
}

impl Drop for ModuleRef {
    fn drop(&mut self) {
        let _ = decrement(&MODULE_REFS);
    }
}

// ComObject fields that hold a vtable pointer must stay at their C-layout offsets. Use the
// windows crate's generated vtable structs so exact interface signatures match the Windows ABI.
// This provider is apartment-threaded, not agile: its IStream must remain on the COM apartment
// that initialized it. RefCell's fallible borrows also reject stream-triggered reentrant calls.
#[repr(C)]
struct Provider {
    thumbnail: &'static IThumbnailProvider_Vtbl,
    initializer: &'static IInitializeWithStream_Vtbl,
    refs: AtomicU32,
    stream: RefCell<Option<IStream>>,
    _module: ModuleRef,
    markdown: bool,
}

#[repr(C)]
struct Factory {
    vtable: &'static IClassFactory_Vtbl,
    refs: AtomicU32,
    _module: ModuleRef,
    markdown: bool,
}

const INITIALIZER_OFFSET: usize = std::mem::offset_of!(Provider, initializer);

fn boundary(f: impl FnOnce() -> HRESULT) -> HRESULT {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(hr) => hr,
        Err(payload) => {
            // Arbitrary panic payloads can themselves panic on drop; do not unwind through COM.
            std::mem::forget(payload);
            E_UNEXPECTED
        }
    }
}

/// Clears an interface output before any meaningful work, including IID validation.
unsafe fn query_args(
    iid: *const GUID,
    out: *mut *mut c_void,
) -> Result<(GUID, NonNull<*mut c_void>), HRESULT> {
    let out = NonNull::new(out).ok_or(E_POINTER)?;
    unsafe { out.as_ptr().write(ptr::null_mut()) };
    let iid = unsafe { iid.as_ref() }.ok_or(E_POINTER)?;
    Ok((*iid, out))
}

fn add_ref(refs: &AtomicU32) -> u32 {
    // COM clients must balance references. In the unreachable overflow case, abort rather than
    // let an uncounted reference cause a use-after-free.
    increment(refs).unwrap_or_else(|_| std::process::abort()) + 1
}

unsafe fn final_release<T>(object: *mut T, refs: *const AtomicU32) -> u32 {
    let old = decrement(unsafe { &*refs }).unwrap_or_else(|_| std::process::abort());
    if old == 1 {
        // All other callers have released their references. No access to refs after this drop.
        let _ = boundary(|| {
            drop(unsafe { Box::from_raw(object) });
            S_OK
        });
    }
    old - 1
}

unsafe fn provider_query(
    provider: *mut Provider,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    boundary(|| {
        let (iid, out) = match unsafe { query_args(iid, out) } {
            Ok(args) => args,
            Err(hr) => return hr,
        };
        let interface = if iid == IUnknown::IID || iid == IThumbnailProvider::IID {
            provider.cast::<c_void>() // Canonical IUnknown, regardless of interface queried from.
        } else if iid == IInitializeWithStream::IID {
            unsafe { ptr::addr_of_mut!((*provider).initializer).cast() }
        } else {
            return E_NOINTERFACE;
        };
        add_ref(unsafe { &(*provider).refs });
        unsafe { out.as_ptr().write(interface) };
        S_OK
    })
}

unsafe extern "system" fn thumbnail_query(
    this: *mut c_void,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    unsafe { provider_query(this.cast(), iid, out) }
}

unsafe extern "system" fn thumbnail_add_ref(this: *mut c_void) -> u32 {
    unsafe { add_ref(&(*this.cast::<Provider>()).refs) }
}

unsafe extern "system" fn thumbnail_release(this: *mut c_void) -> u32 {
    let provider = this.cast::<Provider>();
    unsafe { final_release(provider, ptr::addr_of!((*provider).refs)) }
}

unsafe fn initializer_owner(this: *mut c_void) -> *mut Provider {
    // `this` points at the initializer vtable field in a live Provider allocation.
    unsafe { this.cast::<u8>().sub(INITIALIZER_OFFSET).cast() }
}

unsafe extern "system" fn initializer_query(
    this: *mut c_void,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    unsafe { provider_query(initializer_owner(this), iid, out) }
}

unsafe extern "system" fn initializer_add_ref(this: *mut c_void) -> u32 {
    unsafe { add_ref(&(*initializer_owner(this)).refs) }
}

unsafe extern "system" fn initializer_release(this: *mut c_void) -> u32 {
    let provider = unsafe { initializer_owner(this) };
    unsafe { final_release(provider, ptr::addr_of!((*provider).refs)) }
}

unsafe extern "system" fn initialize(
    this: *mut c_void,
    raw_stream: *mut c_void,
    mode: u32,
) -> HRESULT {
    boundary(|| {
        // This borrows the input pointer without consuming the caller's reference.
        let Some(stream) = (unsafe { IStream::from_raw_borrowed(&raw_stream) }) else {
            return E_POINTER;
        };
        let provider = unsafe { &*initializer_owner(this) };
        let Ok(mut slot) = provider.stream.try_borrow_mut() else {
            return RPC_E_CALL_REJECTED;
        };
        if slot.is_some() {
            return ALREADY_INITIALIZED;
        }
        // STGM access is in the two low bits. Sharing and other flags are irrelevant;
        // readonly and readwrite streams both support the read-only adapter.
        if mode & 0b11 == STGM_WRITE.0 || mode & 0b11 == 0b11 {
            return STG_E_ACCESSDENIED;
        }
        *slot = Some(stream.clone());
        S_OK
    })
}

unsafe extern "system" fn get_thumbnail(
    this: *mut c_void,
    cx: u32,
    bitmap: *mut HBITMAP,
    alpha: *mut WTS_ALPHATYPE,
) -> HRESULT {
    boundary(|| {
        if !bitmap.is_null() {
            unsafe { bitmap.write(HBITMAP::default()) };
        }
        if !alpha.is_null() {
            unsafe { alpha.write(WTSAT_UNKNOWN) };
        }
        if bitmap.is_null() || alpha.is_null() {
            return E_POINTER;
        }
        if cx == 0 {
            return E_INVALIDARG;
        }
        let provider = unsafe { &*this.cast::<Provider>() };
        let Ok(slot) = provider.stream.try_borrow_mut() else {
            // A stream has one cursor; don't decode from it in a reentrant call.
            return RPC_E_CALL_REJECTED;
        };
        let Some(stream) = slot.as_ref() else {
            return E_UNEXPECTED;
        };
        let result = if provider.markdown {
            bitmap::from_cover(include_bytes!("../../assets/md.png"), cx)
        } else {
            extract(stream, cx).unwrap_or(Err(WTS_E_FAILEDEXTRACTION))
        };
        let result = match result {
            Ok(result) => result,
            Err(hr) => return hr,
        };
        // HBITMAP is now owned by the caller. Nothing that can unwind follows this transfer.
        unsafe {
            bitmap.write(result.into_raw());
            alpha.write(WTSAT_ARGB);
        }
        S_OK
    })
}

static THUMBNAIL_VTABLE: IThumbnailProvider_Vtbl = IThumbnailProvider_Vtbl {
    base__: IUnknown_Vtbl {
        QueryInterface: thumbnail_query,
        AddRef: thumbnail_add_ref,
        Release: thumbnail_release,
    },
    GetThumbnail: get_thumbnail,
};

static INITIALIZER_VTABLE: IInitializeWithStream_Vtbl = IInitializeWithStream_Vtbl {
    base__: IUnknown_Vtbl {
        QueryInterface: initializer_query,
        AddRef: initializer_add_ref,
        Release: initializer_release,
    },
    Initialize: initialize,
};

unsafe extern "system" fn factory_query(
    this: *mut c_void,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    boundary(|| {
        let (iid, out) = match unsafe { query_args(iid, out) } {
            Ok(args) => args,
            Err(hr) => return hr,
        };
        if iid != IClassFactory::IID && iid != IUnknown::IID {
            return E_NOINTERFACE;
        }
        unsafe {
            factory_add_ref(this);
            out.as_ptr().write(this);
        }
        S_OK
    })
}

unsafe extern "system" fn factory_add_ref(this: *mut c_void) -> u32 {
    unsafe { add_ref(&(*this.cast::<Factory>()).refs) }
}

unsafe extern "system" fn factory_release(this: *mut c_void) -> u32 {
    let factory = this.cast::<Factory>();
    unsafe { final_release(factory, ptr::addr_of!((*factory).refs)) }
}

unsafe extern "system" fn create_instance(
    _this: *mut c_void,
    outer: *mut c_void,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    boundary(|| {
        let (iid, out) = match unsafe { query_args(iid, out) } {
            Ok(args) => args,
            Err(hr) => return hr,
        };
        if !outer.is_null() {
            return CLASS_E_NOAGGREGATION;
        }
        if iid != IUnknown::IID
            && iid != IThumbnailProvider::IID
            && iid != IInitializeWithStream::IID
        {
            return E_NOINTERFACE;
        }
        let module = match ModuleRef::new() {
            Ok(module) => module,
            Err(hr) => return hr,
        };
        let provider = Box::into_raw(Box::new(Provider {
            markdown: unsafe { (*_this.cast::<Factory>()).markdown },
            thumbnail: &THUMBNAIL_VTABLE,
            initializer: &INITIALIZER_VTABLE,
            refs: AtomicU32::new(1),
            stream: RefCell::new(None),
            _module: module,
        }));
        let interface = if iid == IInitializeWithStream::IID {
            unsafe { ptr::addr_of_mut!((*provider).initializer).cast() }
        } else {
            provider.cast()
        };
        unsafe { out.as_ptr().write(interface) };
        S_OK
    })
}

unsafe extern "system" fn lock_server(_this: *mut c_void, lock: BOOL) -> HRESULT {
    if lock.as_bool() {
        if increment(&MODULE_REFS).is_err() {
            return E_OUTOFMEMORY;
        }
        if increment(&SERVER_LOCKS).is_err() {
            let _ = decrement(&MODULE_REFS);
            return E_OUTOFMEMORY;
        }
    } else {
        if decrement(&SERVER_LOCKS).is_err() {
            return E_UNEXPECTED;
        }
        let _ = decrement(&MODULE_REFS);
    }
    S_OK
}

static FACTORY_VTABLE: IClassFactory_Vtbl = IClassFactory_Vtbl {
    base__: IUnknown_Vtbl {
        QueryInterface: factory_query,
        AddRef: factory_add_ref,
        Release: factory_release,
    },
    CreateInstance: create_instance,
    LockServer: lock_server,
};

/// Standard COM activation entry point.
///
/// # Safety
/// Non-null GUID pointers must be readable and `out` must point to a writable interface slot.
#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(
    clsid: *const GUID,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    boundary(|| {
        let (iid, out) = match unsafe { query_args(iid, out) } {
            Ok(args) => args,
            Err(hr) => return hr,
        };
        let Some(clsid) = (unsafe { clsid.as_ref() }) else {
            return E_POINTER;
        };
        if *clsid != CLSID_BOOK && *clsid != CLSID_MD && *clsid != CLSID_PDF {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        if iid != IClassFactory::IID && iid != IUnknown::IID {
            return E_NOINTERFACE;
        }
        let module = match ModuleRef::new() {
            Ok(module) => module,
            Err(hr) => return hr,
        };
        let factory = Box::into_raw(Box::new(Factory {
            markdown: *clsid == CLSID_MD,
            vtable: &FACTORY_VTABLE,
            refs: AtomicU32::new(1),
            _module: module,
        }));
        unsafe { out.as_ptr().write(factory.cast()) };
        S_OK
    })
}

#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if MODULE_REFS.load(Ordering::Acquire) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}

fn extract(stream: &IStream, cx: u32) -> Option<Result<bitmap::Bitmap, HRESULT>> {
    use std::io::{Read, Seek};
    let mut input = BufReader::with_capacity(65536, stream::Reader::new(stream).ok()?);
    let mut sig = [0u8; 1024];
    let n = input.read(&mut sig).ok()?;
    input.rewind().ok()?;
    if !sig.starts_with(b"PK") && sig[..n].windows(5).any(|w| w == b"%PDF-") {
        if let Some(image) = pdf::render(&mut input, cx) {
            return Some(bitmap::from_bgra(image));
        }
        // Small-file fallback when the optional native decoder is unavailable.
        let mut input = stream::Reader::new(stream).ok()?;
        const MAX: u64 = 32 * 1024 * 1024;
        if input.seek(std::io::SeekFrom::End(0)).ok()? > MAX {
            return None;
        }
        input.rewind().ok()?;
        let mut bytes = Vec::new();
        input.take(MAX).read_to_end(&mut bytes).ok()?;
        Some(bitmap::from_cover(&paper::cover(bytes, cx).ok()?, cx))
    } else {
        if input.seek(std::io::SeekFrom::End(0)).ok()? > 512 * 1024 * 1024 {
            return None;
        }
        input.rewind().ok()?;
        Some(bitmap::from_cover(
            &folio_epub::extract_cover(input).ok()??.bytes,
            cx,
        ))
    }
}
