//! The CoreCLR host that starts `TizenForge.Loader.dll` with the runtime of the TV.
//!
//! The host finds the CoreCLR runtime on the TV, loads `libcoreclr.so`, and calls the CoreCLR
//! hosting API with the assemblies of the runtime and the app folder.

use std::collections::HashSet;
use std::ffi::{CStr, CString, OsString, c_char, c_int, c_void};
use std::fs;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

const USAGE: &str = "usage: tfdotnet TizenForge.Loader.dll [arguments...]";
const APP_DOMAIN: &CStr = c"TizenForge";
const CORECLR_LIBRARY: &str = "libcoreclr.so";
const CORE_LIBRARY: &str = "System.Private.CoreLib.dll";
const RUNTIME_BASES: [&str; 3] =
    ["/usr/share/dotnet/shared/Microsoft.NETCore.App", "/usr/share/dotnet.tizen/netcoreapp", "/usr/share/dotnet.tizen"];
const RTLD_NOW: c_int = 2;
const RTLD_GLOBAL: c_int = 0x100;

#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlerror() -> *mut c_char;
}

type InitializeFn = unsafe extern "C" fn(
    *const c_char,
    *const c_char,
    c_int,
    *const *const c_char,
    *const *const c_char,
    *mut *mut c_void,
    *mut u32,
) -> c_int;
type ExecuteAssemblyFn = unsafe extern "C" fn(*mut c_void, u32, c_int, *const *const c_char, *const c_char, *mut u32) -> c_int;
type ShutdownFn = unsafe extern "C" fn(*mut c_void, u32, *mut c_int) -> c_int;

/// Runs the host with the arguments after the program name and returns the process exit code.
pub fn run(arguments: &[Vec<u8>]) -> c_int {
    if arguments.is_empty() {
        eprintln!("{USAGE}");
        return 2;
    }
    match start(arguments) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("tfdotnet: {message}");
            1
        }
    }
}

fn start(arguments: &[Vec<u8>]) -> Result<c_int, String> {
    let assembly_arg = PathBuf::from(OsString::from_vec(arguments[0].clone()));
    let assembly =
        fs::canonicalize(&assembly_arg).map_err(|error| format!("cannot resolve the assembly {}: {error}", assembly_arg.display()))?;
    let app_dir = assembly.parent().ok_or_else(|| format!("the assembly {} has no folder", assembly.display()))?.to_path_buf();
    let runtime = find_runtime_dir(&RUNTIME_BASES).ok_or_else(|| "cannot find the .NET runtime".to_string())?;

    let coreclr_path = runtime.join(CORECLR_LIBRARY);
    let coreclr = cstring(coreclr_path.as_os_str().as_bytes(), "library path")?;
    // SAFETY: the path is a valid C string and the flags are valid dlopen flags.
    let handle = unsafe { dlopen(coreclr.as_ptr(), RTLD_NOW | RTLD_GLOBAL) };
    if handle.is_null() {
        return Err(format!("cannot load {}: {}", coreclr_path.display(), dl_error()));
    }
    let initialize = load_initialize(handle)?;
    let execute = load_execute(handle)?;
    let shutdown = load_shutdown(handle);

    let tpa = trusted_platform_assemblies(&runtime, &app_dir);
    let native_dirs = join_paths(&runtime, &app_dir);
    let tpa_c = cstring(&tpa, "trusted platform assemblies")?;
    let app_c = cstring(app_dir.as_os_str().as_bytes(), "app folder")?;
    let native_c = cstring(&native_dirs, "native search folders")?;
    let keys: [&CStr; 4] = [c"TRUSTED_PLATFORM_ASSEMBLIES", c"APP_PATHS", c"APP_NI_PATHS", c"NATIVE_DLL_SEARCH_DIRECTORIES"];
    let values: [&CString; 4] = [&tpa_c, &app_c, &app_c, &native_c];
    let key_pointers: Vec<*const c_char> = keys.iter().map(|key| key.as_ptr()).collect();
    let value_pointers: Vec<*const c_char> = values.iter().map(|value| value.as_ptr()).collect();

    let executable = fs::read_link("/proc/self/exe").map(OsString::from).unwrap_or_else(|_| OsString::from("/proc/self/exe"));
    let executable_c = cstring(executable.as_bytes(), "executable path")?;

    let mut host_handle: *mut c_void = std::ptr::null_mut();
    let mut domain_id: u32 = 0;
    // SAFETY: all arrays and strings stay valid for the call, and the pointers have their documented types.
    let result = unsafe {
        initialize(
            executable_c.as_ptr(),
            APP_DOMAIN.as_ptr(),
            key_pointers.len() as c_int,
            key_pointers.as_ptr(),
            value_pointers.as_ptr(),
            &mut host_handle,
            &mut domain_id,
        )
    };
    if result != 0 {
        return Err(format!("coreclr_initialize failed with 0x{:08x}", result as u32));
    }

    let managed: Vec<CString> = arguments[1..].iter().map(|argument| cstring(argument, "argument")).collect::<Result<_, _>>()?;
    let mut managed_pointers: Vec<*const c_char> = managed.iter().map(|argument| argument.as_ptr()).collect();
    managed_pointers.push(std::ptr::null());
    let assembly_c = cstring(assembly.as_os_str().as_bytes(), "assembly path")?;
    let mut exit_code: u32 = u32::MAX;
    // SAFETY: the host handle and domain id come from `coreclr_initialize`, and the argument array
    // holds valid C strings that stay alive for the call.
    let result =
        unsafe { execute(host_handle, domain_id, managed.len() as c_int, managed_pointers.as_ptr(), assembly_c.as_ptr(), &mut exit_code) };
    if result != 0 {
        return Err(format!("coreclr_execute_assembly failed with 0x{:08x}", result as u32));
    }
    if let Some(shutdown) = shutdown {
        let mut latched: c_int = 0;
        // SAFETY: the host handle and domain id come from `coreclr_initialize`.
        let _ = unsafe { shutdown(host_handle, domain_id, &mut latched) };
    }
    Ok(exit_code as c_int)
}

fn load_initialize(handle: *mut c_void) -> Result<InitializeFn, String> {
    // SAFETY: the handle comes from dlopen and the symbol name is a valid C string.
    let pointer = unsafe { dlsym(handle, c"coreclr_initialize".as_ptr()) };
    if pointer.is_null() {
        return Err("libcoreclr.so has no coreclr_initialize".to_string());
    }
    // SAFETY: the CoreCLR symbol has this C signature.
    Ok(unsafe { std::mem::transmute::<*mut c_void, InitializeFn>(pointer) })
}

fn load_execute(handle: *mut c_void) -> Result<ExecuteAssemblyFn, String> {
    // SAFETY: the handle comes from dlopen and the symbol name is a valid C string.
    let pointer = unsafe { dlsym(handle, c"coreclr_execute_assembly".as_ptr()) };
    if pointer.is_null() {
        return Err("libcoreclr.so has no coreclr_execute_assembly".to_string());
    }
    // SAFETY: the CoreCLR symbol has this C signature.
    Ok(unsafe { std::mem::transmute::<*mut c_void, ExecuteAssemblyFn>(pointer) })
}

fn load_shutdown(handle: *mut c_void) -> Option<ShutdownFn> {
    // SAFETY: the handle comes from dlopen and the symbol name is a valid C string.
    let pointer = unsafe { dlsym(handle, c"coreclr_shutdown_2".as_ptr()) };
    if pointer.is_null() {
        return None;
    }
    // SAFETY: the CoreCLR symbol has this C signature when the runtime provides it.
    Some(unsafe { std::mem::transmute::<*mut c_void, ShutdownFn>(pointer) })
}

fn dl_error() -> String {
    // SAFETY: dlerror returns a NUL-terminated string or null.
    let pointer = unsafe { dlerror() };
    if pointer.is_null() {
        "dlopen failed".to_string()
    } else {
        // SAFETY: the pointer is a valid NUL-terminated string.
        unsafe { CStr::from_ptr(pointer) }.to_string_lossy().into_owned()
    }
}

fn cstring(bytes: &[u8], name: &str) -> Result<CString, String> {
    CString::new(bytes).map_err(|_| format!("the {name} contains NUL"))
}

fn find_runtime_dir(bases: &[&str]) -> Option<PathBuf> {
    for base in bases {
        let base_path = Path::new(base);
        let mut found: Vec<(Vec<u64>, PathBuf)> = Vec::new();
        if is_runtime_dir(base_path) {
            found.push((Vec::new(), base_path.to_path_buf()));
        }
        if let Ok(entries) = fs::read_dir(base_path) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !is_runtime_dir(&path) {
                    continue;
                }
                let name = entry.file_name();
                let Some(name) = name.to_str() else {
                    continue;
                };
                found.push((parse_version(name), path));
            }
        }
        found.sort_by(|left, right| left.0.cmp(&right.0));
        if let Some((_, path)) = found.pop() {
            return Some(fs::canonicalize(&path).unwrap_or(path));
        }
    }
    None
}

fn is_runtime_dir(path: &Path) -> bool {
    path.join(CORECLR_LIBRARY).is_file() && path.join(CORE_LIBRARY).is_file()
}

fn parse_version(name: &str) -> Vec<u64> {
    name.split(['.', '-'])
        .map(|part| {
            let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().unwrap_or(0)
        })
        .collect()
}

fn trusted_platform_assemblies(runtime_dir: &Path, app_dir: &Path) -> Vec<u8> {
    let mut seen: HashSet<Vec<u8>> = HashSet::new();
    let mut paths: Vec<Vec<u8>> = Vec::new();
    for directory in [runtime_dir, app_dir] {
        let Ok(entries) = fs::read_dir(directory) else {
            continue;
        };
        let mut names: Vec<OsString> = entries.flatten().map(|entry| entry.file_name()).collect();
        names.sort();
        for name in names {
            if !name.as_bytes().ends_with(b".dll") {
                continue;
            }
            let path = directory.join(&name);
            if !path.is_file() {
                continue;
            }
            if !seen.insert(name.as_bytes().to_vec()) {
                continue;
            }
            paths.push(path.as_os_str().as_bytes().to_vec());
        }
    }
    let mut joined = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        if index > 0 {
            joined.push(b':');
        }
        joined.extend_from_slice(path);
    }
    joined
}

fn join_paths(first: &Path, second: &Path) -> Vec<u8> {
    let mut joined = first.as_os_str().as_bytes().to_vec();
    joined.push(b':');
    joined.extend_from_slice(second.as_os_str().as_bytes());
    joined
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Temp(PathBuf);

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn temp_dir(name: &str) -> Temp {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_nanos()).unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "tizenforge-dotnet-host-{name}-{}-{nanos}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Temp(path)
    }

    fn runtime_files(directory: &Path) {
        fs::create_dir_all(directory).unwrap();
        fs::write(directory.join(CORECLR_LIBRARY), b"coreclr").unwrap();
        fs::write(directory.join(CORE_LIBRARY), b"corelib").unwrap();
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(parse_version("6.0.9") > parse_version("3.1.3"));
        assert!(parse_version("10.0.0") > parse_version("6.0.9"));
        assert!(parse_version("2.1.10") > parse_version("2.1.4"));
    }

    #[test]
    fn the_runtime_picker_uses_the_newest_version_of_the_first_base() {
        let base = temp_dir("bases");
        let first = base.0.join("first");
        let second = base.0.join("second");
        runtime_files(&first.join("2.1.4"));
        runtime_files(&first.join("6.0.9"));
        runtime_files(&first.join("3.1.3"));
        runtime_files(&first.join("10.0.0"));
        let not_runtime = first.join("9.9.9");
        fs::create_dir_all(&not_runtime).unwrap();
        runtime_files(&second.join("20.0.0"));
        let first_text = first.to_str().unwrap();
        let second_text = second.to_str().unwrap();
        let picked = find_runtime_dir(&[first_text, second_text]).unwrap();
        assert_eq!(picked, fs::canonicalize(first.join("10.0.0")).unwrap());
    }

    #[test]
    fn the_runtime_picker_accepts_a_direct_runtime_folder() {
        let base = temp_dir("direct");
        runtime_files(&base.0);
        let text = base.0.to_str().unwrap();
        let picked = find_runtime_dir(&[text]).unwrap();
        assert_eq!(picked, fs::canonicalize(&base.0).unwrap());
    }

    #[test]
    fn the_trusted_platform_assemblies_are_sorted_and_deduplicated() {
        let base = temp_dir("tpa");
        let runtime = base.0.join("runtime");
        let app = base.0.join("app");
        fs::create_dir_all(&runtime).unwrap();
        fs::create_dir_all(&app).unwrap();
        fs::write(runtime.join("System.Runtime.dll"), b"runtime").unwrap();
        fs::write(runtime.join("System.Private.CoreLib.dll"), b"corelib").unwrap();
        fs::write(runtime.join("libcoreclr.so"), b"coreclr").unwrap();
        fs::write(app.join("TizenForge.Loader.dll"), b"loader").unwrap();
        fs::write(app.join("System.Runtime.dll"), b"app").unwrap();
        fs::create_dir(app.join("folder.dll")).unwrap();
        let tpa = trusted_platform_assemblies(&runtime, &app);
        let text = String::from_utf8(tpa).unwrap();
        assert_eq!(
            text,
            format!(
                "{}/System.Private.CoreLib.dll:{}/System.Runtime.dll:{}/TizenForge.Loader.dll",
                runtime.display(),
                runtime.display(),
                app.display()
            )
        );
    }

    #[test]
    fn paths_join_with_a_colon() {
        assert_eq!(join_paths(Path::new("/usr/share/dotnet"), Path::new("/opt/app")), b"/usr/share/dotnet:/opt/app");
    }

    #[test]
    fn a_missing_assembly_is_an_error() {
        let base = temp_dir("missing");
        let missing = base.0.join("TizenForge.Loader.dll");
        assert!(start(&[missing.as_os_str().as_bytes().to_vec()]).is_err());
        assert_eq!(run(&[]), 2);
    }
}
