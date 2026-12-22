// With LOAD_ALL, the kernel would start the interpreter of a script natively, so UEP would refuse an unsigned
// interpreter and every unsigned program that the interpreter starts. Thus the loader starts the interpreter.
use crate::ffi::Argv;
use crate::fs::{File, cstring};
use alloc::ffi::CString;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::c_char;
use core::ptr::null;

pub struct Script {
    pub interpreter: String,
    _words: Vec<CString>,
    argv: Vec<*const c_char>,
}

impl Script {
    pub fn argv(&self) -> Argv {
        self.argv.as_ptr()
    }
}

// The arguments are those of the kernel: the interpreter, its option, the script and then argv[1..].
pub unsafe fn read(path: &str, argv: Argv) -> Option<Script> {
    let file = File::open(path).ok()?;
    let head = file.read(0, file.size().ok()?.min(256)).ok()?;
    let line = head.strip_prefix(b"#!")?;
    let line = core::str::from_utf8(&line[..line.iter().position(|&b| b == b'\n')?]).ok()?.trim();
    let (interpreter, option) = match line.split_once([' ', '\t']) {
        Some((name, option)) => (name, Some(option.trim()).filter(|option| !option.is_empty())),
        None => (line, None),
    };
    let mut words = Vec::from([cstring(interpreter)]);
    words.extend(option.map(cstring));
    // Bash refuses to run an unsigned script file, but it sources one.
    if matches!(interpreter.rsplit('/').next(), Some("sh" | "bash")) {
        words.extend([cstring("-c"), cstring(". \"$0\"")]);
    }
    words.push(cstring(path));
    let mut argv = argv;
    if !argv.is_null() && !(*argv).is_null() {
        argv = argv.add(1);
        while !(*argv).is_null() {
            words.push(CString::from(core::ffi::CStr::from_ptr(*argv)));
            argv = argv.add(1);
        }
    }
    let pointers = words.iter().map(|word| word.as_ptr()).chain([null()]).collect();
    Some(Script { interpreter: String::from(interpreter), _words: words, argv: pointers })
}
