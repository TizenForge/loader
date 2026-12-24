use core::ffi::{CStr, c_char, c_int, c_long, c_ulong, c_void};

pub type Ptr = *mut c_void;
pub type Argv = *const *const c_char;

#[repr(C)]
pub struct Timespec {
    pub sec: i32,
    pub nsec: i32,
}

#[repr(C)]
pub struct DlPhdrInfo {
    pub addr: usize,
    pub name: *const c_char,
    pub phdr: *const u8,
    pub phnum: u16,
    pub adds: u64,
    pub subs: u64,
    pub tls_modid: usize,
    pub tls_data: Ptr,
}

// struct sigaction of glibc.
#[repr(C)]
pub struct SignalAction {
    pub handler: usize,
    pub mask: [usize; 32],
    pub flags: c_int,
    pub restorer: usize,
}

impl SignalAction {
    pub const DEFAULT: SignalAction = SignalAction { handler: 0, mask: [0; 32], flags: 0, restorer: 0 };
}

pub type PhdrCallback = unsafe extern "C" fn(*mut DlPhdrInfo, usize, Ptr) -> c_int;

pub const O_RDONLY: c_int = 0;
pub const O_WRONLY: c_int = 0o1;
pub const O_CREAT: c_int = 0o100;
pub const O_TRUNC: c_int = 0o1000;
pub const O_APPEND: c_int = 0o2000;
pub const O_CLOEXEC: c_int = 0o2000000;
pub const SEEK_END: c_int = 2;
pub const PROT_READ: c_int = 1;
pub const PROT_WRITE: c_int = 2;
pub const PROT_EXEC: c_int = 4;
pub const MAP_PRIVATE: c_int = 0x02;
pub const MAP_FIXED: c_int = 0x10;
pub const MAP_ANONYMOUS: c_int = 0x20;
pub const MAP_FAILED: Ptr = !0 as Ptr;
pub const F_DUPFD: c_int = 0;
pub const F_GETFD: c_int = 1;
pub const F_SETFD: c_int = 2;
pub const F_DUPFD_CLOEXEC: c_int = 1030;
pub const FD_CLOEXEC: c_int = 1;
pub const EINTR: c_int = 4;
pub const SIG_SETMASK: c_int = 2;
pub const RTLD_NOW: c_int = 2;
pub const RTLD_NOLOAD: c_int = 4;
pub const RTLD_GLOBAL: c_int = 0x100;
pub const RTLD_NODELETE: c_int = 0x1000;
pub const RTLD_DEFAULT: Ptr = core::ptr::null_mut();
pub const PTHREAD_MUTEX_RECURSIVE: c_int = 1;
pub const SYS_CACHEFLUSH: c_long = 0x0f0002;
pub const CLOCK_MONOTONIC: c_int = 1;
pub const AT_HWCAP: c_ulong = 16;
pub const LC_ALL: c_int = 6;
pub const LC_GLOBAL_LOCALE: Ptr = !0 as Ptr;

extern "C" {
    pub fn abort() -> !;
    pub fn _exit(code: c_int) -> !;
    pub fn exit(code: c_int) -> !;
    pub fn on_exit(handler: unsafe extern "C" fn(c_int, Ptr), arg: Ptr) -> c_int;
    pub fn __cxa_atexit(handler: unsafe extern "C" fn(Ptr), arg: Ptr, library: Ptr) -> c_int;
    pub fn pipe2(fds: *mut c_int, flags: c_int) -> c_int;
    pub fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
    fn __errno_location() -> *mut c_int;
    pub fn fflush(file: Ptr) -> c_int;
    pub fn __fpurge(file: Ptr);
    pub fn clearerr(file: Ptr);
    pub fn getauxval(kind: c_ulong) -> c_ulong;
    pub fn setlocale(category: c_int, name: *const c_char) -> *const c_char;
    pub fn uselocale(locale: Ptr) -> Ptr;
    pub fn realpath(path: *const c_char, resolved: *mut c_char) -> *mut c_char;
    pub fn execve(path: *const c_char, argv: Argv, envp: Argv) -> c_int;
    pub fn execvpe(file: *const c_char, argv: Argv, envp: Argv) -> c_int;
    pub fn posix_spawn(pid: *mut c_int, path: *const c_char, actions: *const c_void, attr: Ptr, argv: Argv, envp: Argv) -> c_int;
    pub fn posix_spawnp(pid: *mut c_int, file: *const c_char, actions: *const c_void, attr: Ptr, argv: Argv, envp: Argv) -> c_int;
    pub fn posix_spawn_file_actions_init(actions: Ptr) -> c_int;
    pub fn posix_spawn_file_actions_addopen(actions: Ptr, fd: c_int, path: *const c_char, flags: c_int, mode: u32) -> c_int;
    pub fn posix_spawn_file_actions_destroy(actions: Ptr) -> c_int;
    pub fn posix_spawnattr_init(attr: Ptr) -> c_int;
    pub fn posix_spawnattr_setflags(attr: Ptr, flags: i16) -> c_int;
    pub fn posix_spawnattr_destroy(attr: Ptr) -> c_int;
    pub fn posix_spawnattr_getflags(attr: Ptr, flags: *mut i16) -> c_int;
    pub fn posix_spawnattr_getpgroup(attr: Ptr, group: *mut c_int) -> c_int;
    pub fn posix_spawnattr_getsigdefault(attr: Ptr, set: Ptr) -> c_int;
    pub fn posix_spawnattr_getsigmask(attr: Ptr, set: Ptr) -> c_int;
    // struct sched_param has only the priority.
    pub fn posix_spawnattr_getschedparam(attr: Ptr, priority: *mut c_int) -> c_int;
    pub fn posix_spawnattr_getschedpolicy(attr: Ptr, policy: *mut c_int) -> c_int;
    pub fn sched_setparam(pid: c_int, priority: *const c_int) -> c_int;
    pub fn sched_setscheduler(pid: c_int, policy: c_int, priority: *const c_int) -> c_int;
    pub fn sigismember(set: Ptr, signal: c_int) -> c_int;
    pub fn sigprocmask(how: c_int, set: Ptr, old: Ptr) -> c_int;
    pub fn sigaction(signal: c_int, action: *const SignalAction, old: *mut SignalAction) -> c_int;
    pub fn signal(signal: c_int, handler: usize) -> usize;
    pub fn fork() -> c_int;
    pub fn __register_atfork(
        prepare: unsafe extern "C" fn(),
        parent: unsafe extern "C" fn(),
        child: unsafe extern "C" fn(),
        library: Ptr,
    ) -> c_int;
    pub fn setsid() -> c_int;
    pub fn setpgid(pid: c_int, group: c_int) -> c_int;
    pub fn getuid() -> u32;
    pub fn getgid() -> u32;
    pub fn seteuid(id: u32) -> c_int;
    pub fn setegid(id: u32) -> c_int;
    pub fn dup2(from: c_int, to: c_int) -> c_int;
    pub fn fcntl(fd: c_int, command: c_int, ...) -> c_int;
    pub fn chdir(path: *const c_char) -> c_int;
    pub fn fchdir(fd: c_int) -> c_int;
    pub fn getdtablesize() -> c_int;
    pub fn malloc(size: usize) -> *mut u8;
    pub fn free(ptr: *mut u8);
    pub fn realloc(ptr: *mut u8, size: usize) -> *mut u8;
    pub fn posix_memalign(out: *mut Ptr, align: usize, size: usize) -> c_int;
    pub fn memset(dst: Ptr, value: c_int, len: usize) -> Ptr;
    pub fn open(path: *const c_char, flags: c_int, ...) -> c_int;
    pub fn close(fd: c_int) -> c_int;
    pub fn read(fd: c_int, buf: Ptr, len: usize) -> isize;
    pub fn pread(fd: c_int, buf: Ptr, len: usize, offset: c_long) -> isize;
    pub fn lseek(fd: c_int, offset: c_long, whence: c_int) -> c_long;
    pub fn write(fd: c_int, buf: *const c_void, len: usize) -> isize;
    pub fn access(path: *const c_char, mode: c_int) -> c_int;
    pub fn rename(old: *const c_char, new: *const c_char) -> c_int;
    pub fn glob(
        pattern: *const c_char,
        flags: c_int,
        on_error: Option<unsafe extern "C" fn(*const c_char, c_int) -> c_int>,
        out: Ptr,
    ) -> c_int;
    pub fn globfree(list: Ptr);
    pub fn getpid() -> c_int;
    pub fn clock_gettime(clock: c_int, ts: *mut Timespec) -> c_int;
    pub fn mmap(addr: Ptr, len: usize, prot: c_int, flags: c_int, fd: c_int, offset: c_long) -> Ptr;
    pub fn munmap(addr: Ptr, len: usize) -> c_int;
    pub fn mprotect(addr: Ptr, len: usize, prot: c_int) -> c_int;
    pub fn syscall(number: c_long, ...) -> c_long;
    pub fn pthread_key_create(key: *mut u32, destructor: Option<unsafe extern "C" fn(Ptr)>) -> c_int;
    pub fn pthread_key_delete(key: u32) -> c_int;
    pub fn pthread_getspecific(key: u32) -> Ptr;
    pub fn pthread_setspecific(key: u32, value: *const c_void) -> c_int;
    pub fn pthread_mutexattr_init(attr: Ptr) -> c_int;
    pub fn pthread_mutexattr_settype(attr: Ptr, kind: c_int) -> c_int;
    pub fn pthread_mutex_init(mutex: Ptr, attr: *const c_void) -> c_int;
    pub fn pthread_mutex_lock(mutex: Ptr) -> c_int;
    pub fn pthread_mutex_unlock(mutex: Ptr) -> c_int;
    pub fn dlopen(name: *const c_char, flags: c_int) -> Ptr;
    pub fn dlsym(handle: Ptr, name: *const c_char) -> Ptr;
    pub fn dlvsym(handle: Ptr, name: *const c_char, version: *const c_char) -> Ptr;
    pub fn dlerror() -> *const c_char;
    pub fn dladdr(address: Ptr, info: Ptr) -> c_int;
    pub fn dladdr1(address: Ptr, info: Ptr, extra: *mut Ptr, flags: c_int) -> c_int;
    pub fn dlinfo(handle: Ptr, request: c_int, out: Ptr) -> c_int;
    pub fn __tls_get_addr(index: *const c_void) -> Ptr;
    pub fn __gnu_Unwind_Find_exidx(pc: usize, count: *mut c_int) -> usize;
    pub fn dl_iterate_phdr(callback: PhdrCallback, data: Ptr) -> c_int;
}

pub fn now_us() -> u64 {
    let mut ts = Timespec { sec: 0, nsec: 0 };
    unsafe { clock_gettime(CLOCK_MONOTONIC, &mut ts) };
    ts.sec as u64 * 1_000_000 + ts.nsec as u64 / 1000
}

pub fn errno() -> c_int {
    unsafe { *__errno_location() }
}

pub fn set_errno(error: c_int) {
    unsafe { *__errno_location() = error };
}

// Looks up the default version of the symbol if `version` is null.
pub unsafe fn symbol(handle: Ptr, name: *const c_char, version: *const c_char) -> Ptr {
    if version.is_null() { dlsym(handle, name) } else { dlvsym(handle, name, version) }
}

// The address of a variable of glibc.
pub unsafe fn global<T>(name: &CStr) -> *mut T {
    dlsym(RTLD_DEFAULT, name.as_ptr()).cast()
}

pub unsafe fn environ() -> *mut Argv {
    global(c"environ")
}
