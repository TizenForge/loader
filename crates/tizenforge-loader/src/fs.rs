use crate::ffi::{self, Ptr};
use alloc::ffi::CString;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::{CStr, c_int, c_long};

pub fn cstring(path: &str) -> CString {
    CString::new(path).unwrap_or_default()
}

pub struct File {
    fd: c_int,
    path: String,
}

impl File {
    pub fn open(path: &str) -> Result<File, String> {
        let fd = unsafe { ffi::open(cstring(path).as_ptr(), ffi::O_RDONLY | ffi::O_CLOEXEC) };
        if fd < 0 {
            return Err(format!("cannot open {path}"));
        }
        Ok(File { fd, path: String::from(path) })
    }

    pub fn read(&self, offset: usize, len: usize) -> Result<Vec<u8>, String> {
        let mut data = alloc::vec![0u8; len];
        self.read_at(offset, data.as_mut_ptr() as usize, len)?;
        Ok(data)
    }

    pub fn read_at(&self, offset: usize, address: usize, len: usize) -> Result<(), String> {
        let mut done = 0;
        while done < len {
            let n = unsafe { ffi::pread(self.fd, (address + done) as Ptr, len - done, (offset + done) as c_long) };
            if n <= 0 {
                return Err(format!("cannot read {} at {}", self.path, offset + done));
            }
            done += n as usize;
        }
        Ok(())
    }

    pub fn size(&self) -> Result<usize, String> {
        let end = unsafe { ffi::lseek(self.fd, 0, ffi::SEEK_END) };
        if end < 0 {
            return Err(format!("cannot size {}", self.path));
        }
        Ok(end as usize)
    }

    // The mapping is private and writable, so a relocation changes only the copy of this process.
    pub fn map_at(&self, offset: usize, address: usize, len: usize) -> Result<(), String> {
        let prot = ffi::PROT_READ | ffi::PROT_WRITE;
        let flags = ffi::MAP_PRIVATE | ffi::MAP_FIXED;
        let map = unsafe { ffi::mmap(address as Ptr, len, prot, flags, self.fd, offset as c_long) };
        // The caller reserved the pages, so a file that the TV does not map can be read into them.
        if map == ffi::MAP_FAILED {
            return self.read_at(offset, address, len.min(self.size()?.saturating_sub(offset)));
        }
        Ok(())
    }
}

impl Drop for File {
    fn drop(&mut self) {
        unsafe { ffi::close(self.fd) };
    }
}

pub fn exists(path: &str) -> bool {
    unsafe { ffi::access(cstring(path).as_ptr(), 0) == 0 }
}

pub fn real_path(path: &str) -> Option<String> {
    unsafe {
        let real = ffi::realpath(cstring(path).as_ptr(), core::ptr::null_mut());
        if real.is_null() {
            return None;
        }
        let text = CStr::from_ptr(real).to_str().ok().map(String::from);
        ffi::free(real.cast());
        text
    }
}

pub fn is_inside(path: &str, dir: &str) -> bool {
    path.strip_prefix(dir).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

pub fn join(dir: &str, path: &str) -> String {
    if path.starts_with('/') || dir.is_empty() {
        return String::from(path);
    }
    format!("{}/{}", dir.trim_end_matches('/'), path)
}

pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
