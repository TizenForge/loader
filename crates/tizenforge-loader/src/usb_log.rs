use crate::ffi::{self, Ptr};
use crate::fs::{cstring, join};
use alloc::format;
use core::ffi::{CStr, c_char, c_int};

const FOLDERS: &CStr = c"/opt/media/USBDrive*/tizenforge-logs";
const SETPGROUP: i16 = 2;

// Without root, a tester cannot read the data folder of an app. So when a USB drive has the folder tizenforge-logs, tail
// follows the logs of the app into a file there. tail ends after the process, and its own group lets it write the last
// lines of a process that the TV stops.
pub fn follow(data_dir: &str, package: &str) {
    // Larger than glob_t, posix_spawn_file_actions_t and posix_spawnattr_t.
    let (mut found, mut actions, mut attr) = ([0usize; 16], [0usize; 32], [0usize; 128]);
    let mut pid = 0;
    unsafe {
        let list = found.as_mut_ptr() as Ptr;
        if ffi::glob(FOLDERS.as_ptr(), 0, None, list) == 0 {
            // The second field of glob_t is the list of the paths.
            let folder = CStr::from_ptr(*(found[1] as *const *const c_char)).to_str().unwrap_or("");
            let file = cstring(&join(folder, &format!("{package}.log")));
            let logs = ["host.log", &format!("{package}.log"), "art.log"].map(|name| cstring(&join(data_dir, name)));
            let own = cstring(&format!("--pid={}", ffi::getpid()));
            let args = [c"tail", own.as_c_str(), c"-n", c"+1", c"-F", &logs[0], &logs[1], &logs[2]].map(CStr::as_ptr);
            let mut argv = [core::ptr::null::<c_char>(); 9];
            argv[..args.len()].copy_from_slice(&args);
            let (actions, attr) = (actions.as_mut_ptr() as Ptr, attr.as_mut_ptr() as Ptr);
            ffi::posix_spawn_file_actions_init(actions);
            ffi::posix_spawn_file_actions_addopen(actions, 1, file.as_ptr(), ffi::O_WRONLY | ffi::O_CREAT | ffi::O_APPEND, 0o666);
            ffi::posix_spawn_file_actions_addopen(actions, 2, c"/dev/null".as_ptr(), ffi::O_WRONLY, 0);
            ffi::posix_spawnattr_init(attr);
            ffi::posix_spawnattr_setflags(attr, SETPGROUP);
            let error: c_int = ffi::posix_spawnp(&mut pid, c"tail".as_ptr(), actions, attr, argv.as_ptr(), *ffi::environ());
            log!("host: the log goes to {}, error {error}", file.to_str().unwrap_or(""));
            ffi::posix_spawnattr_destroy(attr);
            ffi::posix_spawn_file_actions_destroy(actions);
        }
        ffi::globfree(list);
    }
}
