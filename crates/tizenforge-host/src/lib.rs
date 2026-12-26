//! The native host of TizenForge apps on Tizen 3.
//!
//! The host starts the app library with the TV glibc and gives it the same [`Host`] interface as the .NET host
//! and the ELF loader of Tizen 4 and newer. It also builds as the executable `tfhost`, which the root switch uses.

mod identity;
mod manifest;
mod trace;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use identity::identity_matches;
use std::ffi::{CStr, CString, OsStr, OsString, c_char, c_int, c_void};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use trace::Trace;

/// The loader interface version.
pub const ABI: u32 = 1;

const USAGE: &str = "usage: tfhost [--library LIBRARY | --appid APPID] [--base-dir DIR] [--data-dir DIR] [--context CONTEXT] [-- ARGS...]\n       tfhost (started by Tizen, reads AUL_APPID)";
const LIBRARY_KEY: &str = "tizenforge.loader.library";
const CONTEXT_KEY: &str = "tizenforge.loader.context";
const TRACE_KEY: &str = "tizenforge.loader.trace";
const APP_LIBRARY_VARIABLE: &str = "TIZENFORGE_LOADER_APP_LIBRARY";
const CONTEXT_VARIABLE: &str = "TIZENFORGE_LOADER_CONTEXT";
const APPLIED_VARIABLE: &str = "TIZENFORGE_LOADER_APPLIED";
const ARGUMENTS_VARIABLE: &str = "TIZENFORGE_LOADER_ARGS";
const LIBRARY_VARIABLE: &str = "TIZENFORGE_LOADER_LIBRARY";
const BASE_VARIABLE: &str = "TIZENFORGE_LOADER_BASE_DIR";
const DATA_VARIABLE: &str = "TIZENFORGE_LOADER_DATA_DIR";
const CONFIRM_VARIABLE: &str = "TIZENFORGE_LOADER_CONFIRM_FD";
const OWNER_VARIABLE: &str = "TIZENFORGE_LOADER_OWNER_PID";
const SWITCH_VARIABLES: [&str; 9] = [
    APPLIED_VARIABLE,
    ARGUMENTS_VARIABLE,
    LIBRARY_VARIABLE,
    BASE_VARIABLE,
    DATA_VARIABLE,
    CONFIRM_VARIABLE,
    OWNER_VARIABLE,
    APP_LIBRARY_VARIABLE,
    CONTEXT_VARIABLE,
];
const LOG_FILE: &str = "tizenforge-loader.log";
const ROOT_LIBRARY: &[u8] = b"libtfroot.so";
const RTLD_LAZY: c_int = 1;
const RTLD_GLOBAL: c_int = 0x100;
const PIDFD_OPEN: libc::c_long = 434;
const PR_GET_NO_NEW_PRIVS: c_int = 39;
const END_TIMEOUT: Duration = Duration::from_millis(6000);
const LOWEST_LOG_FD: c_int = 512;

#[repr(C)]
struct DlInfo {
    dli_fname: *const c_char,
    dli_fbase: *mut c_void,
    dli_sname: *const c_char,
    dli_saddr: *mut c_void,
}

#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlerror() -> *mut c_char;
    fn dladdr(address: *const c_void, information: *mut DlInfo) -> c_int;
}

/// The interface that the host gives to `tizenforge_app_main`.
#[repr(C)]
pub struct Host {
    pub abi: u32,
    pub argc: c_int,
    pub argv: *const *const c_char,
    pub data_dir: *const c_char,
    pub app_dir: *const c_char,
    pub package: *const c_char,
}

type EntryFn = unsafe extern "C" fn(*const Host) -> c_int;

/// Runs the host with the program name and the process arguments after it.
pub fn run_args(program: &[u8], arguments: &[Vec<u8>]) -> c_int {
    if is_command(arguments) { run_command(program, arguments) } else { run_tizen_app(program, arguments) }
}

fn is_command(arguments: &[Vec<u8>]) -> bool {
    let Some(first) = arguments.first() else {
        return false;
    };
    matches!(first.as_slice(), b"--library" | b"--appid" | b"--base-dir" | b"--data-dir" | b"--context" | b"--help" | b"-h" | b"--")
}

fn error(message: &str) -> c_int {
    eprintln!("tizenforge loader: {message}");
    eprintln!("{USAGE}");
    2
}

fn env_bytes(name: &str) -> Option<Vec<u8>> {
    std::env::var_os(name).map(OsStringExt::into_vec)
}

fn env_text(name: &str) -> Option<String> {
    env_bytes(name).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

fn env_nonempty(name: &str) -> Option<Vec<u8>> {
    env_bytes(name).filter(|value| !value.is_empty())
}

fn set_env(name: &str, value: &[u8]) -> Result<(), String> {
    let name_c = CString::new(name).map_err(|_| "the environment name contains NUL".to_string())?;
    let value_c = CString::new(value).map_err(|_| "the environment value contains NUL".to_string())?;
    // SAFETY: both pointers are valid NUL-terminated strings.
    if unsafe { libc::setenv(name_c.as_ptr(), value_c.as_ptr(), 1) } != 0 {
        return Err(format!("cannot set {name}: {}", std::io::Error::last_os_error()));
    }
    Ok(())
}

fn unset_env(name: &str) {
    if let Ok(name_c) = CString::new(name) {
        // SAFETY: the name is a valid NUL-terminated string.
        unsafe { libc::unsetenv(name_c.as_ptr()) };
    }
}

fn clear_switch_variables() {
    for name in SWITCH_VARIABLES {
        unset_env(name);
    }
}

fn run_command(program: &[u8], arguments: &[Vec<u8>]) -> c_int {
    let command = match parse_command(arguments) {
        Ok(command) => command,
        Err(message) => return error(&message),
    };
    let Command::Run { mut library, app_id, base_dir, data_dir, mut context, forwarded } = command else {
        println!("{USAGE}");
        return 0;
    };
    let base_path = full_path(&base_dir);
    let data_path = data_dir.as_deref().map(full_path).unwrap_or_else(|| base_path.clone());
    if let Some(app_id) = app_id.filter(|value| !value.is_empty()) {
        let app_text = String::from_utf8_lossy(&app_id);
        let Some(manifest_path) = find_manifest(&[Some(base_path.as_path())]) else {
            return error(&format!("tizen-manifest.xml is missing in {}", base_path.display()));
        };
        let manifest_text = match fs::read_to_string(&manifest_path) {
            Ok(text) => text,
            Err(read_error) => return error(&format!("cannot read {}: {read_error}", manifest_path.display())),
        };
        let Some(found) = manifest::lookup_metadata(&manifest_text, &app_text, LIBRARY_KEY) else {
            return error(&format!("the manifest has no library for app {app_text}"));
        };
        library = Some(found.into_bytes());
        if context.is_none() {
            context = manifest::lookup_metadata(&manifest_text, &app_text, CONTEXT_KEY).map(String::into_bytes);
        }
    }
    let Some(library) = library else {
        return error("give one of --library and --appid");
    };
    let owner = is_owner(context.as_deref());
    if owner {
        run_library(&base_path, &data_path, &library, &forwarded, program, None)
    } else {
        run_escalation(&base_path, &data_path, &library, context.as_deref().unwrap_or_default(), &forwarded, program, None)
    }
}

#[derive(Debug)]
enum Command {
    Help,
    Run {
        library: Option<Vec<u8>>,
        app_id: Option<Vec<u8>>,
        base_dir: PathBuf,
        data_dir: Option<PathBuf>,
        context: Option<Vec<u8>>,
        forwarded: Vec<Vec<u8>>,
    },
}

fn parse_command(arguments: &[Vec<u8>]) -> Result<Command, String> {
    let mut library = None;
    let mut app_id = None;
    let mut base_dir = host_binary_dir();
    let mut data_dir = None;
    let mut context = None;
    let mut forwarded = Vec::new();
    let mut index = 0;
    while index < arguments.len() {
        let argument = &arguments[index];
        if argument == b"--" {
            forwarded.extend_from_slice(&arguments[index + 1..]);
            break;
        }
        if argument == b"--help" || argument == b"-h" {
            return Ok(Command::Help);
        }
        let known = matches!(argument.as_slice(), b"--library" | b"--appid" | b"--base-dir" | b"--data-dir" | b"--context");
        if !known {
            return Err(format!("unknown argument: {}", String::from_utf8_lossy(argument)));
        }
        if index + 1 >= arguments.len() {
            return Err(format!("{} needs a value", String::from_utf8_lossy(argument)));
        }
        let value = arguments[index + 1].clone();
        index += 2;
        match argument.as_slice() {
            b"--library" => library = Some(value),
            b"--appid" => app_id = Some(value),
            b"--base-dir" => base_dir = PathBuf::from(OsString::from_vec(value)),
            b"--data-dir" => data_dir = Some(PathBuf::from(OsString::from_vec(value))),
            _ => context = Some(value),
        }
    }
    let library_missing = library.as_deref().is_none_or(<[u8]>::is_empty);
    let app_id_missing = app_id.as_deref().is_none_or(<[u8]>::is_empty);
    if library_missing == app_id_missing {
        return Err("give one of --library and --appid".to_string());
    }
    Ok(Command::Run { library, app_id, base_dir, data_dir, context, forwarded })
}

fn is_owner(context: Option<&[u8]>) -> bool {
    match context {
        None => true,
        Some(value) => value.is_empty() || value == b"owner",
    }
}

fn run_tizen_app(program: &[u8], arguments: &[Vec<u8>]) -> c_int {
    if let Some(applied) = env_nonempty(APPLIED_VARIABLE) {
        return run_applied(&applied, program);
    }
    let Some(app_id) = env_nonempty("AUL_APPID") else {
        return error("no command arguments and AUL_APPID is not set");
    };
    let app_text = String::from_utf8_lossy(&app_id);
    let host_root = package_root_from_host();
    let env_root = env_nonempty("AUL_ROOT_PATH").map(|bytes| resolve_root(PathBuf::from(OsString::from_vec(bytes))));
    let root = match (&host_root, &env_root) {
        (Some(host), Some(environment)) if !host.join("res/app").is_dir() && environment.join("res/app").is_dir() => environment.clone(),
        (Some(host), _) => host.clone(),
        (None, Some(environment)) => environment.clone(),
        (None, None) => return error("tizen-manifest.xml is missing"),
    };
    let Some(manifest_path) = find_manifest(&[host_root.as_deref(), env_root.as_deref()]) else {
        return error("tizen-manifest.xml is missing");
    };
    let manifest_text = match fs::read_to_string(&manifest_path) {
        Ok(text) => text,
        Err(read_error) => return error(&format!("cannot read {}: {read_error}", manifest_path.display())),
    };
    let Some(library) = manifest::lookup_metadata(&manifest_text, &app_text, LIBRARY_KEY) else {
        return error(&format!("the manifest has no library for app {app_text}"));
    };
    let trace = manifest::lookup_metadata(&manifest_text, &app_text, TRACE_KEY).and_then(|request| Trace::open(Path::new(&request)));
    if let Some(trace) = &trace {
        trace.step("dotnet");
    }
    let context = manifest::lookup_metadata(&manifest_text, &app_text, CONTEXT_KEY);
    let data_dir = tizen_data_dir(&root);
    if is_owner(context.as_deref().map(str::as_bytes)) {
        run_library(&root, &data_dir, library.as_bytes(), arguments, program, trace.as_ref())
    } else {
        run_escalation(
            &root,
            &data_dir,
            library.as_bytes(),
            context.as_deref().unwrap_or_default().as_bytes(),
            arguments,
            program,
            trace.as_ref(),
        )
    }
}

fn run_escalation(
    root: &Path,
    data_dir: &Path,
    library: &[u8],
    context: &[u8],
    arguments: &[Vec<u8>],
    program: &[u8],
    trace: Option<&Trace>,
) -> c_int {
    if let Err(message) = set_env(APP_LIBRARY_VARIABLE, library).and_then(|()| set_env(CONTEXT_VARIABLE, context)) {
        return error(&message);
    }
    run_library(root, data_dir, ROOT_LIBRARY, arguments, program, trace)
}

fn run_applied(expected: &[u8], program: &[u8]) -> c_int {
    let library = env_nonempty(LIBRARY_VARIABLE);
    let base_dir = env_nonempty(BASE_VARIABLE);
    let data_dir = env_nonempty(DATA_VARIABLE);
    let error_data = data_dir.as_deref().map(|bytes| PathBuf::from(OsString::from_vec(bytes.to_vec())));
    let (Some(library), Some(base_dir), Some(data_dir)) = (library, base_dir, data_dir) else {
        return applied_error(error_data.as_deref(), "the switch marker is incomplete");
    };
    let encoded = env_bytes(ARGUMENTS_VARIABLE).unwrap_or_default();
    let Some(arguments) = decode_arguments(&String::from_utf8_lossy(&encoded)) else {
        return applied_error(error_data.as_deref(), "the switch arguments are invalid");
    };
    let owner_text = env_text(OWNER_VARIABLE).unwrap_or_default();
    let Some(owner_pid) = parse_owner_pid(&owner_text) else {
        return applied_error(error_data.as_deref(), "the switch marker has no valid owner process id");
    };
    let status = match fs::read_to_string("/proc/self/status") {
        Ok(status) => status,
        Err(read_error) => {
            return applied_error(
                error_data.as_deref(),
                &format!("the process identity is invalid: cannot read the process status: {read_error}"),
            );
        }
    };
    let smack = match fs::read_to_string("/proc/self/attr/current") {
        Ok(smack) => smack,
        Err(read_error) => {
            return applied_error(
                error_data.as_deref(),
                &format!("the process identity is invalid: cannot read the Smack label: {read_error}"),
            );
        }
    };
    if let Err(reason) = identity_matches(&String::from_utf8_lossy(expected), &status, &smack, query_no_new_privs) {
        return applied_error(error_data.as_deref(), &format!("the process identity is invalid: {reason}"));
    }
    if let Err(reason) = confirm_applied() {
        return applied_error(error_data.as_deref(), &reason);
    }
    clear_switch_variables();
    start_owner_watchdog(owner_pid);
    let base_path = full_path(Path::new(OsStr::from_bytes(&base_dir)));
    let data_path = full_path(Path::new(OsStr::from_bytes(&data_dir)));
    run_library(&base_path, &data_path, &library, &arguments, program, None)
}

fn query_no_new_privs() -> Option<u8> {
    // SAFETY: prctl with PR_GET_NO_NEW_PRIVS reads the flag of the current process and has no other precondition.
    let result = unsafe { libc::prctl(PR_GET_NO_NEW_PRIVS, 0, 0, 0, 0) };
    if result >= 0 { Some(result as u8) } else { None }
}

fn parse_owner_pid(text: &str) -> Option<i32> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value = text.parse::<i32>().ok()?;
    (value > 0).then_some(value)
}

fn confirm_applied() -> Result<(), String> {
    let text = env_text(CONFIRM_VARIABLE).unwrap_or_default();
    if text.is_empty() {
        return Ok(());
    }
    let valid = text.bytes().all(|byte| byte.is_ascii_digit());
    let fd = if valid { text.parse::<i32>().ok() } else { None };
    let Some(fd) = fd.filter(|fd| *fd >= 3) else {
        return Err("the confirmation descriptor is invalid".to_string());
    };
    let data = [1u8];
    // SAFETY: the descriptor is the confirmation pipe that the switch gave to this process.
    let count = unsafe { libc::write(fd, data.as_ptr() as *const c_void, 1) };
    let write_error = std::io::Error::last_os_error();
    // SAFETY: this process owns the confirmation descriptor.
    unsafe { libc::close(fd) };
    if count != 1 {
        return Err(format!("cannot write the confirmation: {write_error}"));
    }
    Ok(())
}

fn start_owner_watchdog(owner_pid: i32) {
    let _ = std::thread::Builder::new().name("owner-watchdog".to_string()).spawn(move || {
        // A kernel before 5.3 has no pidfd, and the owner can end before this thread starts.
        if !wait_for_end(owner_pid) {
            while process_alive(owner_pid) {
                std::thread::sleep(Duration::from_millis(250));
            }
        }
        // SAFETY: kill with the pid of this process sends SIGTERM to this process.
        unsafe { libc::kill(libc::getpid(), libc::SIGTERM) };
        std::thread::sleep(END_TIMEOUT);
        // SAFETY: the app did not end after the signal, so the host ends the process.
        unsafe { libc::_exit(0) };
    });
}

fn wait_for_end(pid: i32) -> bool {
    // SAFETY: pidfd_open takes two numbers and has no preconditions.
    let fd = unsafe { libc::syscall(PIDFD_OPEN, pid as libc::c_long, 0 as libc::c_long) };
    if fd < 0 {
        return false;
    }
    let fd = fd as c_int;
    let mut poll = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
    let result = loop {
        // SAFETY: poll points to one valid pollfd.
        let result = unsafe { libc::poll(&mut poll, 1, -1) };
        if result < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
            continue;
        }
        break result;
    };
    // SAFETY: the descriptor belongs to this process.
    unsafe { libc::close(fd) };
    result > 0
}

fn process_alive(pid: i32) -> bool {
    // SAFETY: kill with signal 0 only checks whether the process exists.
    if unsafe { libc::kill(pid, 0) } != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
        return false;
    }
    if let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat"))
        && let Some(end) = stat.rfind(')')
        && let Some(state) = stat.as_bytes().get(end + 2)
        && matches!(state, b'Z' | b'X')
    {
        return false;
    }
    true
}

fn decode_arguments(encoded: &str) -> Option<Vec<Vec<u8>>> {
    if encoded.is_empty() {
        return Some(Vec::new());
    }
    let data = STANDARD.decode(encoded).ok()?;
    let mut arguments = Vec::new();
    let mut offset = 0;
    while offset < data.len() {
        if offset + 4 > data.len() {
            return None;
        }
        let length = u32::from_le_bytes([data[offset], data[offset + 1], data[offset + 2], data[offset + 3]]) as usize;
        offset += 4;
        if length > data.len() - offset {
            return None;
        }
        arguments.push(data[offset..offset + length].to_vec());
        offset += length;
    }
    Some(arguments)
}

fn applied_error(data_dir: Option<&Path>, message: &str) -> c_int {
    let text = format!("tizenforge loader: {message}");
    eprintln!("{text}");
    let directory = match data_dir {
        Some(path) if !path.as_os_str().is_empty() => path.to_path_buf(),
        _ => PathBuf::from("/tmp"),
    };
    let _ = fs::create_dir_all(&directory);
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(directory.join(LOG_FILE)) {
        let _ = writeln!(file, "{text}");
    }
    2
}

fn run_library(root: &Path, data_dir: &Path, library: &[u8], arguments: &[Vec<u8>], program: &[u8], trace: Option<&Trace>) -> c_int {
    if let Err(create_error) = fs::create_dir_all(data_dir) {
        let message = format!("cannot create {}: {create_error}", data_dir.display());
        if let Some(trace) = trace {
            trace.step(&format!("error.{message}"));
        }
        eprintln!("tizenforge loader: {message}");
        return 1;
    }
    let log = HostLog::open(data_dir);
    let package = root.file_name().map(OsStr::as_bytes).unwrap_or_default();
    log.write(&format!("host: start package={} library={}", String::from_utf8_lossy(package), String::from_utf8_lossy(library)));
    usb_log_follow(data_dir, package);
    let result = (|| -> Result<c_int, String> {
        let app_dir = root.join("res/app");
        let library_path =
            if library.starts_with(b"/") { PathBuf::from(OsStr::from_bytes(library)) } else { app_dir.join(OsStr::from_bytes(library)) };
        let path_c = CString::new(library_path.as_os_str().as_bytes()).map_err(|_| "the library path contains NUL".to_string())?;
        // SAFETY: the path is a valid NUL-terminated string and the flags are valid dlopen flags.
        let handle = unsafe { dlopen(path_c.as_ptr(), RTLD_LAZY | RTLD_GLOBAL) };
        if handle.is_null() {
            return Err(format!("{}: {}", library_path.display(), dl_sys_error()));
        }
        let symbol = c"tizenforge_app_main";
        // SAFETY: the handle is a loaded library and the symbol name is NUL-terminated.
        let entry = unsafe { dlsym(handle, symbol.as_ptr()) };
        if entry.is_null() {
            return Err(format!("{}: no tizenforge_app_main", String::from_utf8_lossy(library)));
        }
        let strings = HostStrings::new(data_dir, &app_dir, package, program, arguments)?;
        let host = Host {
            abi: ABI,
            argc: strings.argc,
            argv: strings.argv.as_ptr(),
            data_dir: strings.data_dir.as_ptr(),
            app_dir: strings.app_dir.as_ptr(),
            package: strings.package.as_ptr(),
        };
        // SAFETY: the symbol is the documented entry function of the app library.
        let entry: EntryFn = unsafe { std::mem::transmute(entry) };
        // SAFETY: the host and its strings stay valid until the call returns.
        Ok(unsafe { entry(&host) })
    })();
    match result {
        Ok(code) => {
            log.write(&format!("host: the app returned {code}"));
            if code != 0
                && let Some(trace) = trace
            {
                trace.step(&format!("log.{}", last_line(data_dir)));
            }
            if let Some(trace) = trace {
                trace.step(&format!("ended.{code}"));
            }
            code
        }
        Err(message) => {
            log.write(&format!("host: {message}"));
            if let Some(trace) = trace {
                trace.step(&format!("error.{message}"));
            }
            1
        }
    }
}

struct HostStrings {
    _program: CString,
    _arguments: Vec<CString>,
    argv: Vec<*const c_char>,
    argc: c_int,
    data_dir: CString,
    app_dir: CString,
    package: CString,
}

impl HostStrings {
    fn new(data_dir: &Path, app_dir: &Path, package: &[u8], program: &[u8], arguments: &[Vec<u8>]) -> Result<HostStrings, String> {
        let program_c = CString::new(program).map_err(|_| "the program name contains NUL".to_string())?;
        let argument_c = arguments
            .iter()
            .map(|argument| CString::new(argument.as_slice()).map_err(|_| "an argument contains NUL".to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        let mut argv = Vec::with_capacity(argument_c.len() + 2);
        argv.push(program_c.as_ptr());
        for argument in &argument_c {
            argv.push(argument.as_ptr());
        }
        argv.push(std::ptr::null());
        let argc = i32::try_from(argument_c.len() + 1).map_err(|_| "too many arguments".to_string())?;
        let data_dir = CString::new(data_dir.as_os_str().as_bytes()).map_err(|_| "the data directory contains NUL".to_string())?;
        let app_dir = CString::new(app_dir.as_os_str().as_bytes()).map_err(|_| "the app directory contains NUL".to_string())?;
        let package = CString::new(package).map_err(|_| "the package name contains NUL".to_string())?;
        Ok(HostStrings { _program: program_c, _arguments: argument_c, argv, argc, data_dir, app_dir, package })
    }
}

fn dl_sys_error() -> String {
    // SAFETY: dlerror returns a NUL-terminated string or null.
    let pointer = unsafe { dlerror() };
    if pointer.is_null() {
        "dlopen failed".to_string()
    } else {
        // SAFETY: dlerror gives a valid NUL-terminated string.
        unsafe { CStr::from_ptr(pointer) }.to_string_lossy().into_owned()
    }
}

fn last_line(data_dir: &Path) -> String {
    fs::read_to_string(data_dir.join("host.log")).ok().and_then(|text| text.lines().last().map(str::to_string)).unwrap_or_default()
}

struct HostLog {
    fd: c_int,
}

impl HostLog {
    fn open(data_dir: &Path) -> HostLog {
        let path = data_dir.join("host.log");
        let _ = fs::rename(&path, data_dir.join("host.log.1"));
        let Ok(path_c) = CString::new(path.as_os_str().as_bytes()) else {
            return HostLog { fd: libc::STDERR_FILENO };
        };
        // SAFETY: the path is a valid NUL-terminated string.
        let fd = unsafe { libc::open(path_c.as_ptr(), libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC, 0o644 as libc::c_uint) };
        if fd < 0 {
            return HostLog { fd: libc::STDERR_FILENO };
        }
        // SAFETY: fcntl duplicates the descriptor to a descriptor above the ones that child processes receive.
        let high = unsafe { libc::fcntl(fd, libc::F_DUPFD, LOWEST_LOG_FD) };
        let log = if high < 0 { fd } else { high };
        // SAFETY: dup2 replaces standard error with the log descriptor.
        unsafe {
            libc::dup2(log, libc::STDERR_FILENO);
            if fd != log && fd != libc::STDERR_FILENO {
                libc::close(fd);
            }
        }
        HostLog { fd: log }
    }

    fn write(&self, message: &str) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        // SAFETY: getpid has no preconditions.
        let pid = unsafe { libc::getpid() };
        let line = format!("{}.{:03} pid={pid} {message}\n", now.as_secs(), now.subsec_millis());
        let bytes = line.as_bytes();
        let mut offset = 0;
        while offset < bytes.len() {
            // SAFETY: the log descriptor is open and the buffer is valid.
            let count = unsafe { libc::write(self.fd, bytes[offset..].as_ptr() as *const c_void, bytes.len() - offset) };
            if count <= 0 {
                if count < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                break;
            }
            offset += count as usize;
        }
    }
}

fn usb_log_follow(data_dir: &Path, package: &[u8]) {
    let Ok(entries) = fs::read_dir("/opt/media") else {
        return;
    };
    let package_name = String::from_utf8_lossy(package);
    for entry in entries.flatten() {
        if !entry.file_name().as_bytes().starts_with(b"USBDrive") {
            continue;
        }
        let folder = entry.path().join("tizenforge-logs");
        if !folder.is_dir() {
            continue;
        }
        let target = folder.join(format!("{package_name}.log"));
        let Ok(stdout) = OpenOptions::new().create(true).append(true).open(&target) else {
            continue;
        };
        // SAFETY: getpid has no preconditions.
        let pid = unsafe { libc::getpid() };
        let mut command = std::process::Command::new("tail");
        command
            .arg(format!("--pid={pid}"))
            .arg("-n")
            .arg("+1")
            .arg("-F")
            .arg(data_dir.join("host.log"))
            .arg(data_dir.join(format!("{package_name}.log")))
            .arg(data_dir.join("art.log"))
            .stdin(std::process::Stdio::null())
            .stdout(stdout)
            .stderr(std::process::Stdio::null())
            .process_group(0);
        let _ = command.spawn();
        break;
    }
}

fn find_manifest(roots: &[Option<&Path>]) -> Option<PathBuf> {
    for root in roots.iter().flatten() {
        let path = root.join("tizen-manifest.xml");
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

fn resolve_root(path: PathBuf) -> PathBuf {
    let full = full_path(&path);
    clean_path(&fs::canonicalize(&full).unwrap_or(full))
}

fn tizen_data_dir(root: &Path) -> PathBuf {
    let candidate = root.join("data");
    if candidate.is_dir() {
        return candidate;
    }
    if root.components().any(|component| component.as_os_str() == "apps_rw") {
        return candidate;
    }
    if let Some(name) = root.file_name() {
        return PathBuf::from("/home/owner/apps_rw").join(name).join("data");
    }
    candidate
}

fn full_path(path: &Path) -> PathBuf {
    let absolute =
        if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")).join(path) };
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    clean_path(&normalized)
}

fn clean_path(path: &Path) -> PathBuf {
    let mut bytes = path.as_os_str().as_bytes().to_vec();
    while bytes.len() > 1 && bytes.ends_with(b"/") {
        bytes.pop();
    }
    PathBuf::from(OsString::from_vec(bytes))
}

fn resolve_proc_fd(path: PathBuf) -> PathBuf {
    let components: Vec<Component<'_>> = path.components().collect();
    for index in 0..components.len() {
        if components[index].as_os_str() != "proc" {
            continue;
        }
        if index + 3 >= components.len() || components[index + 2].as_os_str() != "fd" {
            continue;
        }
        let link = Path::new("/proc").join(components[index + 1].as_os_str()).join("fd").join(components[index + 3].as_os_str());
        if let Ok(target) = fs::read_link(&link) {
            let mut resolved = target;
            for component in &components[index + 4..] {
                resolved.push(component.as_os_str());
            }
            return resolved;
        }
    }
    path
}

fn host_file() -> Option<PathBuf> {
    fn anchor() {}
    let mut information = DlInfo {
        dli_fname: std::ptr::null(),
        dli_fbase: std::ptr::null_mut(),
        dli_sname: std::ptr::null(),
        dli_saddr: std::ptr::null_mut(),
    };
    // SAFETY: the address is a function in this object and the information pointer is valid.
    let found = unsafe { dladdr(anchor as *const () as *const c_void, &mut information) };
    if found != 0 && !information.dli_fname.is_null() {
        // SAFETY: dladdr gives a NUL-terminated path.
        let bytes = unsafe { CStr::from_ptr(information.dli_fname) }.to_bytes();
        if !bytes.is_empty() {
            let path = PathBuf::from(OsStr::from_bytes(bytes));
            if path.is_absolute() {
                return Some(resolve_proc_fd(path));
            }
        }
    }
    fs::read_link("/proc/self/exe").ok()
}

fn host_binary_dir() -> PathBuf {
    host_file().and_then(|path| path.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."))
}

fn package_root_from_host() -> Option<PathBuf> {
    let file = host_file()?;
    let directory = file.parent()?;
    let root = if directory.file_name().is_some_and(|name| name == "bin") { directory.parent()? } else { directory };
    Some(clean_path(root))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<Vec<u8>> {
        values.iter().map(|value| value.as_bytes().to_vec()).collect()
    }

    #[test]
    fn the_payload_interface_matches_the_other_sides() {
        let root = include_str!("../../tizenforge-root/src/host.rs");
        let loader = include_str!("../../tizenforge-loader/src/api.rs");
        assert!(root.contains("pub const ABI: u32 = 1;"));
        assert!(loader.contains("pub const ABI: u32 = 1;"));
        assert_eq!(ABI, 1);
    }

    #[test]
    fn command_arguments_parse_the_same_way_as_the_dotnet_host() {
        let parsed = parse_command(&args(&["--library", "libone.so", "--context", "root", "--", "one", "two"])).unwrap();
        let Command::Run { library, context, forwarded, app_id: None, .. } = parsed else {
            panic!("expected a run command");
        };
        assert_eq!(library.as_deref(), Some(b"libone.so".as_slice()));
        assert_eq!(context.as_deref(), Some(b"root".as_slice()));
        assert_eq!(forwarded, args(&["one", "two"]));
        assert!(parse_command(&args(&["--help"])).is_ok_and(|command| matches!(command, Command::Help)));
        assert_eq!(parse_command(&args(&["--library"])).unwrap_err(), "--library needs a value");
        assert_eq!(parse_command(&args(&["--unknown"])).unwrap_err(), "unknown argument: --unknown");
        assert_eq!(parse_command(&args(&["--library", "x", "--appid", "y"])).unwrap_err(), "give one of --library and --appid");
        assert_eq!(parse_command(&args(&["--library"])).unwrap_err(), "--library needs a value");
        assert!(matches!(parse_command(&args(&["--appid", "org.example.test", "--data-dir", "/data"])).unwrap(), Command::Run { .. }));
    }

    #[test]
    fn the_owner_context_is_the_default() {
        assert!(is_owner(None));
        assert!(is_owner(Some(b"")));
        assert!(is_owner(Some(b"owner")));
        assert!(!is_owner(Some(b"root")));
        assert!(!is_owner(Some(b"exact:uid=1;gid=1;groups=;caps=;smack=User")));
    }

    #[test]
    fn switch_arguments_decode_with_lengths() {
        assert_eq!(decode_arguments("").unwrap(), Vec::<Vec<u8>>::new());
        assert!(decode_arguments("not base64").is_none());
        let mut buffer = Vec::new();
        for argument in [b"one".as_slice(), b"".as_slice(), b"two".as_slice()] {
            buffer.extend_from_slice(&(argument.len() as u32).to_le_bytes());
            buffer.extend_from_slice(argument);
        }
        assert_eq!(decode_arguments(&STANDARD.encode(buffer)).unwrap(), args(&["one", "", "two"]));
        let short = STANDARD.encode([5u8, 0, 0, 0, b'A']);
        assert!(decode_arguments(&short).is_none());
    }

    #[test]
    fn owner_pids_are_strict_numbers() {
        assert_eq!(parse_owner_pid("4321"), Some(4321));
        assert_eq!(parse_owner_pid("0"), None);
        assert_eq!(parse_owner_pid(""), None);
        assert_eq!(parse_owner_pid("+1"), None);
        assert_eq!(parse_owner_pid("1 "), None);
        assert_eq!(parse_owner_pid("2147483648"), None);
    }

    #[test]
    fn the_process_alive_check_finds_the_current_process() {
        // SAFETY: getpid has no preconditions.
        let pid = unsafe { libc::getpid() };
        assert!(process_alive(pid));
        assert!(!process_alive(i32::MAX));
    }

    #[test]
    fn paths_are_cleaned_and_data_folders_are_chosen() {
        assert_eq!(clean_path(Path::new("/opt/app/")), PathBuf::from("/opt/app"));
        assert_eq!(clean_path(Path::new("/")), PathBuf::from("/"));
        assert_eq!(full_path(Path::new("/opt/a/../b/")), PathBuf::from("/opt/b"));
        assert_eq!(tizen_data_dir(Path::new("/opt/usr/home/owner/apps_rw/pkg")), PathBuf::from("/opt/usr/home/owner/apps_rw/pkg/data"));
        assert_eq!(tizen_data_dir(Path::new("/opt/usr/apps/pkg")), PathBuf::from("/home/owner/apps_rw/pkg/data"));
    }

    #[test]
    fn missing_command_arguments_need_the_app_id() {
        assert_eq!(run_args(b"tfhost", &[]), 2);
        assert_eq!(run_args(b"tfhost", &args(&["--library"])), 2);
    }
}
