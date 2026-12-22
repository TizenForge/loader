// The loader functions for an app that loads more libraries itself, for example the host library of ATL.
// The app declares them as extern "C"; the loader binds them when it relocates the app.
// To load a library and find a symbol, the app uses dlopen and dlsym, which the loader shims.
use crate::elf;
use crate::exec::set_load_all;
use crate::fs::cstring;
use core::ffi::{CStr, c_char, c_int};
use core::sync::atomic::{AtomicUsize, Ordering};

/// The version of the `Host` struct that the loader gives to an app library.
pub const ABI: u32 = 1;
/// The version of the arguments of `tizenforge_start`. The TizenForge.Loader.dll of an installed app can start the
/// loader of another package, for example the loader of the ATL runtime. Thus it is independent of `ABI`.
pub const START: u32 = 1;

type GlibcLookup = unsafe extern "C" fn(*const c_char) -> usize;

static GLIBC_LOOKUP: AtomicUsize = AtomicUsize::new(0);

pub fn lookup(name: &str) -> Option<usize> {
    shims!(name,
        "tizenforge_add_search_dir" => tizenforge_add_search_dir,
        "tizenforge_set_glibc_lookup" => tizenforge_set_glibc_lookup,
        "tizenforge_set_load_all" => tizenforge_set_load_all,
    )
}

pub unsafe fn text<'a>(s: *const c_char) -> &'a str {
    if s.is_null() { "" } else { CStr::from_ptr(s).to_str().unwrap_or("") }
}

unsafe extern "C" fn tizenforge_add_search_dir(dir: *const c_char) {
    elf::add_search_dir(text(dir));
}

extern "C" fn tizenforge_set_glibc_lookup(lookup: Option<GlibcLookup>) {
    GLIBC_LOOKUP.store(lookup.map_or(0, |f| f as usize), Ordering::Relaxed);
}

// Makes the loader run every ELF program in-process, so a command and the programs that it starts keep the loader context.
extern "C" fn tizenforge_set_load_all(enable: c_int) {
    set_load_all(enable != 0);
}

// The function that the app provides, or puts in the place of one of glibc or of the loader.
pub fn app_shim(name: &str) -> Option<usize> {
    let lookup = match GLIBC_LOOKUP.load(Ordering::Relaxed) {
        0 => return None,
        address => unsafe { core::mem::transmute::<usize, GlibcLookup>(address) },
    };
    Some(unsafe { lookup(cstring(name).as_ptr()) }).filter(|&address| address != 0)
}
