use super::error;
use super::format::{PF_X, PT_INTERP, PT_LOAD};
use super::map::Pending;
use super::module::{Links, Module, all_modules, hide_all, modules, publish_group};
use super::relocate::{Deferred, Scope, relocate};
use super::search::{Source, find_loaded, find_source, locate};
use super::tls::set_program_tls;
use crate::ffi::{self, Argv};
use crate::lock::{self, LoadGuard, Registry};
use crate::memory::read;
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::{c_char, c_int};
use core::ptr;
use core::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

static ARGC: AtomicUsize = AtomicUsize::new(0);
static ARGV: AtomicPtr<*const c_char> = AtomicPtr::new(ptr::null_mut());

struct Destructors {
    module: &'static Module,
    array: usize,
    count: usize,
    last: usize,
}

// In the order of the constructors. Only a program runs them, at its end.
static DESTRUCTORS: Registry<Destructors> = Registry::new();

// For the constructors.
pub fn set_arguments(argc: usize, argv: Argv) {
    ARGC.store(argc, Ordering::Release);
    ARGV.store(argv.cast_mut(), Ordering::Release);
}

pub fn load_library(name: &str, flags: c_int) -> Result<&'static Module, String> {
    let _guard = LoadGuard::take();
    if let Some(module) = find_loaded(name, modules()) {
        module.open(flags);
        return Ok(module);
    }
    let group = Group::load(name)?;
    if group.root().segments.iter().any(|segment| segment.kind == PT_INTERP) {
        return Err(format!("{name}: cannot load a program as a library"));
    }
    group.publish(flags);
    Ok(group.start())
}

// After a fork, a program that replaces the process must get its own copies of the
// libraries: the old copies keep the state of the parent, for example a running ART.
// A failed load gives the old libraries back. `replace` runs between the load and the constructors.
pub fn load_program(name: &str, replace: impl FnOnce()) -> Result<&'static Module, String> {
    let _guard = LoadGuard::take();
    let old = hide_all();
    match Group::load(name).and_then(Group::check_program) {
        Ok(group) => {
            group.publish(ffi::RTLD_GLOBAL);
            lock::with_lists(|| unsafe { DESTRUCTORS.get().clear() });
            old.release_tls();
            set_program_tls(group.root().tls.as_ref());
            replace();
            Ok(group.start())
        }
        Err(e) => {
            old.restore();
            Err(e)
        }
    }
}

// A library and the libraries it needs from the search folders, without those that are already loaded.
struct Group {
    name: String,
    members: Vec<Pending>,
    started: u64,
    mapped: u64,
    relocated: u64,
}

enum Library {
    Ours(&'static Module),
    System(usize),
}

impl Group {
    // Like ld.so: maps the whole group first and then relocates it. Only a complete group becomes visible
    // to dlopen and to the symbol search.
    fn load(name: &str) -> Result<Group, String> {
        let started = ffi::now_us();
        let mut group = Group::prepare(name, started, false)?;
        // The load of a closed library replaces its old memory, so it happens only after a complete load at another address.
        if group.members.iter().any(|pending| pending.closed_copy().is_some()) {
            drop(group);
            group = Group::prepare(name, started, true)?;
        }
        Ok(group)
    }

    fn prepare(name: &str, started: u64, reuse: bool) -> Result<Group, String> {
        let members = map_all(name, reuse)?;
        let mapped = ffi::now_us();
        let scope = Scope::new(members[0].module);
        let mut deferred = Vec::new();
        for pending in &members {
            deferred.extend(relocate(pending, &scope)?);
        }
        deferred.into_iter().for_each(Deferred::resolve);
        Ok(Group { name: String::from(name), members, started, mapped, relocated: ffi::now_us() })
    }

    fn root(&self) -> &'static Module {
        self.members[0].module
    }

    // Local-exec TLS reads the thread pointer of the host process, where the loader cannot give it the program layout.
    fn check_program(self) -> Result<Group, String> {
        let root = self.root();
        if root.tls.is_some() && (has_thread_pointer_access(root) || root.symbols.has_undefined("__aeabi_read_tp")) {
            return Err(format!("{}: thread-local variables with a fixed thread pointer offset are not supported", self.name));
        }
        Ok(self)
    }

    fn publish(&self, flags: c_int) {
        for Module { start, end, file_name, .. } in self.members.iter().map(|pending| pending.module) {
            // The unwinder output of a crash has only addresses, so the log must give the place of each library.
            log!("elf: 0x{start:08x}-0x{end:08x} {file_name}");
        }
        publish_group(self.root(), self.members.iter().map(|pending| pending.module), flags);
    }

    // Runs the constructors of the dependencies before those of the libraries that need them.
    fn start(self) -> &'static Module {
        let mut done = alloc::vec![false; self.members.len()];
        (0..self.members.len()).for_each(|i| self.construct(i, &mut done));
        let Group { name, members, started, mapped, relocated } = &self;
        log!(
            "elf: loaded {name} and {} more libraries in {} ms: map {}, relocate {}, init {}",
            members.len() - 1,
            (ffi::now_us() - started) / 1000,
            (mapped - started) / 1000,
            (relocated - mapped) / 1000,
            (ffi::now_us() - relocated) / 1000
        );
        self.root()
    }

    fn construct(&self, i: usize, done: &mut [bool]) {
        if core::mem::replace(&mut done[i], true) {
            return;
        }
        for needed in self.members[i].module.needed() {
            if let Some(j) = self.members.iter().position(|pending| pending.module == *needed) {
                self.construct(j, done);
            }
        }
        unsafe { run_constructors(&self.members[i]) };
    }
}

// The ARM TLS layout reads the thread pointer with MRC p15, 0, Rt, c13, c0, 3.
// On older ARM kernels, __aeabi_read_tp uses the helper at 0xffff0fe0, with mvn r0, #0xf000 and sub pc, r0, #0x1f.
fn has_thread_pointer_access(module: &Module) -> bool {
    const MRC_READ_THREAD_POINTER: u32 = 0x0E1D_0F70;
    const MRC_MASK: u32 = 0x0FFF_0FFF;
    const MVN_HELPER: u32 = 0x03E0_0A0F;
    const SUB_PC_HELPER: u32 = 0x0240_F01F;
    const CONDITION_MASK: u32 = 0x0FFF_FFFF;
    let segments = module.segments.iter().filter(|segment| segment.kind == PT_LOAD && segment.flags & PF_X != 0);
    let mut candidates = Vec::new();
    let mut literals = Vec::new();
    for segment in segments {
        let start = module.base() + segment.vaddr;
        let count = segment.filesz / 4;
        let word = |i: usize| unsafe { read::<u32>(start + i * 4) };
        for i in 0..count {
            let instruction = word(i);
            if instruction & MRC_MASK == MRC_READ_THREAD_POINTER
                || (instruction & CONDITION_MASK == MVN_HELPER && i + 1 < count && word(i + 1) & CONDITION_MASK == SUB_PC_HELPER)
            {
                candidates.push(start + i * 4);
            }
            if let Some(target) = pc_relative_load_target(start + i * 4, instruction) {
                literals.push(target);
            }
        }
    }
    candidates.iter().any(|address| !literals.contains(address))
}

// A32 ldr Rt, [pc, #+/-imm] reads a literal word from the text segment.
fn pc_relative_load_target(address: usize, instruction: u32) -> Option<usize> {
    const MASK: u32 = 0x0F7F_0000;
    const PATTERN: u32 = 0x051F_0000;
    if instruction & MASK != PATTERN {
        return None;
    }
    let offset = (instruction & 0xFFF) as isize;
    let base = (address + 8) as isize;
    let target = if instruction & 0x0080_0000 != 0 { base.wrapping_add(offset) } else { base.wrapping_sub(offset) };
    (target >= 0).then_some(target as usize)
}

// A closed library keeps its destructors until another copy takes its place.
fn add_destructors(Pending { module, dynamic: d, .. }: &Pending) {
    let destructors = Destructors { module, array: d.fini_array, count: d.fini_arraysz / 4, last: d.fini };
    lock::with_lists(|| unsafe {
        DESTRUCTORS.get().retain(|old| all_modules().any(|m| m == old.module));
        DESTRUCTORS.get().push(destructors);
    });
}

pub unsafe fn run_destructors() {
    while let Some(Destructors { array, count, last, .. }) = lock::with_lists(|| DESTRUCTORS.get().pop()) {
        let functions = (0..count).rev().map(|i| read(array + i * 4)).chain([last]);
        for address in functions.filter(|&address| address != 0 && address != usize::MAX) {
            let destructor: unsafe extern "C" fn() = core::mem::transmute(address);
            destructor();
        }
    }
}

unsafe fn run_constructors(pending: &Pending) {
    add_destructors(pending);
    let d = &pending.dynamic;
    let call = |address: usize| {
        let constructor: unsafe extern "C" fn(usize, Argv, Argv) = core::mem::transmute(address);
        constructor(ARGC.load(Ordering::Acquire), ARGV.load(Ordering::Acquire), *ffi::environ());
    };
    if d.init != 0 {
        call(d.init);
    }
    for i in 0..d.init_arraysz / 4 {
        let address: usize = read(d.init_array + i * 4);
        if address != 0 && address != usize::MAX {
            call(address);
        }
    }
}

// The first member is the library itself.
fn map_all(name: &str, reuse: bool) -> Result<Vec<Pending>, String> {
    let mut members: Vec<Pending> = Vec::new();
    let mut libraries: Vec<(String, Library)> = Vec::new();
    let mut queue = VecDeque::from([String::from(name)]);
    while let Some(lib) = queue.pop_front() {
        if lib.starts_with("ld-linux") || libraries.iter().any(|(name, _)| *name == lib) {
            continue;
        }
        if let Some(module) = find_loaded(&lib, members.iter().map(|pending| pending.module).chain(modules())) {
            libraries.push((lib, Library::Ours(module)));
            continue;
        }
        // glibc got its try for the library itself before this load.
        let source = match members.is_empty() {
            true => Source::App(locate(&lib).ok_or_else(|| format!("{lib}: not found"))?),
            false => find_dependency(&lib)?,
        };
        let library = match source {
            Source::App(path) => {
                let pending = Pending::map(&path, reuse)?;
                let module = pending.module;
                queue.extend(pending.dynamic.needed.iter().cloned());
                members.push(pending);
                Library::Ours(module)
            }
            Source::Glibc(handle) => Library::System(handle as usize),
        };
        libraries.push((lib, library));
    }
    let Some(root) = members.first().map(|pending| pending.module) else {
        return Err(format!("{name}: not a library of the app"));
    };
    for Pending { module, dynamic, .. } in &members {
        let mut links = Links { root, needed: Vec::new(), system: Vec::new() };
        for lib in &dynamic.needed {
            match libraries.iter().find(|(name, _)| name == lib) {
                Some((_, Library::Ours(module))) => links.needed.push(module),
                Some((_, Library::System(handle))) => links.system.push(*handle),
                None => {}
            }
        }
        let _ = module.links.set(links);
    }
    Ok(members)
}

fn find_dependency(lib: &str) -> Result<Source, String> {
    match find_source(lib, ffi::RTLD_NOW | ffi::RTLD_GLOBAL) {
        Source::Glibc(handle) if handle.is_null() => {
            Err(format!("{lib}: not found in the search folders, and dlopen failed: {}", error::of_glibc()))
        }
        source => Ok(source),
    }
}
