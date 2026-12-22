use super::program;
use super::signals::{self, SignalSet};
use super::target;
use crate::api::text;
use crate::ffi::{self, Argv, Ptr};
use crate::fs::real_path;
use core::ffi::{c_char, c_int};
use core::mem::size_of;
use core::ptr::null_mut;

const ENOTSUP: c_int = 95;

const ACTION_CLOSE: c_int = 0;
const ACTION_DUP2: c_int = 1;
const ACTION_OPEN: c_int = 2;
const ACTION_CHDIR: c_int = 3;
const ACTION_FCHDIR: c_int = 4;

const SPAWN_RESETIDS: i16 = 0x01;
const SPAWN_SETPGROUP: i16 = 0x02;
const SPAWN_SETSIGDEF: i16 = 0x04;
const SPAWN_SETSIGMASK: i16 = 0x08;
const SPAWN_SETSCHEDPARAM: i16 = 0x10;
const SPAWN_SETSCHEDULER: i16 = 0x20;
const SPAWN_SETSID: i16 = 0x80;

// The layout of posix_spawn_file_actions_t in glibc, which has no function to read the actions.
#[repr(C)]
pub struct Actions {
    allocated: c_int,
    used: c_int,
    list: *const Action,
}

#[repr(C)]
struct Action {
    kind: c_int,
    args: [usize; 4],
}

pub unsafe extern "C" fn posix_spawn(
    pid: *mut c_int,
    path: *const c_char,
    actions: *const Actions,
    attr: Ptr,
    argv: Argv,
    envp: Argv,
) -> c_int {
    match target(text(path), false, argv) {
        Some(target) => report(pid, spawn(target.file(), actions, attr, target.argv(argv), envp)),
        None => ffi::posix_spawn(pid, path, actions.cast(), attr, argv, envp),
    }
}

pub unsafe extern "C" fn posix_spawnp(
    pid: *mut c_int,
    file: *const c_char,
    actions: *const Actions,
    attr: Ptr,
    argv: Argv,
    envp: Argv,
) -> c_int {
    match target(text(file), true, argv) {
        Some(target) => report(pid, spawn(target.file(), actions, attr, target.argv(argv), envp)),
        None => ffi::posix_spawnp(pid, file, actions.cast(), attr, argv, envp),
    }
}

unsafe fn report(pid: *mut c_int, result: Result<c_int, c_int>) -> c_int {
    match result {
        Ok(child) => {
            if !pid.is_null() {
                *pid = child;
            }
            0
        }
        Err(error) => error,
    }
}

// Gives the process ID of the child, or the error number.
unsafe fn spawn(file: &str, actions: *const Actions, attr: Ptr, argv: Argv, envp: Argv) -> Result<c_int, c_int> {
    let actions: &[Action] = match actions.as_ref() {
        Some(a) if a.used > 0 => core::slice::from_raw_parts(a.list, a.used as usize),
        _ => &[],
    };
    let mut flags = 0;
    if !attr.is_null() {
        ffi::posix_spawnattr_getflags(attr, &mut flags);
    }
    if actions.iter().any(|a| !(ACTION_CLOSE..=ACTION_FCHDIR).contains(&a.kind)) {
        return Err(ENOTSUP);
    }
    // An action can change the folder before the loader opens the program.
    let file = real_path(file).ok_or_else(ffi::errno)?;
    let (result, report) = result_pipe(actions.iter().map(Action::highest_file).max().unwrap_or(0))?;
    // A signal must not run a handler of the parent in the child.
    let mut mask = SignalSet::all().block().unwrap_or(SignalSet::empty());
    let child = ffi::fork();
    if child == 0 {
        signals::remove_handlers();
        if set_attributes(attr, flags) && actions.iter().all(|a| a.run()) && set_signal_mask(attr, flags, &mut mask) {
            program::run(&file, argv, envp, Some(report));
        }
        report.send(ffi::errno());
        ffi::_exit(127);
    }
    let fork_error = ffi::errno();
    mask.block();
    ffi::close(report.0);
    let error = if child < 0 { fork_error } else { receive(result) };
    ffi::close(result);
    if error == 0 {
        return Ok(child);
    }
    if child > 0 {
        while ffi::waitpid(child, null_mut(), 0) < 0 && ffi::errno() == ffi::EINTR {}
    }
    Err(error)
}

// The side of the pipe on which the child writes one error number when the program is loaded or when a step fails.
#[derive(Clone, Copy)]
pub struct Report(c_int);

impl Report {
    pub fn send(self, error: c_int) {
        unsafe { ffi::write(self.0, (&error as *const c_int).cast(), size_of::<c_int>()) };
    }
}

// An action must not replace the file of the report, so its number is above all numbers in the actions.
unsafe fn result_pipe(highest_file: c_int) -> Result<(c_int, Report), c_int> {
    let mut pipe = [0; 2];
    if ffi::pipe2(pipe.as_mut_ptr(), ffi::O_CLOEXEC) != 0 {
        return Err(ffi::errno());
    }
    let [result, low] = pipe;
    let report = ffi::fcntl(low, ffi::F_DUPFD_CLOEXEC, highest_file + 1);
    let error = ffi::errno();
    ffi::close(low);
    if report < 0 {
        ffi::close(result);
        return Err(error);
    }
    Ok((result, Report(report)))
}

// A child that a signal stops writes nothing. Its parent gets the signal from waitpid.
unsafe fn receive(fd: c_int) -> c_int {
    let mut error: c_int = 0;
    while ffi::read(fd, (&mut error as *mut c_int).cast(), size_of::<c_int>()) < 0 && ffi::errno() == ffi::EINTR {}
    error
}

unsafe fn set_signal_mask(attr: Ptr, flags: i16, mask: &mut SignalSet) -> bool {
    if flags & SPAWN_SETSIGMASK != 0 {
        ffi::posix_spawnattr_getsigmask(attr, mask.address());
    }
    mask.block().is_some()
}

unsafe fn set_attributes(attr: Ptr, flags: i16) -> bool {
    if flags & SPAWN_SETSIGDEF != 0 {
        let mut signals = SignalSet::empty();
        ffi::posix_spawnattr_getsigdefault(attr, signals.address());
        signals.set_defaults();
    }
    if flags & (SPAWN_SETSCHEDPARAM | SPAWN_SETSCHEDULER) != 0 {
        let mut priority = 0;
        ffi::posix_spawnattr_getschedparam(attr, &mut priority);
        let result = if flags & SPAWN_SETSCHEDULER != 0 {
            let mut policy = 0;
            ffi::posix_spawnattr_getschedpolicy(attr, &mut policy);
            ffi::sched_setscheduler(0, policy, &priority)
        } else {
            ffi::sched_setparam(0, &priority)
        };
        if result < 0 {
            return false;
        }
    }
    if flags & SPAWN_SETSID != 0 && ffi::setsid() < 0 {
        return false;
    }
    if flags & SPAWN_SETPGROUP != 0 {
        let mut group = 0;
        ffi::posix_spawnattr_getpgroup(attr, &mut group);
        if ffi::setpgid(0, group) != 0 {
            return false;
        }
    }
    if flags & SPAWN_RESETIDS != 0 && (ffi::setegid(ffi::getgid()) != 0 || ffi::seteuid(ffi::getuid()) != 0) {
        return false;
    }
    true
}

impl Action {
    fn highest_file(&self) -> c_int {
        match self.kind {
            ACTION_DUP2 => (self.args[0] as c_int).max(self.args[1] as c_int),
            ACTION_CHDIR => 0,
            _ => self.args[0] as c_int,
        }
    }

    unsafe fn run(&self) -> bool {
        let [first, second, third, fourth] = self.args;
        let fd = first as c_int;
        match self.kind {
            ACTION_CLOSE => {
                ffi::close(fd);
                true
            }
            ACTION_DUP2 if first == second => ffi::fcntl(fd, ffi::F_SETFD, 0) == 0,
            ACTION_DUP2 => ffi::dup2(fd, second as c_int) >= 0,
            ACTION_OPEN => {
                ffi::close(fd);
                let opened = ffi::open(second as *const c_char, third as c_int, fourth);
                if opened < 0 || opened == fd {
                    return opened >= 0;
                }
                let moved = ffi::dup2(opened, fd) >= 0;
                ffi::close(opened);
                moved
            }
            ACTION_CHDIR => ffi::chdir(first as *const c_char) == 0,
            _ => ffi::fchdir(fd) == 0,
        }
    }
}
