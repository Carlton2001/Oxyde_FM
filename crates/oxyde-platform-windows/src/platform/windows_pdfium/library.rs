//! The entry points of `pdfium.dll`, loaded from the executable's folder at first use.
use std::ffi::{c_char, c_int, c_uint, c_ulong, c_void};
use std::sync::OnceLock;
use windows::core::{HSTRING, PCSTR};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

pub(super) type Handle = *mut c_void;

/// `FPDF_FILEACCESS`: PDFium reads the document through `get_block`.
#[repr(C)]
pub(super) struct FileAccess {
    pub length: c_ulong,
    pub get_block: unsafe extern "C" fn(*mut c_void, c_ulong, *mut u8, c_ulong) -> c_int,
    pub param: *mut c_void,
}

/// `FS_RECTF`, in PDF user space: y grows upwards.
#[repr(C)]
#[derive(Default)]
pub(super) struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// `FS_SIZEF`, in points.
#[repr(C)]
#[derive(Default)]
pub(super) struct Size {
    pub width: f32,
    pub height: f32,
}

/// `FPDF_ANNOT`: annotations that need no interaction are drawn too.
pub(super) const ANNOTATIONS: c_int = 0x01;
/// `FPDFBitmap_BGRA`, the layout the UI uploads.
pub(super) const BGRA: c_int = 4;
/// `FPDF_ERR_PASSWORD`.
pub(super) const PASSWORD_ERROR: c_ulong = 4;

/// A struct of entry points named after their C symbols, resolved together by `load`.
macro_rules! entry_points {
    ($($function:ident: fn($($argument:ty),*) $(-> $output:ty)?;)*) => {
        #[allow(non_snake_case)]
        pub(super) struct Pdfium {
            $(pub $function: unsafe extern "system" fn($($argument),*) $(-> $output)?,)*
        }

        impl Pdfium {
            /// SAFETY: `module` must stay loaded for the process's lifetime.
            #[allow(non_snake_case)]
            unsafe fn resolve(module: HMODULE) -> Result<Self, String> {
                $(
                    let address = unsafe {
                        GetProcAddress(module, PCSTR(concat!(stringify!($function), "\0").as_ptr()))
                    }
                    .ok_or(concat!("pdfium.dll lacks ", stringify!($function)))?;
                    // SAFETY: each signature is the one of PDFium's public headers.
                    let $function = unsafe {
                        std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            unsafe extern "system" fn($($argument),*) $(-> $output)?,
                        >(address)
                    };
                )*
                Ok(Self { $($function,)* })
            }
        }
    };
}

entry_points! {
    FPDF_InitLibrary: fn();
    FPDF_LoadCustomDocument: fn(*mut FileAccess, *const c_char) -> Handle;
    FPDF_GetLastError: fn() -> c_ulong;
    FPDF_CloseDocument: fn(Handle);
    FPDF_GetPageCount: fn(Handle) -> c_int;
    FPDF_GetPageSizeByIndexF: fn(Handle, c_int, *mut Size) -> c_int;
    FPDF_LoadPage: fn(Handle, c_int) -> Handle;
    FPDF_ClosePage: fn(Handle);
    FPDF_GetPageWidthF: fn(Handle) -> f32;
    FPDF_GetPageHeightF: fn(Handle) -> f32;
    FPDF_PageToDevice: fn(Handle, c_int, c_int, c_int, c_int, c_int, f64, f64, *mut c_int, *mut c_int) -> c_int;
    FPDF_RenderPageBitmap: fn(Handle, Handle, c_int, c_int, c_int, c_int, c_int, c_int);
    FPDFBitmap_CreateEx: fn(c_int, c_int, c_int, *mut c_void, c_int) -> Handle;
    FPDFBitmap_FillRect: fn(Handle, c_int, c_int, c_int, c_int, c_uint) -> c_int;
    FPDFBitmap_Destroy: fn(Handle);
    FPDFText_LoadPage: fn(Handle) -> Handle;
    FPDFText_ClosePage: fn(Handle);
    FPDFText_CountChars: fn(Handle) -> c_int;
    FPDFText_GetUnicode: fn(Handle, c_int) -> c_uint;
    FPDFText_IsGenerated: fn(Handle, c_int) -> c_int;
    FPDFText_GetLooseCharBox: fn(Handle, c_int, *mut Rect) -> c_int;
}

/// The library, initialized once; it stays loaded until the worker exits.
pub(super) fn pdfium() -> Result<&'static Pdfium, String> {
    static PDFIUM: OnceLock<Result<Pdfium, String>> = OnceLock::new();
    PDFIUM.get_or_init(load).as_ref().map_err(Clone::clone)
}

fn load() -> Result<Pdfium, String> {
    // Test binaries run from deeper under the target folder than the executables.
    #[cfg(test)]
    let path = super::super::built_binary::path("oxyde").with_file_name("pdfium.dll");
    #[cfg(not(test))]
    let path = std::env::current_exe()
        .map_err(|error| error.to_string())?
        .with_file_name("pdfium.dll");
    if !path.is_file() {
        return Err("pdfium.dll is missing next to the executable".into());
    }
    // Only this exact file, and its imports from System32: never the search path.
    let module = unsafe {
        LoadLibraryExW(
            &HSTRING::from(path.as_os_str()),
            None,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    }
    .map_err(|error| format!("Cannot load pdfium.dll: {error}"))?;
    // SAFETY: the module is never freed.
    let pdfium = unsafe { Pdfium::resolve(module)? };
    // SAFETY: once per process, before any other call.
    unsafe { (pdfium.FPDF_InitLibrary)() };
    Ok(pdfium)
}
