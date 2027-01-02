//! Poppler's glib library (`libpoppler-glib.so.8`), loaded the first time a PDF is previewed rather than linked, so a
//! system without it starts Cera as any other and the preview alone says what is missing (ARCHITECTURE.md, "Linux",
//! "Only the desktop's base is linked"). The six functions `preview_pdf` uses, looked up by name; a document and a page
//! are GObjects, held as `glib::Object`s, so their references are counted as any other's. The library is never
//! unloaded.

use std::ffi::{CStr, c_char, c_double, c_int, c_void};
use std::sync::OnceLock;

use gtk::glib::prelude::ObjectType as _;
use gtk::glib::translate::{FromGlibPtrFull, ToGlibPtr};
use gtk::{cairo, glib};

/// The library's name as the loader finds it: its soname since Poppler 0.x's glib wrapper, still 8 in 26.x.
pub const LIBRARY: &str = "libpoppler-glib.so.8";

/// `POPPLER_ERROR_ENCRYPTED` in Poppler's `PopplerError`.
const ERROR_ENCRYPTED: c_int = 1;

type Pointer = *mut c_void;

/// `poppler_document_new_from_bytes` (Poppler 0.82): a new document, or NULL and the error.
type NewFromBytes = unsafe extern "C" fn(*mut glib::ffi::GBytes, *const c_char, *mut *mut glib::ffi::GError) -> Pointer;
/// `poppler_document_get_n_pages`.
type NPages = unsafe extern "C" fn(Pointer) -> c_int;
/// `poppler_document_get_page`: a new reference, or NULL.
type GetPage = unsafe extern "C" fn(Pointer, c_int) -> Pointer;
/// `poppler_page_get_size`, in points.
type GetSize = unsafe extern "C" fn(Pointer, *mut c_double, *mut c_double);
/// `poppler_page_render`, onto the context at its transformation.
type Render = unsafe extern "C" fn(Pointer, *mut cairo::ffi::cairo_t);
/// `poppler_error_quark`, the domain of the errors it gives.
type ErrorQuark = unsafe extern "C" fn() -> glib::ffi::GQuark;

/// What Cera calls of the library (poppler.h, poppler-document.h, poppler-page.h), as found in it.
struct Functions {
    new_from_bytes: NewFromBytes,
    n_pages: NPages,
    page: GetPage,
    size: GetSize,
    render: Render,
    error_quark: ErrorQuark,
}

/// The library `name` loaded and its functions found, or why not (the loader's own words).
fn load(name: &str) -> Result<Functions, String> {
    let wanted = std::ffi::CString::new(name).map_err(|error| error.to_string())?;
    // SAFETY: dlopen and dlsym are given NUL-terminated names; each symbol found is a function of the signature
    // Poppler's headers declare for that name, which `Functions` copies.
    unsafe {
        let library = libc::dlopen(wanted.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
        if library.is_null() {
            return Err(loader_error());
        }
        let find = |symbol: &CStr| -> Result<*mut c_void, String> {
            let found = libc::dlsym(library, symbol.as_ptr());
            if found.is_null() { Err(format!("{name} has no {}", symbol.to_string_lossy())) } else { Ok(found) }
        };
        Ok(Functions {
            new_from_bytes: std::mem::transmute::<*mut c_void, NewFromBytes>(find(c"poppler_document_new_from_bytes")?),
            n_pages: std::mem::transmute::<*mut c_void, NPages>(find(c"poppler_document_get_n_pages")?),
            page: std::mem::transmute::<*mut c_void, GetPage>(find(c"poppler_document_get_page")?),
            size: std::mem::transmute::<*mut c_void, GetSize>(find(c"poppler_page_get_size")?),
            render: std::mem::transmute::<*mut c_void, Render>(find(c"poppler_page_render")?),
            error_quark: std::mem::transmute::<*mut c_void, ErrorQuark>(find(c"poppler_error_quark")?),
        })
    }
}

/// The loader's last error, as `dlerror` says it.
unsafe fn loader_error() -> String {
    // SAFETY: dlerror returns NULL or a NUL-terminated string valid until the next dl call on this thread.
    let text = unsafe { libc::dlerror() };
    if text.is_null() { String::from("not found") } else { unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned() }
}

/// The library's functions, loaded once; none where this system lacks it (said once in the log).
fn functions() -> Option<&'static Functions> {
    static LOADED: OnceLock<Option<Functions>> = OnceLock::new();
    LOADED
        .get_or_init(|| match load(LIBRARY) {
            Ok(functions) => Some(functions),
            Err(why) => {
                tracing::warn!(library = LIBRARY, %why, "no PDF library: the attachment preview shows no PDF");
                None
            }
        })
        .as_ref()
}

/// Why a PDF has no document.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// This system has no Poppler.
    NoLibrary,
    /// The PDF is locked with a password.
    Locked,
    /// It could not be read: damaged, or no PDF.
    Unreadable,
}

/// A PDF read by Poppler.
pub struct Document {
    object: glib::Object,
    functions: &'static Functions,
}

/// One page of a [`Document`], which holds its document.
#[derive(Clone)]
pub struct Page {
    object: glib::Object,
    functions: &'static Functions,
}

impl Document {
    /// The PDF in `data`, read from a copy Poppler holds.
    pub fn from_bytes(data: &[u8]) -> Result<Self, Refused> {
        let functions = functions().ok_or(Refused::NoLibrary)?;
        let bytes = glib::Bytes::from(data);
        let mut error: *mut glib::ffi::GError = std::ptr::null_mut();
        // SAFETY: the bytes live across the call and Poppler takes its own reference; no password; `error` is NULL
        // or set by Poppler to an error this code owns and frees (below).
        let document = unsafe { (functions.new_from_bytes)(bytes.to_glib_none().0, std::ptr::null(), &mut error) };
        if document.is_null() {
            if error.is_null() {
                return Err(Refused::Unreadable);
            }
            // SAFETY: `error` is a GError Poppler gave, owned here and freed as it drops.
            let (domain, code) = unsafe { ((*error).domain, (*error).code) };
            drop(unsafe { glib::Error::from_glib_full(error) });
            // SAFETY: a function of no arguments.
            let locked = domain == unsafe { (functions.error_quark)() } && code == ERROR_ENCRYPTED;
            return Err(if locked { Refused::Locked } else { Refused::Unreadable });
        }
        // SAFETY: a new PopplerDocument, a GObject whose one reference the call gave.
        let object = unsafe { glib::Object::from_glib_full(document.cast::<glib::gobject_ffi::GObject>()) };
        Ok(Self { object, functions })
    }

    /// How many pages it has.
    pub fn n_pages(&self) -> i32 {
        // SAFETY: a PopplerDocument while `self` holds it.
        unsafe { (self.functions.n_pages)(self.object.as_ptr().cast()) }
    }

    /// Its page `index`, from 0, if there is one.
    pub fn page(&self, index: i32) -> Option<Page> {
        // SAFETY: a PopplerDocument while `self` holds it; the page is a new reference or NULL.
        let page = unsafe { (self.functions.page)(self.object.as_ptr().cast(), index) };
        if page.is_null() {
            return None;
        }
        // SAFETY: a new PopplerPage, a GObject whose one reference the call gave (it holds its document).
        let object = unsafe { glib::Object::from_glib_full(page.cast::<glib::gobject_ffi::GObject>()) };
        Some(Page { object, functions: self.functions })
    }
}

impl Page {
    /// Its width and height in points.
    pub fn size(&self) -> (f64, f64) {
        let (mut width, mut height) = (0.0, 0.0);
        // SAFETY: a PopplerPage while `self` holds it, and two doubles to write.
        unsafe { (self.functions.size)(self.object.as_ptr().cast(), &mut width, &mut height) };
        (width, height)
    }

    /// The page drawn onto `cr` at its transformation, one point a unit.
    pub fn render(&self, cr: &cairo::Context) {
        // SAFETY: a PopplerPage while `self` holds it, and a cairo context `cr` holds across the call.
        unsafe { (self.functions.render)(self.object.as_ptr().cast(), cr.to_raw_none()) };
    }
}

#[cfg(test)]
mod tests {
    /// A library that is not there is a word, not a crash.
    #[test]
    fn a_library_not_there_is_refused_in_words() {
        let Err(why) = super::load("libcera-no-such-library.so.0") else { panic!("loaded a library that is not there") };
        assert!(why.contains("libcera-no-such-library.so.0"), "{why}");
    }
}
