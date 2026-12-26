//! The host that the switch starts again with the requested context.

use crate::dotnet::{DotnetHost, quote};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

const HOST_DLL: &str = "bin/TizenForge.Loader.dll";
const NATIVE_HOST: &str = "bin/tfhost";

/// The host of the package that starts the switched launch.
pub enum AppHost {
    /// The .NET host of Tizen 4 and newer.
    Dotnet(DotnetHost),
    /// The native host executable of Tizen 3.
    Native(NativeHost),
}

/// The native Tizen 3 host executable of the package.
pub struct NativeHost {
    path: PathBuf,
}

impl AppHost {
    /// Finds the host of the package.
    ///
    /// A package with `bin/TizenForge.Loader.dll` uses the .NET host. A package with `bin/tfhost` uses the
    /// native host.
    pub fn open(package_root: &Path) -> Result<AppHost, String> {
        if package_root.join(HOST_DLL).is_file() {
            return Ok(AppHost::Dotnet(DotnetHost::open(package_root)?));
        }
        Ok(AppHost::Native(NativeHost::open(package_root)?))
    }

    /// The host file that the switch specification names.
    pub fn host_path(&self) -> &Path {
        match self {
            AppHost::Dotnet(host) => host.dll_path(),
            AppHost::Native(host) => host.path(),
        }
    }

    /// The executable and arguments that start the host.
    #[allow(dead_code)]
    pub fn command(&self) -> (PathBuf, Vec<String>) {
        match self {
            AppHost::Dotnet(host) => host.command(),
            AppHost::Native(host) => host.command(),
        }
    }

    /// All executables and arguments that can start the host, best first.
    pub fn commands(&self) -> Vec<(PathBuf, Vec<String>)> {
        match self {
            AppHost::Dotnet(host) => host.commands(),
            AppHost::Native(host) => vec![host.command()],
        }
    }

    /// Builds a foreground command for the root service that starts `libtfroot.so` in switch mode.
    ///
    /// It prints the confirmation of the switch on standard output and returns the exit code of the switch.
    pub fn switch_command(&self, package_root: &Path, data_dir: &Path, spec_path: &Path) -> String {
        match self {
            AppHost::Dotnet(host) => host.switch_command(package_root, data_dir, spec_path),
            AppHost::Native(host) => build_switch_commands(&[host.command()], package_root, data_dir, spec_path),
        }
    }
}

impl NativeHost {
    /// Finds `bin/tfhost` in `package_root`.
    pub fn open(package_root: &Path) -> Result<NativeHost, String> {
        let path = package_root.join(NATIVE_HOST);
        if !is_executable(&path) {
            return Err(format!("cannot find the native host in {}", path.display()));
        }
        Ok(NativeHost { path })
    }

    /// The native host file of the package.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The native host executable starts without arguments.
    pub fn command(&self) -> (PathBuf, Vec<String>) {
        (self.path.clone(), Vec::new())
    }
}

pub(crate) fn build_switch_commands(commands: &[(PathBuf, Vec<String>)], package_root: &Path, data_dir: &Path, spec_path: &Path) -> String {
    let attempts: Vec<String> = commands.iter().map(|command| build_switch_command(command, package_root, data_dir, spec_path)).collect();
    if attempts.len() <= 1 {
        return attempts.into_iter().next().unwrap_or_default();
    }
    // The shell starts the next host only when the previous shell command cannot start that file.
    let mut text = String::new();
    for (index, attempt) in attempts.iter().enumerate() {
        if index > 0 {
            text.push_str("if [ \"$rc\" = 126 ] || [ \"$rc\" = 127 ]; then ");
        }
        text.push_str(attempt);
        text.push_str("; rc=$?; ");
    }
    for _ in 1..attempts.len() {
        text.push_str("fi; ");
    }
    text.push_str("exit \"$rc\"");
    text
}

fn build_switch_command(command: &(PathBuf, Vec<String>), package_root: &Path, data_dir: &Path, spec_path: &Path) -> String {
    let (executable, arguments) = command;
    let mut arguments = arguments.clone();
    arguments.extend([
        "--library".to_string(),
        "libtfroot.so".to_string(),
        "--base-dir".to_string(),
        package_root.to_string_lossy().into_owned(),
        "--data-dir".to_string(),
        data_dir.to_string_lossy().into_owned(),
        "--".to_string(),
        "--tizenforge-switch".to_string(),
        spec_path.to_string_lossy().into_owned(),
    ]);
    let mut text = String::from("env XDG_RUNTIME_DIR=/run LD_LIBRARY_PATH=/usr/lib ");
    text.push_str(&quote(&executable.to_string_lossy()));
    for argument in arguments {
        text.push(' ');
        text.push_str(&quote(&argument));
    }
    text
}

fn is_executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_native_switch_command_starts_tfhost() {
        let host = AppHost::Native(NativeHost { path: PathBuf::from("/opt/usr/home/owner/apps_rw/org.example.t3/bin/tfhost") });
        assert_eq!(host.host_path(), Path::new("/opt/usr/home/owner/apps_rw/org.example.t3/bin/tfhost"));
        assert_eq!(host.command(), (PathBuf::from("/opt/usr/home/owner/apps_rw/org.example.t3/bin/tfhost"), Vec::new()));
        let command = host.switch_command(
            Path::new("/opt/usr/home/owner/apps_rw/org.example.t3"),
            Path::new("/opt/usr/home/owner/apps_rw/org.example.t3/data"),
            Path::new("/opt/usr/home/owner/apps_rw/org.example.t3/data/.tizenforge-switch-a.spec"),
        );
        assert_eq!(
            command,
            "env XDG_RUNTIME_DIR=/run LD_LIBRARY_PATH=/usr/lib /opt/usr/home/owner/apps_rw/org.example.t3/bin/tfhost --library libtfroot.so --base-dir /opt/usr/home/owner/apps_rw/org.example.t3 --data-dir /opt/usr/home/owner/apps_rw/org.example.t3/data -- --tizenforge-switch /opt/usr/home/owner/apps_rw/org.example.t3/data/.tizenforge-switch-a.spec"
        );
    }

    #[test]
    fn a_native_host_must_be_an_executable_file() {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!("tizenforge-apphost-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        assert!(NativeHost::open(&root).is_err());
        fs::create_dir_all(root.join("bin")).unwrap();
        let file = root.join("bin/tfhost");
        fs::write(&file, b"host").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(NativeHost::open(&root).is_err());
        assert!(AppHost::open(&root).is_err());
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        let host = AppHost::open(&root).unwrap();
        assert_eq!(host.host_path(), file);
        fs::remove_dir_all(&root).unwrap();
    }
}
