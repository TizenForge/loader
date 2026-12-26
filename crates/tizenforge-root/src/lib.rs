//! Privilege escalation library for TizenForge apps.
//!
//! For an app with a non-owner privilege context, `TizenForge.Loader.dll` loads this library instead of the app library.
//! The coordinator writes a switch specification in the app data folder and sends the switch command to the
//! persistent TizenForge root service. The service starts this library again in switch mode with the requested
//! identity. The switch starts the same library through the .NET host with the requested identity, reports the
//! confirmed identity, and stops. The new app process sees the marker, verifies its identity and loads the app
//! library directly. The app library never loads in the owner process. The owner process waits for the switched
//! process and ends when it ends. A watchdog in the switched process ends it when the owner process ends, after
//! it asked the app to end with SIGTERM. When the root service is not active, the owner process exits with an
//! error. The library does not start the root service.

mod app_host;
mod context;
mod coordinator;
mod dotnet;
pub mod host;
pub mod service;
mod spec;
mod switch;

use std::ffi::c_int;

pub use host::{ABI, Host};

/// The entry of the escalation library.
///
/// # Safety
/// `host` must point to a valid [`Host`] whose pointers stay valid until the call returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tizenforge_app_main(host: *const Host) -> c_int {
    if host.is_null() {
        eprintln!("tizenforge root received no host");
        return 1;
    }
    // SAFETY: the host loader passes a valid pointer for the lifetime of the call.
    let host = unsafe { &*host };
    if host.abi != ABI {
        eprintln!("the loader has interface {}, the crate has {ABI}", host.abi);
        return 1;
    }
    let arguments = unsafe { host::argument_bytes(host) };
    if arguments.first().map(Vec::as_slice) == Some(b"--tizenforge-switch".as_slice()) {
        if arguments.len() != 2 {
            eprintln!("usage: libtfroot.so --tizenforge-switch SPEC");
            return 2;
        }
        let Ok(spec_path) = String::from_utf8(arguments[1].clone()) else {
            eprintln!("tizenforge switch: the specification path is not UTF-8");
            return 2;
        };
        return match switch::run(&spec_path) {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("tizenforge switch: {error}");
                1
            }
        };
    }
    let data_dir = match unsafe { host::path(host.data_dir, "data directory") } {
        Ok(path) => path,
        Err(error) => {
            eprintln!("tizenforge root: {error}");
            return 1;
        }
    };
    let app_dir = match unsafe { host::path(host.app_dir, "app directory") } {
        Ok(path) => path,
        Err(error) => {
            eprintln!("tizenforge root: {error}");
            return 1;
        }
    };
    let package = match unsafe { host::text(host.package, "package name") } {
        Ok(package) => package,
        Err(error) => {
            eprintln!("tizenforge root: {error}");
            return 1;
        }
    };
    match coordinator::run(&data_dir, &app_dir, &package, &arguments) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("tizenforge root: {error}");
            1
        }
    }
}
