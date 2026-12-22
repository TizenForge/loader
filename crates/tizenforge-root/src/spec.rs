//! The switch specification that the owner process gives to the root switch process.

use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

const HEADER: &str = "tizenforge-root-switch 1";

/// The data that the root switch process needs to start the app again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spec {
    /// The .NET host file that the switched launch starts.
    pub host_dll: PathBuf,
    /// The app ID of the package.
    pub package: String,
    /// The package root folder that holds `bin`, `res` and `tizen-manifest.xml`.
    pub package_root: PathBuf,
    /// The data folder of the package.
    pub data_dir: PathBuf,
    /// The app library in `res/app`.
    pub library: String,
    /// The requested privilege context.
    pub context: String,
    /// The random token that marks the confirmation line.
    pub token: String,
    /// The app arguments.
    pub arguments: Vec<Vec<u8>>,
    /// The process id of the owner process that started the switch.
    pub owner_pid: u32,
    /// The environment of the owner process.
    pub environment: Vec<(Vec<u8>, Vec<u8>)>,
}

impl Spec {
    /// The name of the specification file in the data folder.
    pub fn file_name(token: &str) -> String {
        format!(".tizenforge-switch-{token}.spec")
    }

    /// Encodes the specification as text with hexadecimal values.
    pub fn encode(&self) -> Vec<u8> {
        let mut output = Vec::new();
        output.extend_from_slice(HEADER.as_bytes());
        output.push(b'\n');
        field(&mut output, "host", self.host_dll.as_os_str().as_bytes());
        field(&mut output, "package", self.package.as_bytes());
        field(&mut output, "root", self.package_root.as_os_str().as_bytes());
        field(&mut output, "data", self.data_dir.as_os_str().as_bytes());
        field(&mut output, "library", self.library.as_bytes());
        field(&mut output, "context", self.context.as_bytes());
        field(&mut output, "token", self.token.as_bytes());
        field(&mut output, "owner", self.owner_pid.to_string().as_bytes());
        for argument in &self.arguments {
            field(&mut output, "arg", argument);
        }
        for (name, value) in &self.environment {
            output.extend_from_slice(b"env ");
            output.extend_from_slice(hex(name).as_bytes());
            output.push(b' ');
            output.extend_from_slice(hex(value).as_bytes());
            output.push(b'\n');
        }
        output
    }

    /// Decodes a specification from text.
    pub fn parse(bytes: &[u8]) -> Result<Spec, String> {
        let text = std::str::from_utf8(bytes).map_err(|_| "the switch specification is not UTF-8".to_string())?;
        let mut lines = text.split('\n');
        if lines.next() != Some(HEADER) {
            return Err("the switch specification has no header".to_string());
        }
        let mut host = None;
        let mut package = None;
        let mut root = None;
        let mut data = None;
        let mut library = None;
        let mut context = None;
        let mut token = None;
        let mut owner = None;
        let mut arguments = Vec::new();
        let mut environment = Vec::new();
        for line in lines {
            if line.is_empty() {
                continue;
            }
            let (key, value) = line.split_once(' ').ok_or_else(|| "the switch field has no value".to_string())?;
            if key == "env" {
                let (name, value) = value.split_once(' ').ok_or_else(|| "the switch environment has no value".to_string())?;
                environment.push((unhex(name)?, unhex(value)?));
                continue;
            }
            match key {
                "host" => host = Some(path(unhex(value)?)),
                "package" => package = Some(text_value(value, "package")?),
                "root" => root = Some(path(unhex(value)?)),
                "data" => data = Some(path(unhex(value)?)),
                "library" => library = Some(text_value(value, "library")?),
                "context" => context = Some(text_value(value, "context")?),
                "token" => token = Some(text_value(value, "token")?),
                "owner" => {
                    let text = text_value(value, "owner")?;
                    owner = Some(text.parse::<u32>().map_err(|_| "the switch owner process id is not a number".to_string())?);
                }
                "arg" => arguments.push(unhex(value)?),
                _ => return Err(format!("unknown switch field {key:?}")),
            }
        }
        let spec = Spec {
            host_dll: host.ok_or_else(|| "the switch specification has no host field".to_string())?,
            package: package.ok_or_else(|| "the switch specification has no package field".to_string())?,
            package_root: root.ok_or_else(|| "the switch specification has no root field".to_string())?,
            data_dir: data.ok_or_else(|| "the switch specification has no data field".to_string())?,
            library: library.ok_or_else(|| "the switch specification has no library field".to_string())?,
            context: context.ok_or_else(|| "the switch specification has no context field".to_string())?,
            token: token.ok_or_else(|| "the switch specification has no token field".to_string())?,
            owner_pid: owner.ok_or_else(|| "the switch specification has no owner field".to_string())?,
            arguments,
            environment,
        };
        if spec.token.is_empty() || !spec.token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err("the switch token is not hexadecimal".to_string());
        }
        if spec.owner_pid == 0 || spec.owner_pid > i32::MAX as u32 {
            return Err("the switch owner process id is invalid".to_string());
        }
        Ok(spec)
    }
}

fn field(output: &mut Vec<u8>, key: &str, value: &[u8]) {
    output.extend_from_slice(key.as_bytes());
    output.push(b' ');
    output.extend_from_slice(hex(value).as_bytes());
    output.push(b'\n');
}

fn text_value(value: &str, field: &str) -> Result<String, String> {
    String::from_utf8(unhex(value)?).map_err(|_| format!("the switch {field} is not UTF-8"))
}

fn path(bytes: Vec<u8>) -> PathBuf {
    PathBuf::from(OsString::from_vec(bytes))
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

fn unhex(text: &str) -> Result<Vec<u8>, String> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return Err("the switch hexadecimal value has an odd length".to_string());
    }
    let nibble = |byte: u8| -> Result<u8, String> {
        match byte {
            b'0'..=b'9' => Ok(byte - b'0'),
            b'a'..=b'f' => Ok(byte - b'a' + 10),
            b'A'..=b'F' => Ok(byte - b'A' + 10),
            _ => Err("the switch value is not hexadecimal".to_string()),
        }
    };
    let mut output = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.as_chunks::<2>().0 {
        output.push((nibble(pair[0])? << 4) | nibble(pair[1])?);
    }
    Ok(output)
}

/// Removes the specification file at `path`.
pub fn remove(path: &Path) -> Result<(), String> {
    std::fs::remove_file(path).map_err(|error| format!("cannot remove the switch specification: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Spec {
        Spec {
            host_dll: PathBuf::from("/opt/usr/apps/org.example.sshd/bin/TizenForge.Loader.dll"),
            package: "org.example.sshd".to_string(),
            package_root: PathBuf::from("/opt/usr/apps/org.example.sshd"),
            data_dir: PathBuf::from("/home/owner/apps_rw/org.example.sshd/data"),
            library: "libtizenforge_sshd.so".to_string(),
            context: "exact:uid=901;gid=901;groups=audio;caps=cap_kill;smack=System".to_string(),
            token: "0123456789abcdef".to_string(),
            owner_pid: 4321,
            arguments: vec![b"--flag".to_vec(), Vec::new(), vec![0xff, 0x00, 0xfe]],
            environment: vec![
                (b"HOME".to_vec(), b"/home/owner".to_vec()),
                (b"EMPTY".to_vec(), Vec::new()),
                (b"RAW".to_vec(), vec![0x80, 0x81]),
            ],
        }
    }

    #[test]
    fn specifications_round_trip_with_binary_values() {
        let spec = sample();
        assert_eq!(Spec::parse(&spec.encode()).unwrap(), spec);
    }

    #[test]
    fn invalid_specifications_are_refused() {
        assert!(Spec::parse(b"other").is_err());
        assert!(Spec::parse(b"tizenforge-root-switch 1\nhost zz\n").is_err());
        assert!(Spec::parse(b"tizenforge-root-switch 1\nunknown 00\n").is_err());
        let mut bad = sample();
        bad.token = "xyz".to_string();
        assert!(Spec::parse(&bad.encode()).is_err());
    }
}
