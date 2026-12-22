use crate::ffi::{self, Ptr};
use crate::{api, fs};
use alloc::boxed::Box;
use alloc::ffi::CString;
use alloc::string::String;
use core::ffi::c_char;
use core::ptr;
use core::sync::atomic::{AtomicU32, Ordering};

// The state of dlerror in one thread.
#[derive(Default)]
struct Errors {
    pending: Option<CString>,
    returned: CString,
}

static KEY: AtomicU32 = AtomicU32::new(0);

pub fn init() {
    let mut key = 0;
    unsafe { ffi::pthread_key_create(&mut key, Some(free)) };
    KEY.store(key, Ordering::Relaxed);
}

unsafe extern "C" fn free(errors: Ptr) {
    drop(Box::from_raw(errors as *mut Errors));
}

fn current() -> &'static mut Errors {
    let key = KEY.load(Ordering::Relaxed);
    unsafe {
        let mut errors = ffi::pthread_getspecific(key) as *mut Errors;
        if errors.is_null() {
            errors = Box::into_raw(Box::default());
            ffi::pthread_setspecific(key, errors.cast());
        }
        &mut *errors
    }
}

pub fn set(message: String) {
    log!("elf: {message}");
    set_without_log(&message);
}

pub fn set_without_log(message: &str) {
    current().pending = Some(fs::cstring(message));
}

pub fn clear() {
    current().pending = None;
}

pub fn take() -> *const c_char {
    let errors = current();
    match errors.pending.take() {
        Some(message) => {
            errors.returned = message;
            errors.returned.as_ptr()
        }
        None => ptr::null(),
    }
}

pub fn of_glibc() -> String {
    let reason = unsafe { ffi::dlerror() };
    String::from(if reason.is_null() { "no reason" } else { unsafe { api::text(reason) } })
}
