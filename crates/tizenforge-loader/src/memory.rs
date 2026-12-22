use core::ffi::{CStr, c_char};
use core::mem::size_of;

pub const PAGE: usize = 4096;

// A type for which all bit patterns are valid.
pub unsafe trait Plain: Copy {}

unsafe impl Plain for u16 {}
unsafe impl Plain for u32 {}
unsafe impl Plain for usize {}

pub unsafe fn read<T: Plain>(address: usize) -> T {
    (address as *const T).read_unaligned()
}

pub unsafe fn write(address: usize, value: usize) {
    (address as *mut usize).write_unaligned(value)
}

pub unsafe fn add(address: usize, value: usize) {
    write(address, read::<usize>(address).wrapping_add(value))
}

pub fn decode<T: Plain>(bytes: &[u8]) -> T {
    assert!(bytes.len() >= size_of::<T>());
    unsafe { read(bytes.as_ptr() as usize) }
}

pub unsafe fn text<'a>(address: usize) -> &'a str {
    CStr::from_ptr(address as *const c_char).to_str().unwrap_or("")
}

pub unsafe fn is_text(address: usize, text: &str) -> bool {
    let bytes = address as *const u8;
    text.bytes().enumerate().all(|(i, c)| *bytes.add(i) == c) && *bytes.add(text.len()) == 0
}

pub fn page_down(address: usize) -> usize {
    address & !(PAGE - 1)
}

pub fn page_up(address: usize) -> usize {
    page_down(address + PAGE - 1)
}
