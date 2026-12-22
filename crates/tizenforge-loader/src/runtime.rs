// What a no_std crate needs in place of the std library.
use crate::ffi;
use core::alloc::{GlobalAlloc, Layout};

struct LibcAlloc;

unsafe impl GlobalAlloc for LibcAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ffi::malloc(layout.size())
    }

    unsafe fn dealloc(&self, ptr: *mut u8, _: Layout) {
        ffi::free(ptr)
    }

    unsafe fn realloc(&self, ptr: *mut u8, _: Layout, size: usize) -> *mut u8 {
        ffi::realloc(ptr, size)
    }
}

#[global_allocator]
static ALLOC: LibcAlloc = LibcAlloc;

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    match info.location() {
        Some(at) => log!("loader: panic at {}:{}", at.file(), at.line()),
        None => log!("loader: panic"),
    }
    unsafe { ffi::abort() }
}

// The prebuilt core library refers to this from its ARM unwind tables; panic=abort never unwinds.
#[no_mangle]
extern "C" fn rust_eh_personality() {}
