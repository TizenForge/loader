//! The start steps for checks that cannot read `host.log`.

use std::fs;
use std::path::{Path, PathBuf};

/// Writes one empty file for each start step.
pub struct Trace {
    prefix: std::ffi::OsString,
}

impl Trace {
    /// Reads the request file and checks the token of its first line.
    pub fn open(request: &Path) -> Option<Trace> {
        let text = fs::read_to_string(request).ok()?;
        let token = text.lines().next()?.trim();
        if token.len() != 32 || !token.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)) {
            return None;
        }
        let mut base = request.to_path_buf();
        base.set_extension("");
        let mut prefix = base.into_os_string();
        prefix.push(format!(".{token}.step."));
        Some(Trace { prefix })
    }

    /// Writes the file of one step.
    pub fn step(&self, step: &str) {
        let mut path = self.prefix.clone();
        path.push(step_name(step));
        let _ = fs::write(PathBuf::from(path), "");
    }
}

/// Limits the step name to the characters that are safe in a file name.
pub fn step_name(step: &str) -> String {
    let mut name = String::new();
    for character in step.chars() {
        if name.chars().count() == 120 {
            break;
        }
        let safe = character.is_ascii_alphanumeric() || character == '.' || character == '-';
        if safe || name.is_empty() || !name.ends_with('_') {
            name.push(if safe { character } else { '_' });
        }
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn temporary(name: &str) -> PathBuf {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        std::env::temp_dir().join(format!("tizenforge-host-test-{}-{}-{name}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))
    }

    #[test]
    fn the_trace_writes_steps_for_a_valid_token() {
        let request = temporary("trace.request");
        let token = "a".repeat(32);
        fs::write(&request, format!("{token}\nbody\n")).unwrap();
        let trace = Trace::open(&request).unwrap();
        trace.step("dotnet");
        trace.step("error.a/b: c");
        let mut base = request.clone();
        base.set_extension("");
        let directory = base.parent().unwrap().to_path_buf();
        let stem = base.file_name().unwrap().to_string_lossy().into_owned();
        let first = directory.join(format!("{stem}.{token}.step.dotnet"));
        let second = directory.join(format!("{stem}.{token}.step.error.a_b_c"));
        assert!(first.exists());
        assert!(second.exists());
        for path in [&request, &first, &second] {
            let _ = fs::remove_file(path);
        }
    }

    #[test]
    fn a_bad_token_gives_no_trace() {
        let request = temporary("bad.request");
        fs::write(&request, format!("../{}\n", "a".repeat(29))).unwrap();
        assert!(Trace::open(&request).is_none());
        fs::write(&request, format!("{}\n", "A".repeat(32))).unwrap();
        assert!(Trace::open(&request).is_none());
        fs::write(&request, format!("{}\n", "g".repeat(32))).unwrap();
        assert!(Trace::open(&request).is_none());
        let _ = fs::remove_file(&request);
    }

    #[test]
    fn step_names_are_sanitized_and_limited() {
        assert_eq!(step_name("dotnet"), "dotnet");
        assert_eq!(step_name("error.a/b: c"), "error.a_b_c");
        assert_eq!(step_name("a\u{e9}"), "a_");
        assert_eq!(step_name(&"a".repeat(200)).len(), 120);
        assert_eq!(step_name("//"), "_");
    }
}
