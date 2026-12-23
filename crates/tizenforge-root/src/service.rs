//! Client of the persistent TizenForge root service on the TV.
//!
//! This is a copy of the part of `tizenforge-root-core::service` that the loader needs.
//! The root service listens on a Unix socket and accepts TFR1 `EXEC` requests.

use std::fmt;
use std::io::{self, Read};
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
/// The maximum payload bytes of one output frame.
pub const MAX_FRAME_LEN: usize = 1_048_576;
/// The maximum bytes of an error message.
pub const MAX_ERROR_LEN: usize = 4096;
/// The flag bit that says the command timed out.
pub const FLAG_TIMED_OUT: u32 = 1;
/// The flag bit that says a descendant held the output pipes.
pub const FLAG_DRAIN_TIMEOUT: u32 = 2;

const OP_EXEC: [u8; 4] = *b"EXEC";
const TAG_STDOUT: [u8; 4] = *b"SOUT";
const TAG_STDERR: [u8; 4] = *b"SERR";
const TAG_EXIT: [u8; 4] = *b"EXIT";
const TAG_ERROR: [u8; 4] = *b"ERR1";
const EXEC_REQUEST_HEADER_BYTES: usize = 12;
const FRAME_HEADER_BYTES: usize = 8;
const EXIT_PAYLOAD_BYTES: usize = 12;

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
    if command.as_bytes().contains(&0) {
        return Err(invalid_data("the command contains NUL"));
    }
    if !(MIN_TIMEOUT_SECONDS..=MAX_TIMEOUT_SECONDS).contains(&timeout_seconds) {
        return Err(invalid_data("the timeout is out of range"));
    }
    let mut request = Vec::with_capacity(EXEC_REQUEST_HEADER_BYTES + command.len());
    request.extend_from_slice(&OP_EXEC);
    request.extend_from_slice(&timeout_seconds.to_le_bytes());
    request.extend_from_slice(&(command.len() as u32).to_le_bytes());
    request.extend_from_slice(command.as_bytes());
    Ok(request)
}

/// Reads an `EXEC` reply stream until its `EXIT` frame.
pub fn read_exec_reply(reader: &mut impl Read) -> Result<CommandOutput> {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    loop {
        let mut header = [0u8; FRAME_HEADER_BYTES];
        read_exact(reader, &mut header)?;
        let tag: [u8; 4] = header[..4].try_into().expect("four-byte slice");
        let length = u32::from_le_bytes(header[4..8].try_into().expect("four-byte slice")) as usize;
        let payload_max = match tag {
            TAG_ERROR => MAX_ERROR_LEN,
            TAG_STDOUT | TAG_STDERR => MAX_FRAME_LEN,
            TAG_EXIT => EXIT_PAYLOAD_BYTES,
            _ => return Err(invalid_data("unknown reply frame")),
        };
        if length > payload_max {
            return Err(invalid_data("the reply frame is too large"));
        }
        if tag == TAG_EXIT && length != EXIT_PAYLOAD_BYTES {
            return Err(invalid_data("invalid exit frame length"));
        }
        let mut payload = vec![0u8; length];
        read_exact(reader, &mut payload)?;
        match tag {
            TAG_STDOUT => stdout.extend_from_slice(&payload),
            TAG_STDERR => stderr.extend_from_slice(&payload),
            TAG_EXIT => {
                let code = i32::from_le_bytes(payload[..4].try_into().expect("four-byte slice"));
                let flags = u32::from_le_bytes(payload[4..8].try_into().expect("four-byte slice"));
                return Ok(CommandOutput { exit_code: code, timed_out: flags & FLAG_TIMED_OUT != 0, stdout, stderr });
            }
            TAG_ERROR => return Err(Error(String::from_utf8_lossy(&payload).into_owned())),
            _ => unreachable!("the tag was checked above"),
        }
    }
}

fn read_exact(reader: &mut impl Read, buffer: &mut [u8]) -> Result<()> {
    reader.read_exact(buffer).map_err(|error| {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            invalid_data("the root service closed the connection")
        } else {
            invalid_data(error.to_string())
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exec_request_matches_the_service_protocol() {
        let request = exec_request("id -u", 5).unwrap();
        assert_eq!(&request[..4], b"EXEC");
        assert_eq!(u32::from_le_bytes(request[4..8].try_into().unwrap()), 5);
        assert_eq!(u32::from_le_bytes(request[8..12].try_into().unwrap()), 5);
        assert_eq!(&request[12..], b"id -u");
        assert!(exec_request("", 5).is_err());
        assert!(exec_request("id\0", 5).is_err());
        assert!(exec_request("id", 0).is_err());
        assert!(exec_request("id", 301).is_err());
    }

    #[test]
    fn exec_frames_are_parsed() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"SOUT");
        bytes.extend_from_slice(&3u32.to_le_bytes());
        bytes.extend_from_slice(b"out");
        bytes.extend_from_slice(b"SERR");
        bytes.extend_from_slice(&3u32.to_le_bytes());
        bytes.extend_from_slice(b"err");
        bytes.extend_from_slice(b"EXIT");
        bytes.extend_from_slice(&12u32.to_le_bytes());
        bytes.extend_from_slice(&7i32.to_le_bytes());
        bytes.extend_from_slice(&FLAG_TIMED_OUT.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        let output = read_exec_reply(&mut bytes.as_slice()).unwrap();
        assert_eq!(output, CommandOutput { exit_code: 7, timed_out: true, stdout: b"out".to_vec(), stderr: b"err".to_vec() });
        assert_eq!(SERVICE_VERSION, 1);
        assert_eq!(FLAG_DRAIN_TIMEOUT, 2);
    }
}
