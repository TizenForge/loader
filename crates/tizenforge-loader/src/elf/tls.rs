use super::format::ProgramHeader;
use crate::ffi::{self, Ptr};
use core::mem::size_of;
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};

// The TLS module id of a library of this loader is the address of its TlsImage. The ids of glibc are small numbers.
const MAX_GLIBC_ID: usize = 0xffff;

// The ELF ABI gives the main program the module id 1.
const MAIN_MODULE: usize = 1;

// PTHREAD_DESTRUCTOR_ITERATIONS of glibc.
const DESTRUCTOR_ROUNDS: usize = 4;

#[repr(C)]
pub struct TlsIndex {
    pub module: usize,
    pub offset: usize,
}

// It is directly before the variables of a thread.
#[repr(C)]
struct BlockHeader {
    memory: Ptr,
    key: u32,
    rounds: usize,
}

// The TLS image of the program that the loader started, or null.
static PROGRAM_TLS: AtomicPtr<TlsImage> = AtomicPtr::new(ptr::null_mut());

pub fn set_program_tls(image: Option<&TlsImage>) {
    let pointer = image.map_or(ptr::null_mut(), |image| image as *const TlsImage as *mut TlsImage);
    PROGRAM_TLS.store(pointer, Ordering::Release);
}

// Each thread gets its copy of the variables at the first access.
pub struct TlsImage {
    init: usize,
    filesz: usize,
    memsz: usize,
    align: usize,
    key: u32,
}

impl TlsImage {
    pub fn new(segment: &ProgramHeader, base: usize) -> Result<TlsImage, &'static str> {
        let mut key = 0;
        if unsafe { ffi::pthread_key_create(&mut key, Some(free_block)) } != 0 {
            return Err("pthread_key_create failed");
        }
        let &ProgramHeader { vaddr, filesz, memsz, align, .. } = segment;
        Ok(TlsImage { init: base + vaddr, filesz, memsz, align, key })
    }

    pub fn id(&self) -> usize {
        self as *const TlsImage as usize
    }

    // Null if the current thread did not use the variables.
    pub fn current(&self) -> Ptr {
        unsafe { ffi::pthread_getspecific(self.key) }
    }

    pub fn release(&self) {
        unsafe {
            let block = self.current();
            if !block.is_null() {
                ffi::free((*header(block)).memory.cast());
            }
            ffi::pthread_key_delete(self.key);
        }
    }

    pub unsafe fn at(&self, offset: usize) -> Ptr {
        let mut block = self.current();
        if block.is_null() {
            block = self.make_block();
        }
        block.byte_add(offset)
    }

    unsafe fn make_block(&self) -> Ptr {
        let mut memory: Ptr = ptr::null_mut();
        let start = self.align.max(size_of::<BlockHeader>().next_power_of_two());
        if ffi::posix_memalign(&mut memory, start, start + self.memsz) != 0 {
            ffi::abort();
        }
        let block = memory.byte_add(start);
        header(block).write(BlockHeader { memory, key: self.key, rounds: DESTRUCTOR_ROUNDS });
        ptr::copy_nonoverlapping(self.init as *const u8, block.cast(), self.filesz);
        ffi::memset(block.byte_add(self.filesz), 0, self.memsz - self.filesz);
        ffi::pthread_setspecific(self.key, block);
        block
    }
}

unsafe fn header(block: Ptr) -> *mut BlockHeader {
    block.cast::<BlockHeader>().sub(1)
}

// The destructors of the other keys can still read the variables, so the block stays until the last round.
unsafe extern "C" fn free_block(block: Ptr) {
    let BlockHeader { memory, key, rounds } = &mut *header(block);
    *rounds -= 1;
    if *rounds == 0 {
        ffi::free(memory.cast());
    } else {
        ffi::pthread_setspecific(*key, block);
    }
}

pub unsafe extern "C" fn tls_get_addr(index: *const TlsIndex) -> Ptr {
    let TlsIndex { module, offset } = *index;
    if module == MAIN_MODULE {
        let image = PROGRAM_TLS.load(Ordering::Acquire);
        if !image.is_null() {
            return (*image).at(offset);
        }
    }
    if module <= MAX_GLIBC_ID {
        return ffi::__tls_get_addr(index.cast());
    }
    (*(module as *const TlsImage)).at(offset)
}
