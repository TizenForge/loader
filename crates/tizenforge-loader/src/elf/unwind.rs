use super::module::{all_modules, module_at};
use crate::ffi::{self, DlPhdrInfo, PhdrCallback, Ptr};
use core::ffi::c_int;
use core::mem::size_of;
use core::ptr;

#[repr(C)]
pub struct FoundObject {
    flags: u64,
    map_start: usize,
    map_end: usize,
    link_map: Ptr,
    exidx: usize,
    exidx_count: c_int,
    pad: u32,
    reserved: [u64; 7],
}

pub unsafe extern "C" fn find_object(pc: usize, out: *mut FoundObject) -> c_int {
    let Some(module) = module_at(pc) else {
        return -1;
    };
    let (exidx, count) = module.exidx.unwrap_or((0, 0));
    *out = FoundObject {
        flags: 0,
        map_start: module.start,
        map_end: module.end,
        link_map: module.handle(),
        exidx,
        exidx_count: count as c_int,
        pad: 0,
        reserved: [0; 7],
    };
    0
}

// The libgcc unwinder asks for the ARM exception index of a code address, and glibc does not know the modules of this loader.
pub unsafe extern "C" fn find_exidx(pc: usize, count: *mut c_int) -> usize {
    match module_at(pc).and_then(|module| module.exidx) {
        Some((exidx, entries)) => {
            *count = entries as c_int;
            exidx
        }
        // A callback of the app can throw through a function of glibc, for example qsort.
        None => ffi::__gnu_Unwind_Find_exidx(pc, count),
    }
}

pub unsafe extern "C" fn iterate_phdr(callback: PhdrCallback, data: Ptr) -> c_int {
    for module in all_modules() {
        let mut info = DlPhdrInfo {
            addr: module.base(),
            name: module.path.as_ptr(),
            phdr: module.segments.as_ptr().cast(),
            phnum: module.segments.len() as u16,
            adds: 0,
            subs: 0,
            tls_modid: 0,
            tls_data: ptr::null_mut(),
        };
        let result = callback(&mut info, size_of::<DlPhdrInfo>(), data);
        if result != 0 {
            return result;
        }
    }
    ffi::dl_iterate_phdr(callback, data)
}
