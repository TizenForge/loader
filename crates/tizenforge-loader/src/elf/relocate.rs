use super::format::Relocation;
use super::map::Pending;
use super::module::{Module, modules};
use super::shim;
use super::symbols::{Name, Symbol, Version, call_resolver};
use crate::memory::{add, read, write};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::Ordering;

const R_ARM_NONE: u32 = 0;
const R_ARM_ABS32: u32 = 2;
const R_ARM_REL32: u32 = 3;
const R_ARM_TLS_DTPMOD32: u32 = 17;
const R_ARM_TLS_DTPOFF32: u32 = 18;
const R_ARM_TLS_TPOFF32: u32 = 19;
const R_ARM_GLOB_DAT: u32 = 21;
const R_ARM_JUMP_SLOT: u32 = 22;
const R_ARM_RELATIVE: u32 = 23;
const R_ARM_IRELATIVE: u32 = 160;

// The libraries of the app in the search order of ld.so: the global libraries, and then the load group.
pub struct Scope(Vec<&'static Module>);

impl Scope {
    pub fn new(root: &'static Module) -> Scope {
        let mut order: Vec<&'static Module> = modules().filter(|m| m.is_global()).collect();
        for module in root.group() {
            if !order.contains(&module) {
                order.push(module);
            }
        }
        Scope(order)
    }

    fn find(&self, name: &Name, version: Version) -> Option<Symbol> {
        let symbol = self.0.iter().find_map(|m| m.find(name, version))?;
        if symbol.entry.is_unique() && !symbol.module.is_published() {
            // The process has one copy of such a symbol, for example of a static variable in a C++ template.
            // Its library stays open, because the libraries that use it do not need to list it.
            let first = modules().filter_map(|m| m.find(name, version)).find(|s| s.entry.is_unique());
            if let Some(first) = first {
                first.module.nodelete.store(true, Ordering::Release);
            }
            return first.or(Some(symbol));
        }
        Some(symbol)
    }
}

// An IFUNC resolver may run only after its module is relocated, so relocation defers it.
pub struct Deferred {
    place: usize,
    kind: u32,
    resolver: usize,
}

impl Deferred {
    pub fn resolve(self) {
        unsafe { apply(self.place, self.kind, call_resolver(self.resolver)) };
    }
}

unsafe fn apply(place: usize, kind: u32, address: usize) {
    match kind {
        R_ARM_ABS32 => add(place, address),
        R_ARM_REL32 => add(place, address.wrapping_sub(place)),
        _ => write(place, address),
    }
}

enum Target {
    // The relocation has no symbol.
    Base,
    Symbol(Symbol),
    // From glibc or from a shim.
    Address(usize),
}

struct Relocator<'a> {
    module: &'static Module,
    scope: &'a Scope,
    missing: Vec<String>,
    deferred: Vec<Deferred>,
    irelative: Vec<usize>,
}

// Relocates the library and protects its pages. Gives the relocations that need an IFUNC resolver.
pub fn relocate(pending: &Pending, scope: &Scope) -> Result<Vec<Deferred>, String> {
    let (module, d) = (pending.module, &pending.dynamic);
    let error = |text: String| format!("{}: {text}", module.file_name);
    let mut relocator = Relocator { module, scope, missing: Vec::new(), deferred: Vec::new(), irelative: Vec::new() };
    unsafe {
        relocate_relr(module.base(), d.relr, d.relrsz);
        for (table, size) in [(d.rel, d.relsz), (d.jmprel, d.pltrelsz)] {
            for entry in (table..table + size).step_by(Relocation::SIZE) {
                relocator.apply(entry).map_err(error)?;
            }
        }
    }
    let Relocator { mut missing, mut deferred, irelative, .. } = relocator;
    if !missing.is_empty() {
        missing.sort();
        missing.dedup();
        return Err(error(format!("undefined symbols {}", missing.join(" "))));
    }
    // The place holds the offset of the resolver until then.
    deferred.extend(irelative.into_iter().map(|place| {
        let resolver = module.base() + unsafe { read::<usize>(place) };
        Deferred { place, kind: R_ARM_IRELATIVE, resolver }
    }));
    pending.protect(deferred.iter().map(|d| d.place)).map_err(error)?;
    Ok(deferred)
}

unsafe fn relocate_relr(base: usize, table: usize, size: usize) {
    let mut next = 0;
    for address in (table..table + size).step_by(4) {
        let entry: usize = read(address);
        if entry & 1 == 0 {
            add(base + entry, base);
            next = base + entry + 4;
            continue;
        }
        (0..31).filter(|bit| entry >> (bit + 1) & 1 != 0).for_each(|bit| add(next + bit * 4, base));
        next += 31 * 4;
    }
}

impl Relocator<'_> {
    unsafe fn apply(&mut self, entry: usize) -> Result<(), String> {
        let relocation: Relocation = read(entry);
        let (base, kind, symbol) = (self.module.base(), relocation.kind(), relocation.symbol());
        let place = base + relocation.offset;
        match kind {
            R_ARM_NONE => {}
            R_ARM_RELATIVE => add(place, base),
            R_ARM_IRELATIVE => self.irelative.push(place),
            R_ARM_ABS32 | R_ARM_REL32 | R_ARM_GLOB_DAT | R_ARM_JUMP_SLOT => match self.target(symbol) {
                Target::Symbol(s) if s.entry.is_ifunc() => self.deferred.push(Deferred { place, kind, resolver: s.address() }),
                Target::Symbol(s) => apply(place, kind, s.address()),
                Target::Address(address) => apply(place, kind, address),
                Target::Base => apply(place, kind, 0),
            },
            R_ARM_TLS_DTPMOD32 => {
                let module = match self.target(symbol) {
                    Target::Symbol(s) => s.module.tls_id(),
                    Target::Address(_) => 0,
                    Target::Base => self.module.tls_id(),
                };
                if module == 0 {
                    return Err(String::from("TLS symbol outside our modules"));
                }
                write(place, module);
            }
            R_ARM_TLS_DTPOFF32 => {
                if let Target::Symbol(s) = self.target(symbol) {
                    add(place, s.entry.value);
                }
            }
            R_ARM_TLS_TPOFF32 => return Err(String::from("static TLS relocations are not supported")),
            other => return Err(format!("relocation type {other} is not supported")),
        }
        Ok(())
    }

    fn target(&mut self, i: usize) -> Target {
        if i == 0 {
            return Target::Base;
        }
        let module = self.module;
        let entry = module.symbols.entry(i);
        let name = Name::new(module.symbols.name(&entry));
        let version = module.symbols.version_name(i);
        let find = || self.scope.find(&name, version.map_or(Version::First, Version::Needed));
        let target = if entry.is_defined() {
            let can_replace = !entry.is_local() && entry.has_default_visibility();
            Some(Target::Symbol(can_replace.then(find).flatten().unwrap_or(Symbol { module, entry })))
        } else {
            find().map(Target::Symbol).or_else(|| shim::resolve(module.system(), name.text, version).map(Target::Address))
        };
        if target.is_none() && !entry.is_weak() {
            self.missing.push(match version {
                Some(version) => format!("{}@{version}", name.text),
                None => String::from(name.text),
            });
        }
        target.unwrap_or(Target::Address(0))
    }
}
