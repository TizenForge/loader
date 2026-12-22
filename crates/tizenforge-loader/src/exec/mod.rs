// UEP refuses the exec of an unsigned ELF file outside the read-only system partition. Thus the exec functions run
// such a program in the current (normally just forked) process: they load it from memory as a new set of modules
// and enter it at its ELF entry with a normal start stack. Glibc runs all other files, for example /bin/sh.
mod program;
mod script;
mod signals;
mod spawn;

use crate::api::text;
use crate::elf;
use crate::ffi::{self, Argv};
use crate::fs::{File, exists, is_inside, join, real_path};
use crate::lock::Registry;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::{VaList, c_char, c_int};
use core::sync::atomic::{AtomicBool, Ordering};

static APP_DIRS: Registry<String> = Registry::new();

// When set, the loader runs every ELF program in-process, not only one in an app or search directory.
// The unsigned command of the SSH service turns this on, so that its command and all programs that the command starts
// keep the loader context. Then a bare name also comes from PATH, and a script starts through its interpreter.
static LOAD_ALL: AtomicBool = AtomicBool::new(false);

pub fn add_app_dir(dir: &str) {
    if let Some(real) = real_path(dir) {
        unsafe { APP_DIRS.get().push(real) };
    }
}

pub fn set_load_all(enable: bool) {
    LOAD_ALL.store(enable, Ordering::Relaxed);
}

pub fn lookup(name: &str) -> Option<usize> {
    shims!(name,
        "execv" => execv,
        "execve" => execve,
        "execvp" => execvp,
        "execvpe" => execvpe,
        "execl" => execl,
        "execlp" => execlp,
        "execle" => execle,
        "posix_spawn" => spawn::posix_spawn,
        "posix_spawnp" => spawn::posix_spawnp,
        // A vfork child shares the memory of its parent, so its exec would replace the libraries of the parent.
        "vfork" => ffi::fork,
        "exit" => program::exit,
        "__cxa_atexit" => program::cxa_atexit,
        "__libc_start_main" => program::libc_start_main,
    )
}

unsafe extern "C" fn execv(path: *const c_char, argv: Argv) -> c_int {
    execve(path, argv, *ffi::environ())
}

unsafe extern "C" fn execvp(file: *const c_char, argv: Argv) -> c_int {
    execvpe(file, argv, *ffi::environ())
}

unsafe extern "C" fn execve(path: *const c_char, argv: Argv, envp: Argv) -> c_int {
    match target(text(path), false, argv) {
        Some(target) => program::run(target.file(), target.argv(argv), envp, None),
        None => ffi::execve(path, argv, envp),
    }
}

unsafe extern "C" fn execvpe(file: *const c_char, argv: Argv, envp: Argv) -> c_int {
    match target(text(file), true, argv) {
        Some(target) => program::run(target.file(), target.argv(argv), envp, None),
        None => ffi::execvpe(file, argv, envp),
    }
}

unsafe fn arguments(args: &mut VaList) -> Vec<*const c_char> {
    let mut list = Vec::new();
    loop {
        let arg = args.next_arg::<*const c_char>();
        list.push(arg);
        if arg.is_null() {
            return list;
        }
    }
}

unsafe extern "C" fn execl(path: *const c_char, mut args: ...) -> c_int {
    execv(path, arguments(&mut args).as_ptr())
}

unsafe extern "C" fn execlp(file: *const c_char, mut args: ...) -> c_int {
    execvp(file, arguments(&mut args).as_ptr())
}

unsafe extern "C" fn execle(path: *const c_char, mut args: ...) -> c_int {
    let argv = arguments(&mut args);
    execve(path, argv.as_ptr(), args.next_arg::<Argv>())
}

// A bare name is a program of the search folders, before those of PATH.
// With LOAD_ALL, any ELF program runs in-process, so the whole process tree keeps the loader context.
fn app_program(name: &str) -> Option<String> {
    let path = elf::locate(name)?;
    let inside = LOAD_ALL.load(Ordering::Relaxed) || !name.contains('/') || real_path(&path).is_some_and(|real| in_app_dirs(&real));
    (inside && is_elf(&path)).then_some(path)
}

pub(super) enum Target {
    Program(String),
    Script(script::Script),
}

impl Target {
    pub fn file(&self) -> &str {
        match self {
            Target::Program(file) => file,
            Target::Script(script) => &script.interpreter,
        }
    }

    pub fn argv(&self, argv: Argv) -> Argv {
        match self {
            Target::Program(_) => argv,
            Target::Script(script) => script.argv(),
        }
    }
}

// With LOAD_ALL, glibc would exec a program of PATH or a script natively, and UEP refuses an unsigned one.
pub(super) unsafe fn target(name: &str, search: bool, argv: Argv) -> Option<Target> {
    if let Some(file) = app_program(name) {
        return Some(Target::Program(file));
    }
    if !LOAD_ALL.load(Ordering::Relaxed) || name.is_empty() {
        return None;
    }
    let path = if name.contains('/') {
        String::from(name)
    } else if search {
        let dirs = path_variable().unwrap_or_else(|| String::from("/bin:/usr/bin"));
        dirs.split(':').map(|dir| join(if dir.is_empty() { "." } else { dir }, name)).find(|path| exists(path))?
    } else {
        return None;
    };
    if is_elf(&path) {
        return Some(Target::Program(path));
    }
    let script = script::read(&path, argv)?;
    app_program(&script.interpreter)?;
    Some(Target::Script(script))
}

fn path_variable() -> Option<String> {
    unsafe {
        let mut entry = *ffi::environ();
        while !entry.is_null() && !(*entry).is_null() {
            if let Some(value) = text(*entry).strip_prefix("PATH=") {
                return Some(String::from(value));
            }
            entry = entry.add(1);
        }
    }
    None
}

pub fn in_app_dirs(path: &str) -> bool {
    unsafe { APP_DIRS.get() }.iter().any(|dir| is_inside(path, dir))
}

fn is_elf(path: &str) -> bool {
    File::open(path).and_then(|file| file.read(0, 4)).is_ok_and(|magic| magic == b"\x7fELF")
}
