// TizenForge.Loader copies the segments of this object into memory and calls tizenforge_start, which relocates
// the loader itself. The std library that it loads reaches the same loader through the dlopen and dlsym shims.
#![no_std]

extern crate alloc;

// A match from the name of a function to the address of its replacement.
macro_rules! shims {
    ($name:expr, $($symbol:literal => $function:path),+ $(,)?) => {
        match $name {
            $($symbol => Some($function as *const () as usize),)+
            _ => None,
        }
    };
}

#[macro_use]
mod log;
mod api;
mod elf;
mod exec;
mod ffi;
mod fs;
mod lock;
mod memory;
mod relocate;
mod runtime;
mod usb_log;

use alloc::format;
use alloc::string::String;
use core::ffi::{c_char, c_int};
use ffi::Argv;

#[repr(C)]
struct Host {
    abi: u32,
    argc: c_int,
    argv: Argv,
    data_dir: *const c_char,
    app_dir: *const c_char,
    package: *const c_char,
}

type EntryFn = unsafe extern "C" fn(*const Host) -> c_int;

#[no_mangle]
pub unsafe extern "C" fn tizenforge_start(
    abi: u32,
    base: usize,
    dlsym: relocate::Dlsym,
    argc: c_int,
    argv: Argv,
    root: *const c_char,
    data_dir: *const c_char,
    library: *const c_char,
) -> c_int {
    if relocate::relocate_self(base, dlsym) != 0 {
        return -1;
    }
    // Only a failed relocation gives a negative code to TizenForge.Loader. The exit status of a process has 8 bits.
    start(abi, base, argc, argv, api::text(root), api::text(data_dir), api::text(library)) & 0xff
}

#[inline(never)]
fn start(abi: u32, base: usize, argc: c_int, argv: Argv, root: &str, data_dir: &str, library: &str) -> c_int {
    log::open(&fs::join(data_dir, "host.log"));
    log!("host: start package={} library={library} loader at 0x{base:x}", fs::file_name(root));
    usb_log::follow(data_dir, fs::file_name(root));
    if abi != api::START {
        log!("host: TizenForge.Loader has interface {abi}, the loader has {}", api::START);
        return 1;
    }
    match run(argc, argv, root, data_dir, library) {
        Ok(code) => {
            log!("host: the app returned {code}");
            code
        }
        Err(e) => {
            log!("host: {e}");
            1
        }
    }
}

fn run(argc: c_int, argv: Argv, root: &str, data_dir: &str, library: &str) -> Result<c_int, String> {
    elf::init();
    let app_dir = fs::join(root, "res/app");
    exec::add_app_dir(root);
    exec::add_app_dir(data_dir);
    // The programs of other parts of the app, such as the native apps of the launcher in data/apps, are in the other
    // folders of the data folder.
    if let Some(data) =
        data_dir.trim_end_matches('/').rsplit_once('/').map(|(parent, _)| parent).filter(|parent| fs::file_name(parent) == "data")
    {
        exec::add_app_dir(data);
    }
    elf::add_search_dir(&app_dir);
    elf::set_arguments(argc as usize, argv);
    let module = elf::load_library(&fs::join(&app_dir, library), ffi::RTLD_GLOBAL)?;
    let entry = module.symbol("tizenforge_app_main").ok_or_else(|| format!("{library}: no tizenforge_app_main"))?;
    let [data_dir, app_dir, package] = [data_dir, &app_dir, fs::file_name(root)].map(fs::cstring);
    let host = Host { abi: api::ABI, argc, argv, data_dir: data_dir.as_ptr(), app_dir: app_dir.as_ptr(), package: package.as_ptr() };
    let entry: EntryFn = unsafe { core::mem::transmute(entry) };
    Ok(unsafe { entry(&host) })
}
