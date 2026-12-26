//! The owner-side coordinator that asks the root service for the switch and checks its confirmation.

use crate::app_host::AppHost;
use crate::context::{Identity, resolve_context};
use crate::service;
use crate::spec::Spec;
use crate::switch::{CONFIRM_PREFIX, ambient_supported};
use rand_core::{OsRng, RngCore};
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

const SWITCH_TIMEOUT: Duration = Duration::from_secs(120);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// The root service opens its socket some seconds after the first apps start at boot, so an app waits until this uptime.
const BOOT_WAIT: Duration = Duration::from_secs(60);
const CONNECT_RETRY: Duration = Duration::from_millis(100);
const LOG_NAME: &str = "tizenforge-loader.log";

/// Runs the escalation from the owner process and returns the context text on success.
pub fn run(data_dir: &Path, app_dir: &Path, package: &str, arguments: &[Vec<u8>]) -> Result<(), String> {
    let started = Instant::now();
    let result = escalate(data_dir, app_dir, package, arguments);
    let elapsed = started.elapsed().as_millis();
    match result {
        Ok((context, child)) => {
            log(data_dir, &format!("switched package {package} to context {context} in {elapsed} ms"));
            wait_for_child(child);
            Ok(())
        }
        Err(error) => {
            log(data_dir, &format!("error after {elapsed} ms: {error}"));
            Err(error)
        }
    }
}

fn escalate(data_dir: &Path, app_dir: &Path, package: &str, arguments: &[Vec<u8>]) -> Result<(String, i32), String> {
    let library = env::var("TIZENFORGE_LOADER_APP_LIBRARY").map_err(|_| "TIZENFORGE_LOADER_APP_LIBRARY is not set".to_string())?;
    let context_text = env::var("TIZENFORGE_LOADER_CONTEXT").map_err(|_| "TIZENFORGE_LOADER_CONTEXT is not set".to_string())?;
    let context = resolve_context(&context_text)?;
    let expected = context.expected_with(ambient_supported());
    let package_root =
        app_dir.parent().and_then(Path::parent).ok_or_else(|| format!("{} is not the res/app folder of a package", app_dir.display()))?;
    fs::create_dir_all(data_dir).map_err(|error| format!("cannot create {}: {error}", data_dir.display()))?;
    let host = AppHost::open(package_root)?;

    let mut token_bytes = [0u8; 16];
    OsRng.try_fill_bytes(&mut token_bytes).map_err(|error| format!("cannot make the switch token: {error}"))?;
    let token = hex(&token_bytes);
    let spec_path = data_dir.join(Spec::file_name(&token));
    let mut environment = Vec::new();
    for (name, value) in env::vars_os() {
        environment.push((name.as_bytes().to_vec(), value.as_bytes().to_vec()));
    }
    let spec = Spec {
        host_dll: host.host_path().to_path_buf(),
        package: package.to_string(),
        package_root: package_root.to_path_buf(),
        data_dir: data_dir.to_path_buf(),
        library,
        context: context_text.clone(),
        token: token.clone(),
        owner_pid: std::process::id(),
        arguments: arguments.to_vec(),
        environment,
    };
    write_spec(&spec_path, &spec.encode())?;

    let result = (|| -> Result<i32, String> {
        let started = Instant::now();
        let command = host.switch_command(package_root, data_dir, &spec_path);
        let output = execute(&command, SWITCH_TIMEOUT)?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        if output.exit_code != 0 {
            return Err(format!("the switch exited with code {}: {}", output.exit_code, stderr.trim()));
        }
        let child = verify_confirmation(&stdout, &stderr, &token, &expected)?;
        append_log(data_dir, &format!("root service switch confirmed in {} ms", started.elapsed().as_millis()));
        Ok(child)
    })();
    let _ = crate::spec::remove(&spec_path);
    result.map(|child| (context_text, child))
}

/// Runs `command` with `timeout` through the persistent root service.
fn execute(command: &str, timeout: Duration) -> Result<service::CommandOutput, String> {
    let seconds = timeout.as_secs().clamp(1, u64::from(service::MAX_TIMEOUT_SECONDS)) as u32;
    let request = service::exec_request(command, seconds).map_err(|error| error.to_string())?;
    let path = service::socket_path();
    let mut stream = connect(&path, || uptime().is_some_and(|uptime| uptime < BOOT_WAIT))
        .map_err(|error| format!("the root service is not available at {}: {error}", path.display()))?;
    stream.set_read_timeout(Some(timeout + Duration::from_secs(5))).map_err(|error| error.to_string())?;
    stream.set_write_timeout(Some(CONNECT_TIMEOUT)).map_err(|error| error.to_string())?;
    stream.write_all(&request).map_err(|error| error.to_string())?;
    service::read_exec_reply(&mut stream).map_err(|error| error.to_string())
}

/// Connects to the root service, and tries again while `waits` is true and the service does not listen yet.
fn connect(path: &Path, waits: impl Fn() -> bool) -> io::Result<UnixStream> {
    loop {
        match UnixStream::connect(path) {
            Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused) && waits() => {
                std::thread::sleep(CONNECT_RETRY);
            }
            result => return result,
        }
    }
}

fn uptime() -> Option<Duration> {
    let seconds: f64 = fs::read_to_string("/proc/uptime").ok()?.split_whitespace().next()?.parse().ok()?;
    Duration::try_from_secs_f64(seconds).ok()
}

fn verify_confirmation(stdout: &str, stderr: &str, token: &str, expected: &Identity) -> Result<i32, String> {
    let confirmation = stdout
        .lines()
        .find_map(|line| line.strip_prefix(CONFIRM_PREFIX))
        .ok_or_else(|| format!("the switch printed no confirmation: stdout {:?}, stderr {:?}", stdout.trim(), stderr.trim()))?
        .trim();
    let mut parts = confirmation.split_whitespace();
    let received = parts.next().ok_or_else(|| "the switch confirmation has no token".to_string())?;
    if received != token {
        return Err("the switch confirmation token does not match".to_string());
    }
    let identity_text = parts.next().ok_or_else(|| "the switch confirmation has no identity".to_string())?;
    let pid_text = parts.next().ok_or_else(|| "the switch confirmation has no process id".to_string())?;
    if parts.next().is_some() {
        return Err("the switch confirmation has extra fields".to_string());
    }
    let identity = Identity::parse(identity_text)?;
    if !identity.same_as(expected) {
        return Err(format!("the switch reported {} instead of {}", identity.encode(), expected.encode()));
    }
    let child: i32 = pid_text.parse().map_err(|_| "the switch confirmation has an invalid process id".to_string())?;
    if child <= 0 {
        return Err("the switch confirmation has an invalid process id".to_string());
    }
    Ok(child)
}

fn wait_for_child(pid: i32) {
    if wait_for_end(pid).is_ok() {
        return;
    }
    // A kernel before 5.3 has no pidfd.
    loop {
        if !process_running(pid) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn wait_for_end(pid: i32) -> io::Result<()> {
    // SAFETY: pidfd_open takes two numbers and has no preconditions.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the descriptor is new and nothing else owns it.
    let fd = unsafe { OwnedFd::from_raw_fd(fd as _) };
    let mut poll = libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    loop {
        // SAFETY: poll points to one valid pollfd.
        if unsafe { libc::poll(&mut poll, 1, -1) } > 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

fn process_running(pid: i32) -> bool {
    match fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(text) => match text.rfind(')') {
            Some(end) => !matches!(text[end + 1..].trim_start().chars().next(), Some('Z' | 'X')),
            None => true,
        },
        // The TV refuses a signal to a root process and writes each refusal to the kernel log, so this is not the first way.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // SAFETY: kill with signal 0 only checks whether the process exists.
            unsafe { libc::kill(pid, 0) == 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH) }
        }
        // Smack does not let an app read the file of a root process, but the process exists.
        Err(_) => true,
    }
}

fn write_spec(path: &Path, data: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(|error| format!("cannot write the switch specification: {error}"))?;
    file.write_all(data).map_err(|error| format!("cannot write the switch specification: {error}"))
}

fn log(data_dir: &Path, message: &str) {
    eprintln!("tizenforge loader: {message}");
    append_log(data_dir, message);
}

fn append_log(data_dir: &Path, message: &str) {
    let path = data_dir.join(LOG_NAME);
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).mode(0o600).open(&path) {
        let _ = writeln!(file, "{message}");
    }
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        output.push(DIGITS[(byte >> 4) as usize] as char);
        output.push(DIGITS[(byte & 15) as usize] as char);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::ALL_CAPABILITIES;

    fn expected() -> Identity {
        Identity {
            uid: 0,
            gid: 0,
            groups: vec![0],
            cap_inheritable: 0x20_00e2,
            cap_permitted: ALL_CAPABILITIES,
            cap_effective: ALL_CAPABILITIES,
            cap_bounding: ALL_CAPABILITIES,
            cap_ambient: 0,
            no_new_privs: 0,
            smack: "User".to_string(),
        }
    }

    #[test]
    fn an_ended_process_does_not_run() {
        let mut child = std::process::Command::new("sleep").arg("60").spawn().unwrap();
        let pid = child.id() as i32;
        assert!(process_running(pid));
        child.kill().unwrap();
        // The process is a zombie until `wait`.
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while process_running(pid) && std::time::Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!process_running(pid));
        child.wait().unwrap();
        assert!(!process_running(pid));
    }

    #[test]
    fn the_wait_ends_with_the_process() {
        let mut child = std::process::Command::new("sleep").arg("0.2").spawn().unwrap();
        wait_for_end(child.id() as i32).unwrap();
        assert!(!process_running(child.id() as i32));
        child.wait().unwrap();
        assert!(wait_for_end(child.id() as i32).is_err());
    }

    #[test]
    fn confirmation_returns_the_child_pid() {
        let expected = expected();
        let line = format!("{CONFIRM_PREFIX} token {} 4321\nextra\n", expected.encode());
        assert_eq!(verify_confirmation(&line, "", "token", &expected).unwrap(), 4321);
    }

    #[test]
    fn a_connection_waits_for_the_socket_only_during_the_boot() {
        let path = env::temp_dir().join(format!("tizenforge-root-connect-{}.sock", std::process::id()));
        let _ = fs::remove_file(&path);
        assert_eq!(connect(&path, || false).unwrap_err().kind(), io::ErrorKind::NotFound);
        let service = std::thread::spawn({
            let path = path.clone();
            move || {
                std::thread::sleep(Duration::from_millis(250));
                std::os::unix::net::UnixListener::bind(path).unwrap()
            }
        });
        let started = Instant::now();
        assert!(connect(&path, || started.elapsed() < Duration::from_secs(10)).is_ok());
        drop(service.join().unwrap());
        assert_eq!(connect(&path, || false).unwrap_err().kind(), io::ErrorKind::ConnectionRefused);
        fs::remove_file(&path).unwrap();
        assert!(uptime().is_some());
    }

    #[test]
    fn confirmation_rejects_bad_fields() {
        let expected = expected();
        let ok = format!("{CONFIRM_PREFIX} token {} 4321\n", expected.encode());
        for bad in [
            ok.replace(" 4321", ""),
            ok.replace(" 4321", " 0"),
            ok.replace(" 4321", " -1"),
            ok.replace(" 4321", " abc"),
            ok.replace(" 4321", " 4321 extra"),
            ok.replace("token", "other"),
        ] {
            assert!(verify_confirmation(&bad, "", "token", &expected).is_err(), "{bad}");
        }
    }
}
