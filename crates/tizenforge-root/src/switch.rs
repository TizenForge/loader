//! The root-side switch that starts the app again with the requested context.

use crate::context::{Identity, resolve_context};
use crate::shell::DotnetHost;
use crate::spec::{self, Spec};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use std::ffi::{CString, c_char, c_int, c_void};
use std::fs;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::{Duration, Instant};

/// The prefix of the confirmation line on standard output.
pub const CONFIRM_PREFIX: &str = "TIZENFORGE-LOADER-CONFIRMED";

const ALL_CAPABILITIES: u64 = (1 << 38) - 1;
const ATTR_CURRENT: &[u8] = b"/proc/self/attr/current\0";
const CAP_VERSION_3: u32 = 0x2008_0522;
const EXEC_TIMEOUT: Duration = Duration::from_secs(10);
const CONFIRM_TIMEOUT: Duration = Duration::from_secs(10);
const PR_CAPBSET_DROP: usize = 24;
const PR_SET_KEEPCAPS: usize = 8;
const PR_SET_NO_NEW_PRIVS: usize = 38;
const PR_CAP_AMBIENT: usize = 47;
const PR_CAP_AMBIENT_RAISE: usize = 2;
const PR_CAP_AMBIENT_CLEAR_ALL: usize = 4;

// ARM EABI keeps the old 16-bit credential syscalls at the short numbers.
#[cfg(target_arch = "arm")]
const SYS_SETGROUPS: libc::c_long = libc::SYS_setgroups32;
#[cfg(not(target_arch = "arm"))]
const SYS_SETGROUPS: libc::c_long = libc::SYS_setgroups;
#[cfg(target_arch = "arm")]
const SYS_SETRESUID: libc::c_long = libc::SYS_setresuid32;
#[cfg(not(target_arch = "arm"))]
const SYS_SETRESUID: libc::c_long = libc::SYS_setresuid;
#[cfg(target_arch = "arm")]
const SYS_SETRESGID: libc::c_long = libc::SYS_setresgid32;
#[cfg(not(target_arch = "arm"))]
const SYS_SETRESGID: libc::c_long = libc::SYS_setresgid;

const STAGE_DUP: u32 = 1;
const STAGE_SETSID: u32 = 2;
const STAGE_SETNS: u32 = 3;
const STAGE_SMACK_OPEN: u32 = 4;
const STAGE_SMACK_WRITE: u32 = 5;
const STAGE_SETGROUPS: u32 = 6;
const STAGE_SETGID: u32 = 7;
const STAGE_BOUNDING: u32 = 8;
const STAGE_AMBIENT_CLEAR: u32 = 9;
const STAGE_KEEPCAPS: u32 = 10;
const STAGE_CAPSET_A: u32 = 11;
const STAGE_SETUID: u32 = 12;
const STAGE_CAPSET_B: u32 = 13;
const STAGE_CAPSET: u32 = 14;
const STAGE_AMBIENT_RAISE: u32 = 15;
const STAGE_NNP: u32 = 16;
const STAGE_EXEC: u32 = 17;
const STAGE_CONFIRM_FD: u32 = 18;

#[repr(C)]
struct CapHeader {
    version: u32,
    pid: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CapData {
    effective: u32,
    permitted: u32,
    inheritable: u32,
}

struct Prepared<'a> {
    executable: *const c_char,
    argv: *const *const c_char,
    env: *const *const c_char,
    smack: &'a [u8],
    uid: u32,
    gid: u32,
    groups: &'a [u32],
    cap_inheritable: u64,
    cap_permitted: u64,
    cap_effective: u64,
    cap_bounding: u64,
    cap_ambient: u64,
    no_new_privs: bool,
    devnull_fd: c_int,
    mnt_fd: c_int,
    pipe_w: c_int,
    confirm_w: c_int,
    close_fds: &'a [c_int],
}

/// Runs the switch for the specification at `spec_path`.
pub fn run(spec_path: &str) -> Result<(), String> {
    let bytes = fs::read(spec_path).map_err(|error| format!("cannot read the switch specification: {error}"))?;
    let spec = Spec::parse(&bytes)?;
    spec::remove(Path::new(spec_path))?;
    let context = resolve_context(&spec.context)?;
    let expected = context.expected();
    let host = DotnetHost::open(&spec.package_root).map_err(|error| error.to_string())?;
    if host.dll_path() != spec.host_dll {
        return Err("the switch specification names a different .NET host".to_string());
    }

    let (executable, arguments) = host.command();
    let executable_bytes = executable.as_os_str().as_bytes().to_vec();
    let executable = CString::new(executable_bytes.clone()).map_err(|_| "the executable path contains NUL".to_string())?;
    let executable_name = CString::new(executable_bytes).map_err(|_| "the executable path contains NUL".to_string())?;
    let argument_strings = arguments
        .into_iter()
        .map(|argument| CString::new(argument).map_err(|_| "the launcher argument contains NUL".to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    let mut argv: Vec<*const c_char> = vec![executable_name.as_ptr()];
    argv.extend(argument_strings.iter().map(|argument| argument.as_ptr()));
    argv.push(std::ptr::null());

    let mnt_path = CString::new("/proc/1/ns/mnt").map_err(|_| "the mount path contains NUL".to_string())?;
    let mnt_fd = open_high(&mnt_path, libc::O_RDONLY | libc::O_CLOEXEC, 0)?;
    let devnull_path = CString::new("/dev/null").map_err(|_| "the null path contains NUL".to_string())?;
    let devnull_fd = open_high(&devnull_path, libc::O_RDWR | libc::O_CLOEXEC, 0)?;
    let mut pipe_fds = [0 as c_int; 2];
    // SAFETY: pipe_fds has space for two descriptors and pipe2 has no other precondition.
    if unsafe { libc::pipe2(pipe_fds.as_mut_ptr(), libc::O_CLOEXEC) } < 0 {
        let error = std::io::Error::last_os_error();
        close_descriptors(&[mnt_fd, devnull_fd]);
        return Err(format!("cannot create the switch pipe: {error}"));
    }
    let pipe_r = raise_descriptor(pipe_fds[0])?;
    let pipe_w = raise_descriptor(pipe_fds[1])?;
    let mut confirm_fds = [0 as c_int; 2];
    // SAFETY: confirm_fds has space for two descriptors and pipe2 has no other precondition.
    if unsafe { libc::pipe2(confirm_fds.as_mut_ptr(), libc::O_CLOEXEC) } < 0 {
        let error = std::io::Error::last_os_error();
        close_descriptors(&[mnt_fd, devnull_fd, pipe_r, pipe_w]);
        return Err(format!("cannot create the confirmation pipe: {error}"));
    }
    let confirm_r = raise_descriptor(confirm_fds[0])?;
    let confirm_w = raise_descriptor(confirm_fds[1])?;
    let close_fds = open_descriptors();
    let environment = build_environment(&spec, &expected, confirm_w)?;
    let environment_strings = environment
        .into_iter()
        .map(|entry| CString::new(entry).map_err(|_| "the switch environment contains NUL".to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    let mut envp: Vec<*const c_char> = environment_strings.iter().map(|entry| entry.as_ptr()).collect();
    envp.push(std::ptr::null());

    let prepared = Prepared {
        executable: executable.as_ptr(),
        argv: argv.as_ptr(),
        env: envp.as_ptr(),
        smack: context.smack.as_bytes(),
        uid: context.uid,
        gid: context.gid,
        groups: &context.group_gids,
        cap_inheritable: context.cap_inheritable,
        cap_permitted: context.cap_permitted,
        cap_effective: context.cap_effective,
        cap_bounding: context.cap_bounding,
        cap_ambient: context.cap_ambient,
        no_new_privs: context.no_new_privs,
        devnull_fd,
        mnt_fd,
        pipe_w,
        confirm_w,
        close_fds: &close_fds,
    };

    // SAFETY: the process is a dedicated switch host, and fork has no preconditions.
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        let error = std::io::Error::last_os_error();
        close_descriptors(&[mnt_fd, devnull_fd, pipe_r, pipe_w]);
        return Err(format!("cannot fork the switch child: {error}"));
    }
    if pid == 0 {
        // SAFETY: in the child only the switch steps run before execve.
        unsafe { child(&prepared) }
    }
    // SAFETY: these descriptors belong to the parent and the child has its own copies.
    unsafe {
        libc::close(pipe_w);
        libc::close(confirm_w);
        libc::close(mnt_fd);
        libc::close(devnull_fd);
    }

    let report = read_until_eof(pipe_r, EXEC_TIMEOUT);
    match report {
        Ok(bytes) if !bytes.is_empty() => {
            // SAFETY: the parent owns the confirmation descriptor.
            unsafe { libc::close(confirm_r) };
            reap(pid as libc::pid_t);
            let (stage, errno) = if bytes.len() >= 8 {
                (u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]), u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]))
            } else {
                (0, 0)
            };
            let description = std::io::Error::from_raw_os_error(errno as i32);
            return Err(format!("the switch failed at {}: {description}", stage_name(stage)));
        }
        Ok(_) => {}
        Err(error) => {
            let _ = stop(pid as libc::pid_t);
            return Err(error);
        }
    }
    match read_until_eof(confirm_r, CONFIRM_TIMEOUT) {
        Ok(bytes) if bytes == [1] => {
            let confirmation = format!("{CONFIRM_PREFIX} {} {} {pid}\n", spec.token, expected.encode());
            let mut stdout = std::io::stdout().lock();
            stdout.write_all(confirmation.as_bytes()).map_err(|error| format!("cannot write the confirmation: {error}"))?;
            stdout.flush().map_err(|error| format!("cannot flush the confirmation: {error}"))?;
            Ok(())
        }
        Ok(bytes) => {
            let status = stop(pid as libc::pid_t);
            Err(format!(
                "the switched app did not confirm the applied identity ({}; confirmation data {:?})",
                describe_status(status),
                bytes
            ))
        }
        Err(error) => {
            let _ = stop(pid as libc::pid_t);
            Err(error)
        }
    }
}

fn build_environment(spec: &Spec, expected: &Identity, confirm_fd: c_int) -> Result<Vec<Vec<u8>>, String> {
    let mut environment: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    for (name, value) in &spec.environment {
        if name.starts_with(b"TIZENFORGE_LOADER_") || name == b"AUL_PID" || name == b"AUL_LISTEN_FD" {
            continue;
        }
        environment.push((name.clone(), value.clone()));
    }
    set_environment(&mut environment, b"TIZENFORGE_LOADER_APPLIED", expected.encode().into_bytes());
    set_environment(&mut environment, b"TIZENFORGE_LOADER_ARGS", encode_arguments(&spec.arguments).into_bytes());
    set_environment(&mut environment, b"TIZENFORGE_LOADER_LIBRARY", spec.library.as_bytes().to_vec());
    set_environment(&mut environment, b"TIZENFORGE_LOADER_BASE_DIR", spec.package_root.as_os_str().as_bytes().to_vec());
    set_environment(&mut environment, b"TIZENFORGE_LOADER_DATA_DIR", spec.data_dir.as_os_str().as_bytes().to_vec());
    set_environment(&mut environment, b"TIZENFORGE_LOADER_CONFIRM_FD", confirm_fd.to_string().into_bytes());
    set_environment(&mut environment, b"TIZENFORGE_LOADER_OWNER_PID", spec.owner_pid.to_string().into_bytes());
    if !has_environment(&environment, b"XDG_RUNTIME_DIR") {
        set_environment(&mut environment, b"XDG_RUNTIME_DIR", b"/run".to_vec());
    }
    if !has_environment(&environment, b"LD_LIBRARY_PATH") {
        set_environment(&mut environment, b"LD_LIBRARY_PATH", b"/usr/lib".to_vec());
    }
    if !has_environment(&environment, b"AUL_APPID") {
        set_environment(&mut environment, b"AUL_APPID", spec.package.as_bytes().to_vec());
    }
    if !has_environment(&environment, b"AUL_PKGID") {
        set_environment(&mut environment, b"AUL_PKGID", spec.package.as_bytes().to_vec());
    }
    if !has_environment(&environment, b"AUL_ROOT_PATH") {
        set_environment(&mut environment, b"AUL_ROOT_PATH", spec.package_root.as_os_str().as_bytes().to_vec());
    }
    let mut encoded = Vec::with_capacity(environment.len());
    for (name, value) in environment {
        if name.is_empty() || name.contains(&b'=') || name.contains(&0) || value.contains(&0) {
            return Err("the switch environment has an invalid entry".to_string());
        }
        let mut entry = name;
        entry.push(b'=');
        entry.extend_from_slice(&value);
        if entry.len() > 120_000 {
            return Err("a switch environment entry is too long".to_string());
        }
        encoded.push(entry);
    }
    Ok(encoded)
}

fn has_environment(environment: &[(Vec<u8>, Vec<u8>)], name: &[u8]) -> bool {
    environment.iter().any(|(key, _)| key == name)
}

fn set_environment(environment: &mut Vec<(Vec<u8>, Vec<u8>)>, name: &[u8], value: Vec<u8>) {
    if let Some(entry) = environment.iter_mut().find(|(key, _)| key == name) {
        entry.1 = value;
    } else {
        environment.push((name.to_vec(), value));
    }
}

/// Encodes arguments as base64 of length-prefixed byte strings.
pub fn encode_arguments(arguments: &[Vec<u8>]) -> String {
    let mut buffer = Vec::new();
    for argument in arguments {
        buffer.extend_from_slice(&(argument.len() as u32).to_le_bytes());
        buffer.extend_from_slice(argument);
    }
    STANDARD.encode(buffer)
}

fn open_high(path: &CString, flags: c_int, mode: u32) -> Result<c_int, String> {
    // SAFETY: path is a valid C string, and open has no other precondition.
    let fd = unsafe { libc::open(path.as_ptr(), flags, mode as libc::c_uint) };
    if fd < 0 {
        return Err(format!("cannot open {}: {}", path.to_string_lossy(), std::io::Error::last_os_error()));
    }
    raise_descriptor(fd)
}

fn raise_descriptor(fd: c_int) -> Result<c_int, String> {
    if fd >= 3 {
        return Ok(fd);
    }
    // SAFETY: fcntl with F_DUPFD_CLOEXEC reads only the fd and the minimum number.
    let higher = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3) };
    // SAFETY: the close releases the low duplicate.
    unsafe { libc::close(fd) };
    if higher < 0 {
        return Err(format!("cannot raise a switch descriptor: {}", std::io::Error::last_os_error()));
    }
    if higher < 3 {
        // SAFETY: the descriptor is owned by this process.
        unsafe { libc::close(higher) };
        return Err("the switch cannot get a descriptor above two".to_string());
    }
    Ok(higher)
}

fn open_descriptors() -> Vec<c_int> {
    let mut descriptors = Vec::new();
    if let Ok(entries) = fs::read_dir("/proc/self/fd") {
        for entry in entries.flatten() {
            if let Ok(fd) = entry.file_name().to_string_lossy().parse::<c_int>()
                && fd > 2
            {
                descriptors.push(fd);
            }
        }
    }
    descriptors
}

fn close_descriptors(descriptors: &[c_int]) {
    for &fd in descriptors {
        // SAFETY: best-effort close of a descriptor that this process owns or has closed.
        unsafe { libc::close(fd) };
    }
}

fn read_until_eof(fd: c_int, timeout: Duration) -> Result<Vec<u8>, String> {
    let deadline = Instant::now() + timeout;
    let mut output = Vec::new();
    let mut buffer = [0u8; 64];
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            // SAFETY: the descriptor is owned by this process.
            unsafe { libc::close(fd) };
            return Err("the switch child did not start in time".to_string());
        }
        let mut poll = libc::pollfd { fd, events: libc::POLLIN | libc::POLLHUP, revents: 0 };
        let millis = remaining.as_millis().min(i32::MAX as u128) as c_int;
        // SAFETY: poll points to one valid pollfd.
        let ready = unsafe { libc::poll(&mut poll, 1, millis) };
        if ready < 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            // SAFETY: the descriptor is owned by this process.
            unsafe { libc::close(fd) };
            return Err(format!("cannot wait for the switch child: {error}"));
        }
        if ready == 0 {
            continue;
        }
        // SAFETY: buffer is valid writable memory.
        let count = unsafe { libc::read(fd, buffer.as_mut_ptr() as *mut c_void, buffer.len()) };
        if count < 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            // SAFETY: the descriptor is owned by this process.
            unsafe { libc::close(fd) };
            return Err(format!("cannot read the switch report: {error}"));
        }
        if count == 0 {
            break;
        }
        output.extend_from_slice(&buffer[..count as usize]);
    }
    // SAFETY: the descriptor is owned by this process.
    unsafe { libc::close(fd) };
    Ok(output)
}

fn reap(pid: libc::pid_t) {
    let mut status = 0;
    // SAFETY: status is valid memory and pid is a direct child.
    unsafe {
        libc::kill(pid, libc::SIGKILL);
        libc::waitpid(pid, &mut status, 0);
    }
}

fn describe_status(status: libc::c_int) -> String {
    if libc::WIFEXITED(status) {
        format!("exit status {}", libc::WEXITSTATUS(status))
    } else if libc::WIFSIGNALED(status) {
        format!("signal {}", libc::WTERMSIG(status))
    } else {
        format!("wait status {status}")
    }
}

fn stop(pid: libc::pid_t) -> libc::c_int {
    // SAFETY: the child is in its own session, so the group has the child pid.
    unsafe {
        libc::kill(-pid, libc::SIGKILL);
        libc::kill(pid, libc::SIGKILL);
        let mut status = 0;
        libc::waitpid(pid, &mut status, 0);
        status
    }
}

fn stage_name(stage: u32) -> &'static str {
    match stage {
        STAGE_DUP => "standard descriptors",
        STAGE_SETSID => "setsid",
        STAGE_SETNS => "mount namespace",
        STAGE_SMACK_OPEN => "Smack label open",
        STAGE_SMACK_WRITE => "Smack label write",
        STAGE_SETGROUPS => "setgroups",
        STAGE_SETGID => "setgid",
        STAGE_BOUNDING => "bounding set",
        STAGE_AMBIENT_CLEAR => "ambient clear",
        STAGE_KEEPCAPS => "keep capabilities",
        STAGE_CAPSET_A => "capability inheritable set",
        STAGE_SETUID => "setuid",
        STAGE_CAPSET_B => "capability sets",
        STAGE_CAPSET => "capability sets",
        STAGE_AMBIENT_RAISE => "ambient raise",
        STAGE_NNP => "no new privileges",
        STAGE_EXEC => "execve",
        STAGE_CONFIRM_FD => "confirmation descriptor",
        _ => "unknown stage",
    }
}

unsafe fn fail(pipe_w: c_int, stage: u32) -> ! {
    // SAFETY: errno location is valid for this thread and write takes a valid stack buffer.
    let errno = unsafe { *libc::__errno_location() } as u32;
    let mut report = [0u8; 8];
    report[..4].copy_from_slice(&stage.to_le_bytes());
    report[4..].copy_from_slice(&errno.to_le_bytes());
    // SAFETY: the write syscall reads the 8-byte report from the stack.
    unsafe { libc::syscall(libc::SYS_write, pipe_w as usize, report.as_ptr() as usize, 8usize) };
    // SAFETY: the process ends here.
    unsafe { libc::syscall(libc::SYS_exit_group, 127usize) };
    loop {
        // SAFETY: pause has no arguments and suspends the failed child.
        unsafe { libc::pause() };
    }
}

unsafe fn check(result: libc::c_long, pipe_w: c_int, stage: u32) {
    if result < 0 {
        // SAFETY: fail never returns.
        unsafe { fail(pipe_w, stage) }
    }
}

unsafe fn capset_to(pipe_w: c_int, stage: u32, inheritable: u64, permitted: u64, effective: u64) {
    let header = CapHeader { version: CAP_VERSION_3, pid: 0 };
    let data = [
        CapData { effective: effective as u32, permitted: permitted as u32, inheritable: inheritable as u32 },
        CapData { effective: (effective >> 32) as u32, permitted: (permitted >> 32) as u32, inheritable: (inheritable >> 32) as u32 },
    ];
    // SAFETY: header and data are valid stack values for the capset syscall.
    let result = unsafe { libc::syscall(libc::SYS_capset, &header as *const CapHeader as usize, data.as_ptr() as usize) };
    // SAFETY: check ends the child on failure.
    unsafe { check(result, pipe_w, stage) };
}

unsafe fn child(prepared: &Prepared<'_>) -> ! {
    let pipe_w = prepared.pipe_w;
    for target in 0..2 {
        // SAFETY: dup3 replaces a standard descriptor with the null descriptor.
        let result = unsafe { libc::syscall(libc::SYS_dup3, prepared.devnull_fd as usize, target as usize, 0usize) };
        // SAFETY: check ends the child on failure.
        unsafe { check(result, pipe_w, STAGE_DUP) };
    }
    for &fd in prepared.close_fds {
        if fd == pipe_w || fd == prepared.mnt_fd || fd == prepared.confirm_w || fd <= 2 {
            continue;
        }
        // SAFETY: the close of an inherited descriptor has no other effect.
        unsafe {
            libc::syscall(libc::SYS_close, fd as usize);
        }
    }
    let result = unsafe { libc::fcntl(prepared.confirm_w, libc::F_SETFD, 0) };
    // SAFETY: check ends the child on failure.
    unsafe { check(result as libc::c_long, pipe_w, STAGE_CONFIRM_FD) };
    // SAFETY: the child calls setsid before it has children, so it can become a session leader.
    let result = unsafe { libc::syscall(libc::SYS_setsid) };
    // SAFETY: check ends the child on failure.
    unsafe { check(result, pipe_w, STAGE_SETSID) };
    // SAFETY: the mount namespace descriptor is open and the child has CAP_SYS_ADMIN.
    let result = unsafe { libc::syscall(libc::SYS_setns, prepared.mnt_fd as usize, libc::CLONE_NEWNS as usize) };
    // SAFETY: check ends the child on failure.
    unsafe { check(result, pipe_w, STAGE_SETNS) };
    // SAFETY: the descriptor is no longer needed after setns.
    unsafe {
        libc::syscall(libc::SYS_close, prepared.mnt_fd as usize);
    }
    // SAFETY: the path is a NUL-terminated constant.
    let fd = unsafe {
        libc::syscall(
            libc::SYS_openat,
            libc::AT_FDCWD as usize,
            ATTR_CURRENT.as_ptr() as usize,
            (libc::O_WRONLY | libc::O_CLOEXEC) as usize,
            0usize,
        )
    };
    if fd < 0 {
        // SAFETY: fail never returns.
        unsafe { fail(pipe_w, STAGE_SMACK_OPEN) };
    }
    let attr_fd = fd as c_int;
    let mut written = 0usize;
    while written < prepared.smack.len() {
        // SAFETY: the write reads the remaining label bytes.
        let result = unsafe {
            libc::syscall(libc::SYS_write, attr_fd as usize, prepared.smack[written..].as_ptr() as usize, prepared.smack.len() - written)
        };
        if result < 0 {
            // SAFETY: fail never returns.
            unsafe { fail(pipe_w, STAGE_SMACK_WRITE) };
        }
        written += result as usize;
    }
    // SAFETY: the attribute descriptor is no longer needed.
    unsafe {
        libc::syscall(libc::SYS_close, attr_fd as usize);
    }
    let groups = if prepared.groups.is_empty() { 0usize } else { prepared.groups.as_ptr() as usize };
    // SAFETY: groups is a valid group array.
    let result = unsafe { libc::syscall(SYS_SETGROUPS, prepared.groups.len(), groups) };
    // SAFETY: check ends the child on failure.
    unsafe { check(result, pipe_w, STAGE_SETGROUPS) };
    // SAFETY: setresgid changes the child credentials.
    let result = unsafe { libc::syscall(SYS_SETRESGID, prepared.gid as usize, prepared.gid as usize, prepared.gid as usize) };
    // SAFETY: check ends the child on failure.
    unsafe { check(result, pipe_w, STAGE_SETGID) };
    for bit in 0..38u32 {
        if prepared.cap_bounding & (1u64 << bit) == 0 {
            // SAFETY: prctl drops a capability from the bounding set of the child.
            let result = unsafe { libc::syscall(libc::SYS_prctl, PR_CAPBSET_DROP, bit as usize, 0usize, 0usize, 0usize) };
            // SAFETY: check ends the child on failure.
            unsafe { check(result, pipe_w, STAGE_BOUNDING) };
        }
    }
    // SAFETY: the child clears its ambient set before the credential change.
    let result = unsafe { libc::syscall(libc::SYS_prctl, PR_CAP_AMBIENT, PR_CAP_AMBIENT_CLEAR_ALL, 0usize, 0usize, 0usize) };
    // SAFETY: check ends the child on failure.
    unsafe { check(result, pipe_w, STAGE_AMBIENT_CLEAR) };
    if prepared.uid != 0 {
        // SAFETY: keep capabilities preserves the permitted set across the uid change.
        let result = unsafe { libc::syscall(libc::SYS_prctl, PR_SET_KEEPCAPS, 1usize, 0usize, 0usize, 0usize) };
        // SAFETY: check ends the child on failure.
        unsafe { check(result, pipe_w, STAGE_KEEPCAPS) };
        // SAFETY: the child sets its inheritable set while it has CAP_SETPCAP effective.
        unsafe { capset_to(pipe_w, STAGE_CAPSET_A, prepared.cap_inheritable, ALL_CAPABILITIES, ALL_CAPABILITIES) };
        // SAFETY: setresuid changes the child credentials.
        let result = unsafe { libc::syscall(SYS_SETRESUID, prepared.uid as usize, prepared.uid as usize, prepared.uid as usize) };
        // SAFETY: check ends the child on failure.
        unsafe { check(result, pipe_w, STAGE_SETUID) };
        // SAFETY: the child lowers its capability sets to the requested context.
        unsafe { capset_to(pipe_w, STAGE_CAPSET_B, prepared.cap_inheritable, prepared.cap_permitted, prepared.cap_effective) };
    } else {
        // SAFETY: setresuid normalizes the root credentials.
        let result = unsafe { libc::syscall(SYS_SETRESUID, 0usize, 0usize, 0usize) };
        // SAFETY: check ends the child on failure.
        unsafe { check(result, pipe_w, STAGE_SETUID) };
        // SAFETY: the child sets its capability sets to the requested context.
        unsafe { capset_to(pipe_w, STAGE_CAPSET, prepared.cap_inheritable, prepared.cap_permitted, prepared.cap_effective) };
    }
    for bit in 0..38u32 {
        if prepared.cap_ambient & (1u64 << bit) != 0 {
            // SAFETY: prctl raises one ambient capability of the child.
            let result = unsafe { libc::syscall(libc::SYS_prctl, PR_CAP_AMBIENT, PR_CAP_AMBIENT_RAISE, bit as usize, 0usize, 0usize) };
            // SAFETY: check ends the child on failure.
            unsafe { check(result, pipe_w, STAGE_AMBIENT_RAISE) };
        }
    }
    if prepared.no_new_privs {
        // SAFETY: prctl sets the no_new_privs flag of the child.
        let result = unsafe { libc::syscall(libc::SYS_prctl, PR_SET_NO_NEW_PRIVS, 1usize, 0usize, 0usize, 0usize) };
        // SAFETY: check ends the child on failure.
        unsafe { check(result, pipe_w, STAGE_NNP) };
    }
    // SAFETY: the prepared executable path, argument vector and environment are valid arrays.
    unsafe { libc::syscall(libc::SYS_execve, prepared.executable as usize, prepared.argv as usize, prepared.env as usize) };
    // SAFETY: fail never returns.
    unsafe { fail(pipe_w, STAGE_EXEC) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;

    #[test]
    fn arguments_encode_with_lengths() {
        let encoded = encode_arguments(&[b"one".to_vec(), Vec::new(), b"two".to_vec()]);
        let decoded = STANDARD.decode(encoded).unwrap();
        let mut parts = Vec::new();
        let mut offset = 0;
        while offset < decoded.len() {
            let length = u32::from_le_bytes([decoded[offset], decoded[offset + 1], decoded[offset + 2], decoded[offset + 3]]) as usize;
            offset += 4;
            parts.push(decoded[offset..offset + length].to_vec());
            offset += length;
        }
        assert_eq!(parts, vec![b"one".to_vec(), Vec::new(), b"two".to_vec()]);
        assert_eq!(encode_arguments(&[]), "");
    }

    #[test]
    fn environment_keeps_app_values_and_adds_markers() {
        let spec = Spec {
            host_dll: "/opt/usr/apps/org.example.sshd/bin/TizenForge.Loader.dll".into(),
            package: "org.example.sshd".into(),
            package_root: "/opt/usr/apps/org.example.sshd".into(),
            data_dir: "/home/owner/apps_rw/org.example.sshd/data".into(),
            library: "libtizenforge_sshd.so".into(),
            context: "root".into(),
            token: "ab".into(),
            owner_pid: 4321,
            arguments: vec![b"--flag".to_vec()],
            environment: vec![
                (b"PATH".to_vec(), b"/usr/bin".to_vec()),
                (b"AUL_APPID".to_vec(), b"org.example.sshd".to_vec()),
                (b"AUL_LISTEN_FD".to_vec(), b"31".to_vec()),
                (b"TIZENFORGE_LOADER_CONTEXT".to_vec(), b"root".to_vec()),
            ],
        };
        let context = Context {
            uid: 0,
            gid: 0,
            groups: Vec::new(),
            group_gids: Vec::new(),
            cap_inheritable: 0,
            cap_permitted: ALL_CAPABILITIES,
            cap_effective: ALL_CAPABILITIES,
            cap_bounding: ALL_CAPABILITIES,
            cap_ambient: 0,
            no_new_privs: false,
            smack: "User".to_string(),
        };
        let expected = context.expected();
        let environment = build_environment(&spec, &expected, 7).unwrap();
        let has = |name: &[u8]| environment.iter().any(|entry| entry.starts_with(name) && entry.get(name.len()) == Some(&b'='));
        assert!(has(b"PATH"));
        assert!(has(b"AUL_APPID"));
        assert!(has(b"AUL_PKGID"));
        assert!(has(b"AUL_ROOT_PATH"));
        assert!(has(b"XDG_RUNTIME_DIR"));
        assert!(has(b"LD_LIBRARY_PATH"));
        assert!(environment.contains(&b"TIZENFORGE_LOADER_CONFIRM_FD=7".to_vec()));
        assert!(environment.contains(&b"TIZENFORGE_LOADER_OWNER_PID=4321".to_vec()));
        assert!(has(b"TIZENFORGE_LOADER_APPLIED"));
        assert!(has(b"TIZENFORGE_LOADER_ARGS"));
        assert!(has(b"TIZENFORGE_LOADER_LIBRARY"));
        assert!(has(b"TIZENFORGE_LOADER_BASE_DIR"));
        assert!(has(b"TIZENFORGE_LOADER_DATA_DIR"));
        assert!(!has(b"AUL_LISTEN_FD"));
        assert!(!environment.iter().any(|entry| entry == b"TIZENFORGE_LOADER_CONTEXT=root"));
        assert!(!has(b"AUL_PID"));
    }
}
