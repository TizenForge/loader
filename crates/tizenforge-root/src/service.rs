//! Client of the persistent TizenForge root service on the TV.
//!
//! This is a copy of the part of `tizenforge-root-core::service` that the loader needs.
//! The root service listens on a Unix socket and accepts `EXEC` requests.

use std::fmt;
use std::path::PathBuf;

/// The protocol version that the service reports in `PONG`.
pub const SERVICE_VERSION: u32 = 1;
/// The default socket path on the TV.
pub const DEFAULT_SOCKET: &str = "/run/tizenforge-root.sock";
/// The environment variable that changes the socket path.
pub const SOCKET_ENV: &str = "TIZENFORGE_ROOT_SOCKET";
/// The maximum command bytes in one `EXEC` request.
pub const MAX_COMMAND_LEN: usize = 65_536;
/// The minimum command timeout in seconds.
pub const MIN_TIMEOUT_SECONDS: u32 = 1;
/// The maximum command timeout in seconds.
pub const MAX_TIMEOUT_SECONDS: u32 = 300;
/// The maximum bytes of one captured output stream.
pub const EXEC_CAP: usize = 1_048_576;
/// The flag bit that says the command timed out.
pub const FLAG_TIMED_OUT: u32 = 1;

/// The socket path of the root service.
pub fn socket_path() -> PathBuf {
    std::env::var_os(SOCKET_ENV).filter(|value| !value.is_empty()).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(DEFAULT_SOCKET))
}

/// The command output and metadata of the root service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    /// The exit code of the command.
    pub exit_code: i32,
    /// True when the command timed out.
    pub timed_out: bool,
    /// The captured standard output.
    pub stdout: Vec<u8>,
    /// The captured standard error.
    pub stderr: Vec<u8>,
}

/// An error of the root service protocol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// A protocol result.
pub type Result<T> = std::result::Result<T, Error>;

fn invalid_data(message: impl Into<String>) -> Error {
    Error(message.into())
}

/// The request bytes for `EXEC`.
pub fn exec_request(command: &str, timeout_seconds: u32) -> Result<Vec<u8>> {
    if command.is_empty() {
        return Err(invalid_data("the command is empty"));
    }
    if command.len() > MAX_COMMAND_LEN {
        return Err(invalid_data("the command is too long"));
    }
    if !(MIN_TIMEOUT_SECONDS..=MAX_TIMEOUT_SECONDS).contains(&timeout_seconds) {
        return Err(invalid_data("the timeout is out of range"));
    }
    let mut request = format!("EXEC {timeout_seconds} {}\n", command.len()).into_bytes();
    request.extend_from_slice(command.as_bytes());
    Ok(request)
}

/// A parsed `TSR2` line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExecReplyHeader {
    /// The command exit code.
    pub code: i32,
    /// The standard output byte length.
    pub stdout_len: u32,
    /// The standard error byte length.
    pub stderr_len: u32,
    /// The result flags.
    pub flags: u32,
    /// The user ID of the service.
    pub uid: u32,
}

/// Parses a `TSR2` header line without its trailing newline.
pub fn parse_exec_reply_line(line: &str) -> Result<ExecReplyHeader> {
    let fields: Vec<&str> = line.split_whitespace().collect();
    match fields.as_slice() {
        ["TSR2", code, stdout_len, stderr_len, flags, uid] => {
            let code = code.parse::<i32>().map_err(|_| invalid_data("invalid exit code"))?;
            let stdout_len = stdout_len.parse::<u32>().map_err(|_| invalid_data("invalid stdout length"))?;
            let stderr_len = stderr_len.parse::<u32>().map_err(|_| invalid_data("invalid stderr length"))?;
            let flags = flags.parse::<u32>().map_err(|_| invalid_data("invalid flags"))?;
            let uid = uid.parse::<u32>().map_err(|_| invalid_data("invalid uid"))?;
            if stdout_len as usize > EXEC_CAP || stderr_len as usize > EXEC_CAP {
                return Err(invalid_data("the output length is over the limit"));
            }
            Ok(ExecReplyHeader { code, stdout_len, stderr_len, flags, uid })
        }
        _ => Err(invalid_data("invalid exec reply")),
    }
}

/// Parses an `ERR` line and gives the message byte length that follows.
pub fn parse_error_line(line: &str) -> Result<usize> {
    let fields: Vec<&str> = line.split_whitespace().collect();
    match fields.as_slice() {
        ["ERR", length] => {
            let length = length.parse::<u32>().map_err(|_| invalid_data("invalid error length"))? as usize;
            if length > 4096 {
                return Err(invalid_data("the error message is too long"));
            }
            Ok(length)
        }
        _ => Err(invalid_data("invalid error reply")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exec_request_matches_the_service_protocol() {
        let request = exec_request("id -u", 5).unwrap();
        assert_eq!(&request[..11], b"EXEC 5 5\nid");
        assert!(exec_request("", 5).is_err());
        assert!(exec_request("id", 0).is_err());
        assert!(exec_request("id", 301).is_err());
        assert_eq!(parse_error_line("ERR 6").unwrap(), 6);
        assert!(parse_error_line("ERR 5000").is_err());
        let line = "TSR2 7 3 2 1 0";
        assert_eq!(
            parse_exec_reply_line(line).unwrap(),
            ExecReplyHeader { code: 7, stdout_len: 3, stderr_len: 2, flags: FLAG_TIMED_OUT, uid: 0 }
        );
        assert!(parse_exec_reply_line("TSR2 0 1048577 0 0 0").is_err());
        assert_eq!(SERVICE_VERSION, 1);
    }
}
