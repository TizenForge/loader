use crate::ffi;
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicI32, Ordering};

const STDERR: i32 = 2;
// Above the files that a child gets by number from posix_spawn, so that the log does not go into one of them.
const LOWEST_FD: i32 = 512;

static FD: AtomicI32 = AtomicI32::new(STDERR);

#[macro_export]
macro_rules! log {
    ($($arg:tt)*) => { $crate::log::write(format_args!($($arg)*)) };
}

struct Line {
    buf: [u8; 512],
    len: usize,
}

impl Write for Line {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let n = s.len().min(self.buf.len() - 1 - self.len);
        self.buf[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

// Keeps the log of the previous run as <path>.1. The text of a Rust panic and of a glibc abort goes to stderr, so the log also gets stderr.
pub fn open(path: &str) {
    let name = crate::fs::cstring(path);
    let previous = crate::fs::cstring(&alloc::format!("{path}.1"));
    unsafe { ffi::rename(name.as_ptr(), previous.as_ptr()) };
    let fd = unsafe { ffi::open(name.as_ptr(), ffi::O_WRONLY | ffi::O_CREAT | ffi::O_TRUNC, 0o644) };
    if fd < 0 {
        return;
    }
    let high = unsafe { ffi::fcntl(fd, ffi::F_DUPFD, LOWEST_FD) };
    let log = if high < 0 { fd } else { high };
    unsafe {
        ffi::dup2(log, STDERR);
        if fd != log && fd != STDERR {
            ffi::close(fd);
        }
    }
    FD.store(log, Ordering::Relaxed);
}

pub fn write(args: fmt::Arguments) {
    let mut line = Line { buf: [0; 512], len: 0 };
    let ms = ffi::now_us() / 1000;
    let _ = write!(line, "{}.{:03} pid={} ", ms / 1000, ms % 1000, unsafe { ffi::getpid() });
    let _ = line.write_fmt(args);
    line.buf[line.len] = b'\n';
    unsafe { ffi::write(FD.load(Ordering::Relaxed), line.buf.as_ptr().cast(), line.len + 1) };
}
