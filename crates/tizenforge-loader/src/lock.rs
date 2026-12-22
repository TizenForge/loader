use crate::ffi::{self, Ptr};
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::ptr::null_mut;

// A list that its users protect with one of the locks.
pub struct Registry<T>(UnsafeCell<Vec<T>>);

unsafe impl<T> Sync for Registry<T> {}

impl<T> Registry<T> {
    pub const fn new() -> Registry<T> {
        Registry(UnsafeCell::new(Vec::new()))
    }

    #[allow(clippy::mut_from_ref)]
    pub unsafe fn get(&self) -> &mut Vec<T> {
        &mut *self.0.get()
    }
}

// A recursive mutex. pthread_mutex_t of glibc has 24 bytes.
struct Lock(UnsafeCell<[u64; 8]>);

unsafe impl Sync for Lock {}

impl Lock {
    const fn new() -> Lock {
        Lock(UnsafeCell::new([0; 8]))
    }

    fn address(&self) -> Ptr {
        self.0.get().cast()
    }
}

static LOAD: Lock = Lock::new();
// Protects the changes of the shared lists. No code of a library runs under it, so a fork can wait for it.
static LISTS: Lock = Lock::new();

pub fn init() {
    unsafe {
        reset();
        // pthread_atfork is not in libc.so.6, but this function of its implementation is.
        ffi::__register_atfork(lock_lists, unlock_lists, reset, null_mut());
    }
}

// The thread id of the owner differs in a fork child, so the child makes a new lock and does not unlock the old one.
unsafe extern "C" fn reset() {
    let mut attributes = [0u64; 2];
    let attributes: Ptr = attributes.as_mut_ptr().cast();
    ffi::pthread_mutexattr_init(attributes);
    ffi::pthread_mutexattr_settype(attributes, ffi::PTHREAD_MUTEX_RECURSIVE);
    for lock in [&LOAD, &LISTS] {
        ffi::pthread_mutex_init(lock.address(), attributes);
    }
}

// A fork does not wait for the dlopen of another thread, because a constructor can wait for the thread that forks.
unsafe extern "C" fn lock_lists() {
    ffi::pthread_mutex_lock(LISTS.address());
}

unsafe extern "C" fn unlock_lists() {
    ffi::pthread_mutex_unlock(LISTS.address());
}

pub fn with_lists<T>(work: impl FnOnce() -> T) -> T {
    unsafe {
        lock_lists();
        let result = work();
        unlock_lists();
        result
    }
}

pub struct LoadGuard;

impl LoadGuard {
    pub fn take() -> LoadGuard {
        unsafe { ffi::pthread_mutex_lock(LOAD.address()) };
        LoadGuard
    }
}

impl Drop for LoadGuard {
    fn drop(&mut self) {
        unsafe { ffi::pthread_mutex_unlock(LOAD.address()) };
    }
}
