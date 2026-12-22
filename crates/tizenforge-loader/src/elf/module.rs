use super::format::ProgramHeader;
use super::symbols::{Name, Symbol, SymbolTable, Version};
use super::tls::TlsImage;
use crate::ffi::{self, Ptr};
use crate::lock;
use alloc::boxed::Box;
use alloc::ffi::CString;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::OnceCell;
use core::ffi::{c_char, c_int};
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering};

// The public part of struct link_map. It is the first field of Module, because code for glibc uses a handle as a link map.
#[repr(C)]
pub struct LinkMap {
    pub base: usize,
    pub name: *const c_char,
    pub dynamic: usize,
    pub next: AtomicPtr<Module>,
    pub previous: AtomicPtr<Module>,
}

#[repr(C)]
pub struct Module {
    pub link: LinkMap,
    pub path: CString,
    pub real_path: String,
    pub file_name: String,
    pub soname: Option<String>,
    pub start: usize,
    pub end: usize,
    pub entry: usize,
    pub segments: Box<[ProgramHeader]>,
    pub symbols: SymbolTable,
    pub tls: Option<TlsImage>,
    // The address of the ARM exception index and the number of its entries.
    pub exidx: Option<(usize, usize)>,
    pub links: OnceCell<Links>,
    pub published: AtomicBool,
    pub global: AtomicBool,
    pub nodelete: AtomicBool,
    pub closed: AtomicBool,
    pub opens: AtomicUsize,
}

pub struct Links {
    // The library or the program whose load also loaded this one.
    pub root: &'static Module,
    pub needed: Vec<&'static Module>,
    // The glibc handles of the TV libraries that this one needs.
    pub system: Vec<usize>,
}

impl PartialEq for Module {
    fn eq(&self, other: &Module) -> bool {
        ptr::eq(self, other)
    }
}

impl Module {
    pub fn base(&self) -> usize {
        self.link.base
    }

    pub fn handle(&self) -> Ptr {
        self as *const Module as Ptr
    }

    pub fn contains(&self, address: usize) -> bool {
        (self.start..self.end).contains(&address)
    }

    pub fn is_published(&self) -> bool {
        self.published.load(Ordering::Acquire)
    }

    pub fn is_global(&self) -> bool {
        self.global.load(Ordering::Acquire)
    }

    pub fn is_nodelete(&self) -> bool {
        self.nodelete.load(Ordering::Acquire)
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    pub fn is_open(&self) -> bool {
        self.opens.load(Ordering::Acquire) > 0
    }

    pub fn tls_id(&self) -> usize {
        self.tls.as_ref().map_or(0, TlsImage::id)
    }

    pub fn needed(&self) -> &[&'static Module] {
        self.links.get().map_or(&[], |links| &links.needed)
    }

    pub fn system(&self) -> &[usize] {
        self.links.get().map_or(&[], |links| &links.system)
    }

    // The library and the libraries it needs, breadth first, as ld.so searches them.
    pub fn group(&'static self) -> Vec<&'static Module> {
        reach(alloc::vec![self], |module| module.needed().iter())
    }

    pub fn open(&'static self, flags: c_int) {
        self.opens.fetch_add(1, Ordering::AcqRel);
        if flags & ffi::RTLD_NODELETE != 0 {
            self.nodelete.store(true, Ordering::Release);
        }
        if flags & ffi::RTLD_GLOBAL != 0 {
            for module in self.group() {
                module.global.store(true, Ordering::Release);
            }
        }
    }

    pub fn find(&'static self, name: &Name, version: Version) -> Option<Symbol> {
        self.symbols.find(name, version).map(|entry| Symbol { module: self, entry })
    }

    pub fn symbol(&'static self, name: &str) -> Option<usize> {
        self.find(&Name::new(name), Version::Default).map(|symbol| symbol.resolve())
    }

    fn as_link(&self) -> *mut Module {
        self as *const Module as *mut Module
    }
}

// All modules that the given ones lead to, breadth first.
pub fn reach<'a, I>(mut found: Vec<&'static Module>, next: impl Fn(&'static Module) -> I) -> Vec<&'static Module>
where
    I: Iterator<Item = &'a &'static Module>,
{
    let mut i = 0;
    while i < found.len() {
        for module in next(found[i]) {
            if !found.contains(module) {
                found.push(module);
            }
        }
        i += 1;
    }
    found
}

// A list that only grows at its end, because the unwinder and dladdr read it without the lock.
static MODULES: AtomicPtr<Module> = AtomicPtr::new(ptr::null_mut());

// Also the closed modules, because their code stays in memory.
pub fn all_modules() -> impl Iterator<Item = &'static Module> + Clone {
    let get = |link: &AtomicPtr<Module>| unsafe { link.load(Ordering::Acquire).as_ref() };
    core::iter::successors(get(&MODULES), move |module| get(&module.link.next))
}

pub fn modules() -> impl Iterator<Item = &'static Module> + Clone {
    all_modules().filter(|module| !module.is_closed())
}

pub fn module_at(address: usize) -> Option<&'static Module> {
    all_modules().find(|module| module.contains(address))
}

pub fn publish(module: &'static Module) {
    let last = all_modules().last();
    module.link.previous.store(last.map_or(ptr::null_mut(), Module::as_link), Ordering::Release);
    module.published.store(true, Ordering::Release);
    last.map_or(&MODULES, |last| &last.link.next).store(module.as_link(), Ordering::Release);
}

// The module stays in memory and keeps its own link, so a reader that stands on it finds the rest of the list.
pub fn unlink(module: &'static Module) {
    let mut links = core::iter::once(&MODULES).chain(all_modules().map(|m| &m.link.next));
    if let Some(link) = links.find(|link| link.load(Ordering::Acquire) == module.as_link()) {
        let next = module.link.next.load(Ordering::Acquire);
        if let Some(next) = unsafe { next.as_ref() } {
            next.link.previous.store(module.link.previous.load(Ordering::Acquire), Ordering::Release);
        }
        link.store(next, Ordering::Release);
    }
}

// Takes all modules out of the list, so that a program gets its own copies of the libraries.
pub struct Hidden(*mut Module);

pub fn hide_all() -> Hidden {
    Hidden(MODULES.swap(ptr::null_mut(), Ordering::AcqRel))
}

impl Hidden {
    pub fn restore(self) {
        MODULES.store(self.0, Ordering::Release);
    }

    // Deletes the TLS keys of the modules that a replaced program hides.
    pub fn release_tls(self) {
        let mut next = self.0;
        while let Some(module) = unsafe { next.as_ref() } {
            if let Some(tls) = &module.tls {
                tls.release();
            }
            next = module.link.next.load(Ordering::Acquire);
        }
    }
}

pub fn close_unused() {
    let kept = modules().filter(|m| m.is_nodelete() || m.is_global() || m.is_open()).collect();
    let used = reach(kept, |module| module.needed().iter());
    for module in modules().filter(|m| !used.contains(m)) {
        module.closed.store(true, Ordering::Release);
        log!("elf: closed {}", module.file_name);
    }
}

pub fn publish_group(root: &'static Module, members: impl Iterator<Item = &'static Module>, flags: c_int) {
    lock::with_lists(|| {
        members.for_each(publish);
        root.open(flags);
    });
}
