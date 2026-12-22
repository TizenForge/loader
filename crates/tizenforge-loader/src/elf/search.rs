use super::module::Module;
use crate::exec::in_app_dirs;
use crate::ffi::{self, Ptr};
use crate::fs::{self, file_name};
use crate::lock::{self, LoadGuard, Registry};
use alloc::string::String;
use core::ffi::c_int;

static DIRS: Registry<String> = Registry::new();

pub fn add_search_dir(dir: &str) {
    let _guard = LoadGuard::take();
    lock::with_lists(|| unsafe { DIRS.get().push(String::from(dir)) });
}

pub fn locate(name: &str) -> Option<String> {
    if name.contains('/') {
        return fs::exists(name).then(|| String::from(name));
    }
    let _guard = LoadGuard::take();
    unsafe { DIRS.get() }.iter().map(|dir| fs::join(dir, name)).find(|path| fs::exists(path))
}

pub enum Source {
    // This loader must map the file at this path.
    App(String),
    // The result of dlopen, which is null after an error.
    Glibc(Ptr),
}

// The app has priority for a name that it brings, and glibc gets all other names. For a path, glibc gets the first try,
// because a second copy of a library that it has or can load would have its own global variables.
pub fn find_source(name: &str, flags: c_int) -> Source {
    let open = |flags| unsafe { ffi::dlopen(fs::cstring(name).as_ptr(), flags) };
    let Some(path) = locate(name) else {
        return Source::Glibc(open(flags));
    };
    if !name.contains('/') {
        return Source::App(path);
    }
    let handle = open(if is_app_file(&path) { flags | ffi::RTLD_NOLOAD } else { flags });
    if handle.is_null() { Source::App(path) } else { Source::Glibc(handle) }
}

fn is_app_file(path: &str) -> bool {
    fs::real_path(path).is_some_and(|real| in_app_dirs(&real) || in_search_dirs(&real))
}

fn in_search_dirs(path: &str) -> bool {
    let _guard = LoadGuard::take();
    unsafe { DIRS.get() }.iter().filter_map(|dir| fs::real_path(dir)).any(|dir| fs::is_inside(path, &dir))
}

// As ld.so: a name without a slash is a file name or a soname, and a path is the file itself.
pub fn find_loaded(name: &str, known: impl Iterator<Item = &'static Module> + Clone) -> Option<&'static Module> {
    let short = file_name(name);
    let by_name = || known.clone().find(|m| m.file_name == short).or_else(|| known.clone().find(|m| m.soname.as_deref() == Some(short)));
    if !name.contains('/') {
        if let Some(module) = by_name() {
            return Some(module);
        }
    }
    let real = fs::real_path(&locate(name)?)?;
    known.clone().find(|m| m.real_path == real)
}
