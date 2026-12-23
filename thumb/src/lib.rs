//! IInitializeWithStream lets Windows host decoding in its thumbnail surrogate.
use std::{cell::OnceCell, ffi::c_void, ptr};
use windows::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::Com::*,
    UI::Shell::{PropertiesSystem::*, *},
};
use windows_core::{BOOL, GUID, HRESULT, IUnknown, Interface, Ref, Result, implement};
const ID: GUID = GUID::from_u128(0x5139c2bf_5b36_461c_a4c8_108667df543d);

#[implement(IInitializeWithStream, IThumbnailProvider)]
struct Provider(OnceCell<(Vec<u8>, String)>);
impl IInitializeWithStream_Impl for Provider_Impl {
    fn Initialize(&self, stream: Ref<IStream>, _: u32) -> Result<()> {
        let st = stream.ok()?;
        let mut stat = STATSTG::default();
        unsafe {
            if st.Stat(&mut stat, STATFLAG_DEFAULT).is_err() {
                st.Stat(&mut stat, STATFLAG_NONAME)?;
            }
            let ext = if !stat.pwcsName.is_null() {
                let name = stat.pwcsName.to_string().unwrap_or_default();
                CoTaskMemFree(Some(stat.pwcsName.0.cast()));
                std::path::Path::new(&name)
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default()
                    .to_ascii_lowercase()
            } else {
                String::new()
            };
            if stat.cbSize == 0 || self.0.get().is_some() {
                return Err(E_INVALIDARG.into());
            }
            let bytes = glass_codec::thumbnail_input(stat.cbSize, 256 << 20, |pos, bytes| {
                st.Seek(pos as i64, STREAM_SEEK_SET, None)
                    .map_err(std::io::Error::other)?;
                let mut offset = 0;
                while offset < bytes.len() {
                    let mut got = 0;
                    st.Read(
                        bytes[offset..].as_mut_ptr().cast(),
                        (bytes.len() - offset) as u32,
                        Some(&mut got),
                    )
                    .ok()
                    .map_err(std::io::Error::other)?;
                    if got == 0 {
                        return Err(std::io::ErrorKind::UnexpectedEof.into());
                    }
                    offset += got as usize;
                }
                Ok(())
            })
            .map_err(|_| E_FAIL)?;
            self.0.set((bytes, ext)).map_err(|_| E_FAIL)?;
        }
        Ok(())
    }
}
impl IThumbnailProvider_Impl for Provider_Impl {
    fn GetThumbnail(&self, cx: u32, out: *mut HBITMAP, alpha: *mut WTS_ALPHATYPE) -> Result<()> {
        if out.is_null() || alpha.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            out.write(HBITMAP::default());
            alpha.write(WTSAT_UNKNOWN)
        }
        let (bytes, ext) = self.0.get().ok_or(E_FAIL)?;
        let (w, h, pixels) =
            std::panic::catch_unwind(|| glass_codec::thumbnail_named(bytes, cx, ext))
                .ok()
                .and_then(|r| r.ok())
                .ok_or(E_FAIL)?;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as _,
                biWidth: w as _,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let mut bits = ptr::null_mut();
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast(), pixels.len());
            out.write(bitmap);
            alpha.write(WTSAT_ARGB);
        }
        Ok(())
    }
}
#[implement(IClassFactory)]
struct Factory;
impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> Result<()> {
        if iid.is_null() || out.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { out.write(ptr::null_mut()) }
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let obj: IThumbnailProvider = Provider(OnceCell::new()).into();
        unsafe { obj.query(iid, out).ok() }
    }
    fn LockServer(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
}
/// # Safety
/// The COM loader supplies valid CLSID, IID and output pointers.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    id: *const GUID,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if id.is_null() || iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    unsafe {
        out.write(ptr::null_mut());
        if *id != ID {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let f: IClassFactory = Factory.into();
        f.query(iid, out)
    }
}
// Decoders can own process-lifetime worker threads. Keep the module mapped until the surrogate exits.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

#[test]
fn stream_to_dib() {
    unsafe {
        let mut raw = ptr::null_mut();
        DllGetClassObject(&ID, &IClassFactory::IID, &mut raw)
            .ok()
            .unwrap();
        let f = IClassFactory::from_raw(raw);
        let p: IThumbnailProvider = f.CreateInstance(None).unwrap();
        let init: IInitializeWithStream = p.cast().unwrap();
        let stream = SHCreateMemStream(Some(include_bytes!("../../assets/welcome.png"))).unwrap();
        init.Initialize(&stream, 0).unwrap();
        let mut h = HBITMAP::default();
        let mut a = WTSAT_UNKNOWN;
        p.GetThumbnail(128, &mut h, &mut a).unwrap();
        assert_eq!(a, WTSAT_ARGB);
        let mut bmp = BITMAP::default();
        assert_ne!(
            GetObjectW(
                h.into(),
                size_of::<BITMAP>() as _,
                Some((&raw mut bmp).cast())
            ),
            0
        );
        assert_eq!(bmp.bmWidth, 128);
        assert!(bmp.bmHeight > 60);
        assert!(DeleteObject(h.into()).as_bool());
    }
}
