use super::format::{Dynamic, SymbolEntry, SymbolVersion};
use super::module::Module;
use super::tls::{TlsIndex, tls_get_addr};
use crate::ffi;
use crate::memory::{is_text, read, text};
use alloc::vec::Vec;
use core::ffi::c_ulong;

const FIRST_VERSION: usize = 2;

// The rules of ld.so for a symbol that has versions. A library without versions matches each of them.
#[derive(Clone, Copy)]
pub enum Version<'a> {
    // For dlsym: the default version.
    Default,
    // For a reference without a version: the first version, because the linker saw a library that had none.
    First,
    // For a reference with a version: this version, or a symbol that has none.
    Needed(&'a str),
    // For dlvsym: only this version.
    Exact(&'a str),
}

// A symbol name with its two hash values. Only a few libraries without DT_GNU_HASH need the SysV value.
pub struct Name<'a> {
    pub text: &'a str,
    gnu: u32,
    sysv: u32,
}

impl<'a> Name<'a> {
    pub fn new(text: &'a str) -> Name<'a> {
        let gnu = text.bytes().fold(5381u32, |h, c| h.wrapping_mul(33).wrapping_add(c as u32));
        let sysv = text.bytes().fold(0u32, |h, c| {
            let h = (h << 4).wrapping_add(c as u32);
            let high = h & 0xf000_0000;
            (h ^ high >> 24) & !high
        });
        Name { text, gnu, sysv }
    }
}

#[derive(Clone, Copy)]
pub struct Symbol {
    pub module: &'static Module,
    pub entry: SymbolEntry,
}

impl Symbol {
    pub fn address(&self) -> usize {
        if self.entry.is_absolute() { self.entry.value } else { self.module.base() + self.entry.value }
    }

    // Only for a symbol of a relocated library.
    pub fn resolve(&self) -> usize {
        if self.entry.is_thread_local() {
            return unsafe { tls_get_addr(&TlsIndex { module: self.module.tls_id(), offset: self.entry.value }) as usize };
        }
        if self.entry.is_ifunc() {
            return unsafe { call_resolver(self.address()) };
        }
        self.address()
    }
}

pub unsafe fn call_resolver(address: usize) -> usize {
    let resolver: unsafe extern "C" fn(c_ulong) -> usize = core::mem::transmute(address);
    resolver(ffi::getauxval(ffi::AT_HWCAP))
}

// The dynamic symbols of a library with their hash tables. An address of 0 is an absent table.
pub struct SymbolTable {
    base: usize,
    entries: usize,
    strings: usize,
    sysv_hash: usize,
    gnu_hash: Option<GnuHash>,
    versym: usize,
    version_names: Vec<usize>,
}

struct GnuHash {
    buckets: usize,
    bucket_count: usize,
    chains: usize,
    first: usize,
    bloom: usize,
    bloom_words: u32,
    bloom_shift: u32,
}

impl GnuHash {
    unsafe fn read(table: usize) -> GnuHash {
        let bucket_count = read::<usize>(table);
        let bloom_words = read::<u32>(table + 8);
        let bloom = table + 16;
        let buckets = bloom + bloom_words as usize * 4;
        GnuHash {
            buckets,
            bucket_count,
            chains: buckets + bucket_count * 4,
            first: read(table + 4),
            bloom,
            bloom_words,
            bloom_shift: read(table + 12),
        }
    }

    // The bloom filter rejects most names that the library does not have, without a read of its symbols.
    unsafe fn can_have(&self, hash: u32) -> bool {
        if self.bucket_count == 0 || self.bloom_words == 0 {
            return false;
        }
        let word: u32 = read(self.bloom + ((hash / 32) % self.bloom_words) as usize * 4);
        word >> (hash % 32) & word >> ((hash >> self.bloom_shift) % 32) & 1 != 0
    }

    unsafe fn bucket(&self, i: usize) -> usize {
        read(self.buckets + i * 4)
    }

    // Bit 0 marks the last symbol of a bucket, and the other bits are those of the hash value.
    unsafe fn chain(&self, i: usize) -> u32 {
        read(self.chains + (i - self.first) * 4)
    }
}

impl SymbolTable {
    pub unsafe fn new(base: usize, d: &Dynamic) -> SymbolTable {
        SymbolTable {
            base,
            entries: d.symtab,
            strings: d.strtab,
            sysv_hash: d.hash,
            gnu_hash: (d.gnu_hash != 0).then(|| GnuHash::read(d.gnu_hash)),
            versym: d.versym,
            version_names: d.version_names(),
        }
    }

    pub fn entry_address(&self, i: usize) -> usize {
        self.entries + i * SymbolEntry::SIZE
    }

    pub fn entry(&self, i: usize) -> SymbolEntry {
        unsafe { read(self.entry_address(i)) }
    }

    pub fn name_address(&self, entry: &SymbolEntry) -> usize {
        self.strings + entry.name as usize
    }

    pub fn name(&self, entry: &SymbolEntry) -> &str {
        unsafe { text(self.name_address(entry)) }
    }

    fn version(&self, i: usize) -> Option<SymbolVersion> {
        (self.versym != 0).then(|| unsafe { SymbolVersion::read(self.versym + i * 2) })
    }

    // The version of the symbol at this place in the symbol table, which can be a reference or a definition.
    pub fn version_name(&self, i: usize) -> Option<&str> {
        let address = *self.version_names.get(self.version(i)?.index())?;
        (address != 0).then(|| unsafe { text(address) })
    }

    fn has_version(&self, i: usize, wanted: Version) -> bool {
        let Some(version) = self.version(i) else {
            return true;
        };
        match wanted {
            Version::Default => !version.is_hidden(),
            Version::First => version.index() <= FIRST_VERSION,
            Version::Needed(needed) => self.version_name(i).map_or(!version.is_hidden(), |name| name == needed),
            Version::Exact(exact) => self.version_name(i) == Some(exact),
        }
    }

    pub fn find(&self, name: &Name, version: Version) -> Option<SymbolEntry> {
        if self.gnu_hash.as_ref().is_some_and(|table| unsafe { !table.can_have(name.gnu) }) {
            return None;
        }
        let find = |version| unsafe {
            match &self.gnu_hash {
                Some(table) => self.find_gnu(table, name, version),
                None => self.find_sysv(name, version),
            }
        };
        match version {
            Version::First => find(version).or_else(|| find(Version::Default)),
            _ => find(version),
        }
    }

    unsafe fn find_gnu(&self, table: &GnuHash, name: &Name, version: Version) -> Option<SymbolEntry> {
        let mut i = table.bucket(name.gnu as usize % table.bucket_count);
        if i < table.first {
            return None;
        }
        loop {
            let chain = table.chain(i);
            if chain | 1 == name.gnu | 1 {
                if let Some(found) = self.definition(i, name, version) {
                    return Some(found);
                }
            }
            if chain & 1 != 0 {
                return None;
            }
            i += 1;
        }
    }

    unsafe fn find_sysv(&self, name: &Name, version: Version) -> Option<SymbolEntry> {
        let bucket_count: usize = read(self.sysv_hash);
        if bucket_count == 0 {
            return None;
        }
        let buckets = self.sysv_hash + 8;
        let chains = buckets + bucket_count * 4;
        let mut i: usize = read(buckets + (name.sysv as usize % bucket_count) * 4);
        while i != 0 {
            if let Some(found) = self.definition(i, name, version) {
                return Some(found);
            }
            i = read(chains + i * 4);
        }
        None
    }

    unsafe fn definition(&self, i: usize, name: &Name, version: Version) -> Option<SymbolEntry> {
        let entry = self.entry(i);
        let found =
            entry.is_defined() && !entry.is_local() && is_text(self.name_address(&entry), name.text) && self.has_version(i, version);
        found.then_some(entry)
    }

    unsafe fn count(&self) -> usize {
        let table = match &self.gnu_hash {
            Some(table) if self.sysv_hash == 0 => table,
            _ => return read(self.sysv_hash + 4),
        };
        let mut i = (0..table.bucket_count).map(|i| table.bucket(i)).max().unwrap_or(0);
        if i < table.first {
            return table.first;
        }
        while table.chain(i) & 1 == 0 {
            i += 1;
        }
        i + 1
    }

    pub fn has_undefined(&self, name: &str) -> bool {
        (1..unsafe { self.count() }).any(|i| {
            let entry = self.entry(i);
            !entry.is_defined() && unsafe { is_text(self.name_address(&entry), name) }
        })
    }

    // The place of the last symbol that starts at or before the address and contains it.
    pub fn at(&self, address: usize) -> Option<usize> {
        let offset = (address - self.base) & !1;
        let symbols = (1..unsafe { self.count() }).map(|i| (i, self.entry(i)));
        let has_place = |entry: &SymbolEntry| entry.is_defined() && !entry.is_absolute() && !entry.is_local() && !entry.is_thread_local();
        let matches = symbols.filter(|(_, entry)| has_place(entry) && entry.covers(offset));
        matches.max_by_key(|(_, entry)| entry.start()).map(|(i, _)| i)
    }
}
