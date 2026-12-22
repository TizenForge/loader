use super::signals;
use super::spawn::Report;
use crate::elf;
use crate::ffi::{self, Argv, Ptr};
use crate::lock::{self, Registry};
use alloc::vec::Vec;
use core::ffi::{CStr, c_int};
use core::ptr::null_mut;
use core::sync::atomic::{AtomicBool, Ordering};

const E2BIG: c_int = 7;
const ENOEXEC: c_int = 8;
const MAX_ARGUMENTS: usize = 65536;
const MAX_FILES: c_int = 65536;
// The offset of _chain in struct _IO_FILE of 32-bit glibc.
const NEXT_FILE: usize = 52;

type Main = unsafe extern "C" fn(c_int, Argv, Argv) -> c_int;
type ExitHandler = unsafe extern "C" fn(Ptr);

static IN_PROGRAM: AtomicBool = AtomicBool::new(false);
static EXIT_HANDLERS: Registry<(ExitHandler, usize)> = Registry::new();

// Replaces the process with the program. Returns only if this fails, as execve does.
pub unsafe fn run(file: &str, argv: Argv, envp: Argv, report: Option<Report>) -> c_int {
    log!("exec: {file} in pid {}", ffi::getpid());
    if count(argv) + count(envp) > MAX_ARGUMENTS {
        log!("exec: argument and environment lists are too long");
        ffi::set_errno(E2BIG);
        return -1;
    }
    let replace = || {
        *ffi::environ() = envp;
        signals::remove_handlers();
        reset_libc(argv);
        elf::set_arguments(count(argv), argv);
        lock::with_lists(|| EXIT_HANDLERS.get().clear());
        IN_PROGRAM.store(true, Ordering::Release);
        // This handler runs before those of the parent if a function of glibc, for example err(), calls exit.
        ffi::on_exit(end_program, null_mut());
        if let Some(report) = report {
            report.send(0);
        }
        close_exec_files();
    };
    match elf::load_program(file, replace) {
        Ok(program) => enter(program.entry, argv, envp),
        Err(e) => {
            log!("exec: {e}");
            ffi::set_errno(ENOEXEC);
            -1
        }
    }
}

// A real exec closes these files. Without it, a child that reads a pipe to its end waits for its own copy of the other side.
unsafe fn close_exec_files() {
    for fd in 0..ffi::getdtablesize().min(MAX_FILES) {
        let flags = ffi::fcntl(fd, ffi::F_GETFD);
        if flags >= 0 && flags & ffi::FD_CLOEXEC != 0 {
            ffi::close(fd);
        }
    }
}

// A real exec gives the program a new glibc. These are the parts that a program can see.
unsafe fn reset_libc(argv: Argv) {
    if count(argv) > 0 {
        let name = *argv;
        let after_slash = CStr::from_ptr(name).to_bytes().iter().rposition(|&c| c == b'/').map_or(0, |i| i + 1);
        *ffi::global(c"program_invocation_name") = name;
        *ffi::global(c"program_invocation_short_name") = name.add(after_slash);
    }
    // The exit of the program would write the buffered text of the parent a second time.
    let mut file = *ffi::global::<Ptr>(c"_IO_list_all");
    while !file.is_null() {
        ffi::__fpurge(file);
        ffi::clearerr(file);
        file = *file.byte_add(NEXT_FILE).cast::<Ptr>();
    }
    let optind = ffi::global::<c_int>(c"optind");
    if *optind != 1 {
        // getopt then also forgets its position in the arguments of the parent.
        *optind = 0;
    }
    ffi::uselocale(ffi::LC_GLOBAL_LOCALE);
    ffi::setlocale(ffi::LC_ALL, c"C".as_ptr());
}

unsafe fn enter(entry: usize, argv: Argv, envp: Argv) -> ! {
    let mut words: Vec<usize> = Vec::new();
    let argc = count(argv);
    words.push(argc);
    words.extend((0..argc).map(|i| *argv.add(i) as usize));
    words.push(0);
    words.extend((0..count(envp)).map(|i| *envp.add(i) as usize));
    words.extend([0, 0, 0]);
    core::arch::asm!(
        "sub r3, sp, r2, lsl #2",
        "bic r3, r3, #7",
        "mov sp, r3",
        "2:",
        "subs r2, r2, #1",
        "ldr r0, [r1, r2, lsl #2]",
        "str r0, [r3, r2, lsl #2]",
        "bne 2b",
        "mov r0, #0",
        "mov lr, #0",
        "bx r12",
        in("r1") words.as_ptr(),
        in("r2") words.len(),
        in("r12") entry,
        options(noreturn)
    )
}

unsafe fn count(list: Argv) -> usize {
    if list.is_null() {
        return 0;
    }
    (0..).take_while(|&i| !(*list.add(i)).is_null()).count()
}

// The program's _start passes its main here, because the TV glibc 2.30 has no
// __libc_start_main@GLIBC_2.34 and the process is already set up.
pub unsafe extern "C" fn libc_start_main(main: Main, argc: c_int, argv: Argv) {
    let envp = argv.add(argc as usize + 1);
    end_program(main(argc, argv, envp), null_mut())
}

// The exit of glibc would also run the atexit handlers and the thread-local destructors of the parent process.
unsafe extern "C" fn end_program(code: c_int, _: Ptr) {
    while let Some((handler, arg)) = lock::with_lists(|| EXIT_HANDLERS.get().pop()) {
        handler(arg as Ptr);
    }
    elf::run_destructors();
    ffi::fflush(null_mut());
    ffi::_exit(code)
}

pub unsafe extern "C" fn exit(code: c_int) {
    if IN_PROGRAM.load(Ordering::Acquire) {
        end_program(code, null_mut());
    }
    ffi::exit(code)
}

pub unsafe extern "C" fn cxa_atexit(handler: ExitHandler, arg: Ptr, library: Ptr) -> c_int {
    if !IN_PROGRAM.load(Ordering::Acquire) {
        return ffi::__cxa_atexit(handler, arg, library);
    }
    lock::with_lists(|| EXIT_HANDLERS.get().push((handler, arg as usize)));
    0
}
