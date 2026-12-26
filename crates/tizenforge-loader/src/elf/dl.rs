use super::load::load_library;
use super::module::{Module, all_modules, close_unused, module_at, modules};
use super::search::{Source, find_loaded, find_source};
use super::symbols::{Name, Symbol, Version};
use super::{error, shim};
use crate::api::{self, text};
use crate::ffi::{self, Ptr};
use crate::fs::cstring;
use crate::lock::{self, LoadGuard};
use alloc::format;
use alloc::string::String;
use core::ffi::{c_char, c_int};
use core::ptr;
use core::sync::atomic::Ordering;

const RTLD_NEXT: usize = usize::MAX;
const RTLD_DL_SYMENT: c_int = 1;
const RTLD_DL_LINKMAP: c_int = 2;
const RTLD_DI_LMID: c_int = 1;
const RTLD_DI_LINKMAP: c_int = 2;
const RTLD_DI_ORIGIN: c_int = 6;
const RTLD_DI_TLS_MODID: c_int = 9;
const RTLD_DI_TLS_DATA: c_int = 10;
const RTLD_DI_PHDR: c_int = 11;

static MAIN_HANDLE: u8 = 0;

enum Handle {
    Default,
    Next,
    // From dlopen without a name.
    Main,
    Ours(&'static Module),
    System(Ptr),
}

fn main_handle() -> Ptr {
    &MAIN_HANDLE as *const u8 as Ptr
}

impl Handle {
    fn new(handle: Ptr) -> Handle {
        if handle.is_null() {
            return Handle::Default;
        }
        if handle as usize == RTLD_NEXT {
            return Handle::Next;
        }
        if handle == main_handle() {
            return Handle::Main;
        }
        all_modules().find(|m| m.handle() == handle).map_or(Handle::System(handle), Handle::Ours)
    }
}

// A failed call inside a constructor must not leave its error after a dlopen that succeeds.
pub unsafe extern "C" fn open(path: *const c_char, flags: c_int) -> Ptr {
    let handle = open_library(path, flags);
    if !handle.is_null() {
        error::clear();
    }
    handle
}

unsafe fn open_library(path: *const c_char, flags: c_int) -> Ptr {
    if path.is_null() || *path == 0 {
        return main_handle();
    }
    let name = text(path);
    if find_loaded(name, modules()).is_none() {
        match find_source(name, flags) {
            Source::Glibc(handle) => {
                if handle.is_null() {
                    error::set(format!("dlopen {name} failed: {}", error::of_glibc()));
                }
                return handle;
            }
            Source::App(_) if flags & ffi::RTLD_NOLOAD != 0 => return ptr::null_mut(),
            Source::App(_) => {}
        }
    }
    match load_library(name, flags) {
        Ok(module) => module.handle(),
        Err(e) => {
            error::set(e);
            ptr::null_mut()
        }
    }
}

// Keeps the memory, because a thread, a signal handler or an atexit function can still use the library.
// The next dlopen loads it again at the same address, with new global variables.
pub unsafe extern "C" fn close(handle: Ptr) -> c_int {
    let _guard = LoadGuard::take();
    if let Handle::Ours(module) = Handle::new(handle) {
        if module.is_open() && module.opens.fetch_sub(1, Ordering::AcqRel) == 1 {
            lock::with_lists(close_unused);
        }
    }
    0
}

pub unsafe extern "C" fn error() -> *const c_char {
    error::take()
}

// RTLD_NEXT depends on the library of the caller, and only lr has its address.
#[unsafe(naked)]
pub unsafe extern "C" fn sym(handle: Ptr, symbol: *const c_char) -> Ptr {
    core::arch::naked_asm!("mov r2, #0", "mov r3, lr", "b {}", sym lookup)
}

#[unsafe(naked)]
pub unsafe extern "C" fn vsym(handle: Ptr, symbol: *const c_char, version: *const c_char) -> Ptr {
    core::arch::naked_asm!("mov r3, lr", "b {}", sym lookup)
}

unsafe extern "C" fn lookup(handle: Ptr, symbol: *const c_char, version: *const c_char, caller: usize) -> Ptr {
    let found = find(handle, symbol, version, caller);
    if found.is_null() {
        // A program often uses dlsym to test if a function exists.
        error::set_without_log(&format!("dlsym {} not found", text(symbol)));
    } else {
        error::clear();
    }
    found
}

unsafe fn find(handle: Ptr, symbol: *const c_char, version: *const c_char, caller: usize) -> Ptr {
    let name = Name::new(text(symbol));
    let wanted = if version.is_null() { Version::Default } else { Version::Exact(text(version)) };
    let system = |handle: Ptr| {
        let found = ffi::symbol(handle, symbol, version);
        if found.is_null() { found } else { shim::lookup(name.text).map_or(found, |shim| shim as Ptr) }
    };
    let handle = Handle::new(handle);
    let ours = match handle {
        Handle::Default => find_default(caller, &name, wanted),
        Handle::Main => find_global(&name, wanted),
        Handle::Next => find_next(caller, &name, wanted),
        Handle::Ours(module) => module.group().iter().find_map(|m| m.find(&name, wanted)),
        Handle::System(_) => None,
    };
    if let Some(symbol) = ours {
        return symbol.resolve() as Ptr;
    }
    match handle {
        Handle::Default | Handle::Main | Handle::Next => {
            let found = system(ffi::RTLD_DEFAULT);
            // An app that also runs without this loader looks for the functions of the loader here.
            if found.is_null() { api::lookup(name.text).map_or(found, |function| function as Ptr) } else { found }
        }
        Handle::Ours(module) => {
            let group = module.group();
            let handles = group.iter().flat_map(|m| m.system());
            handles.map(|&handle| system(handle as Ptr)).find(|found| !found.is_null()).unwrap_or(ptr::null_mut())
        }
        Handle::System(handle) => system(handle),
    }
}

fn find_global(name: &Name, version: Version) -> Option<Symbol> {
    modules().filter(|m| m.is_global()).find_map(|m| m.find(name, version))
}

// As ld.so: the global libraries, then the load that loaded the caller.
fn find_default(caller: usize, name: &Name, version: Version) -> Option<Symbol> {
    find_global(name, version).or_else(|| {
        let group = module_at(caller)?.links.get()?.root.group();
        group.iter().filter(|m| !m.is_closed()).find_map(|m| m.find(name, version))
    })
}

// As ld.so: the libraries after the caller, in the search order of the load that loaded the caller.
fn find_next(caller: usize, name: &Name, version: Version) -> Option<Symbol> {
    let caller = module_at(caller)?;
    let group = caller.links.get()?.root.group();
    let after = group.iter().skip_while(|m| **m != caller).skip(1);
    after.filter(|m| !m.is_closed()).find_map(|m| m.find(name, version))
}

#[repr(C)]
pub struct SymbolInfo {
    path: *const c_char,
    start: usize,
    symbol: *const c_char,
    address: usize,
}

pub unsafe extern "C" fn addr(address: usize, info: *mut SymbolInfo) -> c_int {
    addr1(address, info, ptr::null_mut(), 0)
}

pub unsafe extern "C" fn addr1(address: usize, info: *mut SymbolInfo, extra: *mut usize, flags: c_int) -> c_int {
    let Some(module) = module_at(address) else {
        return match flags {
            0 => ffi::dladdr(address as Ptr, info.cast()),
            _ => ffi::dladdr1(address as Ptr, info.cast(), extra.cast(), flags),
        };
    };
    let symbols = &module.symbols;
    let found = symbols.at(address);
    match flags {
        RTLD_DL_SYMENT => *extra = found.map_or(0, |i| symbols.entry_address(i)),
        RTLD_DL_LINKMAP => *extra = module.handle() as usize,
        _ => {}
    }
    let (symbol, address) =
        found.map(|i| symbols.entry(i)).map_or((0, 0), |entry| (symbols.name_address(&entry), module.base() + entry.value));
    *info = SymbolInfo { path: module.path.as_ptr(), start: module.start, symbol: symbol as *const c_char, address };
    1
}

pub unsafe extern "C" fn info(handle: Ptr, request: c_int, out: Ptr) -> c_int {
    let module = match Handle::new(handle) {
        Handle::Default | Handle::Next => {
            error::set(String::from("dlinfo: not a handle of dlopen"));
            return -1;
        }
        // The main library takes the place of the main program, and its link map is the first one.
        Handle::Main => all_modules().next(),
        Handle::Ours(module) => Some(module),
        Handle::System(_) => None,
    };
    let Some(module) = module else {
        let result = ffi::dlinfo(handle, request, out);
        if result < 0 {
            error::set(format!("dlinfo failed: {}", error::of_glibc()));
        }
        return result;
    };
    let value = match request {
        RTLD_DI_LMID => 0,
        RTLD_DI_LINKMAP => module.handle() as usize,
        RTLD_DI_TLS_MODID => module.tls_id(),
        RTLD_DI_TLS_DATA => module.tls.as_ref().map_or(0, |tls| tls.current() as usize),
        RTLD_DI_PHDR => module.segments.as_ptr() as usize,
        RTLD_DI_ORIGIN => {
            let folder = cstring(module.real_path.rsplit_once('/').map_or(".", |(folder, _)| folder));
            let bytes = folder.as_bytes_with_nul();
            ptr::copy_nonoverlapping(bytes.as_ptr(), out.cast(), bytes.len());
            return 0;
        }
        _ => {
            error::set(format!("dlinfo: request {request} is not supported for {}", module.file_name));
            return -1;
        }
    };
    *out.cast::<usize>() = value;
    if request == RTLD_DI_PHDR { module.segments.len() as c_int } else { 0 }
}
