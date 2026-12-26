//! The shared object entry of the native Tizen 3 host.
//!
//! `launchpad-loader` loads `libtfhost.so` with `dlopen` and calls its `main` symbol.

use std::ffi::{CStr, c_char, c_int};

/// The entry that Tizen calls.
///
/// # Safety
/// `argv` must be null or point to `argc` NUL-terminated strings that stay valid for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn main(argc: c_int, argv: *const *const c_char) -> c_int {
    // SAFETY: the caller gives the C `main` arguments as the safety contract requires.
    let (program, arguments) = unsafe { collect(argc, argv) };
    tizenforge_host::run_args(&program, &arguments)
}

unsafe fn collect(argc: c_int, argv: *const *const c_char) -> (Vec<u8>, Vec<Vec<u8>>) {
    if argv.is_null() || argc <= 0 {
        return (b"tfhost".to_vec(), Vec::new());
    }
    let mut entries = Vec::new();
    for index in 0..argc as usize {
        // SAFETY: the caller gives `argc` pointers in `argv`.
        let pointer = unsafe { *argv.add(index) };
        if pointer.is_null() {
            break;
        }
        // SAFETY: each entry is a NUL-terminated process argument.
        entries.push(unsafe { CStr::from_ptr(pointer) }.to_bytes().to_vec());
    }
    if entries.is_empty() {
        return (b"tfhost".to_vec(), Vec::new());
    }
    let program = entries.remove(0);
    (program, entries)
}
