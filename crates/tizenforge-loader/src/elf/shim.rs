use super::{dl, tls, unwind};
use crate::ffi::{self, Ptr};
use crate::fs::cstring;
use crate::{api, exec};
use core::ffi::CStr;
use core::ptr;

// The functions that the loader puts in the place of those of glibc.
pub fn lookup(name: &str) -> Option<usize> {
    let shim = shims!(name,
        "dlopen" => dl::open,
        "dlsym" => dl::sym,
        "dlvsym" => dl::vsym,
        "dlclose" => dl::close,
        "dlerror" => dl::error,
        "dladdr" => dl::addr,
        "dladdr1" => dl::addr1,
        "dlinfo" => dl::info,
        "dl_iterate_phdr" => unwind::iterate_phdr,
        "_dl_find_object" => unwind::find_object,
        "__gnu_Unwind_Find_exidx" => unwind::find_exidx,
        "__tls_get_addr" => tls::tls_get_addr,
    );
    shim.or_else(|| api::lookup(name)).or_else(|| exec::lookup(name))
}

// Searches the TV libraries that a library needs, and then all libraries of the process.
pub fn resolve(needed: &[usize], name: &str, version: Option<&str>) -> Option<usize> {
    let name_c = cstring(name);
    let exact = || {
        let mut handles = needed.iter().map(|&handle| handle as Ptr).chain([ffi::RTLD_DEFAULT]);
        handles.find_map(|handle| find(handle, &name_c, version))
    };
    // A library for a newer glibc than the one of the TV must load, for example one from nixpkgs.
    let older_glibc = || version?.starts_with("GLIBC_").then(|| find(ffi::RTLD_DEFAULT, &name_c, None))?;
    replacement(name).or_else(exact).or_else(older_glibc)
}

// The app comes first, so that it can also wrap a function of the loader.
fn replacement(name: &str) -> Option<usize> {
    api::app_shim(name).or_else(|| lookup(name))
}

fn find(handle: Ptr, name: &CStr, version: Option<&str>) -> Option<usize> {
    let version = version.map(cstring);
    non_null(unsafe { ffi::symbol(handle, name.as_ptr(), version.as_ref().map_or(ptr::null(), |v| v.as_ptr())) })
}

fn non_null(address: Ptr) -> Option<usize> {
    (!address.is_null()).then_some(address as usize)
}
