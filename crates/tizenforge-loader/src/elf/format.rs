use crate::memory::{PAGE, Plain, decode, read, text};
use alloc::string::String;
use alloc::vec::Vec;
use core::mem::size_of;

pub const PT_LOAD: u32 = 1;
pub const PT_DYNAMIC: u32 = 2;
pub const PT_INTERP: u32 = 3;
pub const PT_TLS: u32 = 7;
pub const PT_ARM_EXIDX: u32 = 0x7000_0001;
pub const PF_X: u32 = 1;
pub const PF_W: u32 = 2;
pub const PF_R: u32 = 4;

const ET_EXEC: u16 = 2;
const ET_DYN: u16 = 3;
const EM_ARM: u16 = 40;

const SHT_NOBITS: u32 = 8;
const SHF_ALLOC: u32 = 2;
const SHF_EXECINSTR: u32 = 4;

const DT_NULL: i32 = 0;
const DT_NEEDED: i32 = 1;
const DT_PLTRELSZ: i32 = 2;
const DT_HASH: i32 = 4;
const DT_STRTAB: i32 = 5;
const DT_SYMTAB: i32 = 6;
const DT_RELA: i32 = 7;
const DT_INIT: i32 = 12;
const DT_FINI: i32 = 13;
const DT_SONAME: i32 = 14;
const DT_REL: i32 = 17;
const DT_RELSZ: i32 = 18;
const DT_RELENT: i32 = 19;
const DT_JMPREL: i32 = 23;
const DT_INIT_ARRAY: i32 = 25;
const DT_FINI_ARRAY: i32 = 26;
const DT_INIT_ARRAYSZ: i32 = 27;
const DT_FINI_ARRAYSZ: i32 = 28;
const DT_RELRSZ: i32 = 35;
const DT_RELR: i32 = 36;
const DT_GNU_HASH: i32 = 0x6ffffef5;
const DT_VERSYM: i32 = 0x6ffffff0;
const DT_FLAGS_1: i32 = 0x6ffffffb;
const DT_VERDEF: i32 = 0x6ffffffc;
const DT_VERDEFNUM: i32 = 0x6ffffffd;
const DT_VERNEED: i32 = 0x6ffffffe;
const DT_VERNEEDNUM: i32 = 0x6fffffff;
const DF_1_NODELETE: usize = 8;

const SHN_ABS: u16 = 0xfff1;
const STB_LOCAL: u8 = 0;
const STB_WEAK: u8 = 2;
const STB_GNU_UNIQUE: u8 = 10;
const STT_FUNC: u8 = 2;
const STT_TLS: u8 = 6;
const STT_GNU_IFUNC: u8 = 10;

const VERSYM_HIDDEN: u16 = 0x8000;
const VERSYM_INDEX: u16 = 0x7fff;
const VER_FLG_BASE: u16 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FileHeader {
    ident: [u8; 16],
    kind: u16,
    machine: u16,
    version: u32,
    pub entry: usize,
    pub phoff: usize,
    pub shoff: usize,
    flags: u32,
    ehsize: u16,
    pub phentsize: u16,
    pub phnum: u16,
    pub shentsize: u16,
    pub shnum: u16,
    shstrndx: u16,
}

unsafe impl Plain for FileHeader {}

impl FileHeader {
    pub const SIZE: usize = size_of::<FileHeader>();

    pub fn parse(bytes: &[u8]) -> Result<FileHeader, &'static str> {
        let header: FileHeader = decode(bytes);
        if header.ident[..6] != *b"\x7fELF\x01\x01" {
            return Err("not a 32-bit little-endian ELF file");
        }
        if (header.kind != ET_DYN && header.kind != ET_EXEC) || header.machine != EM_ARM {
            return Err("not an ARM executable or shared object");
        }
        if header.phentsize as usize != ProgramHeader::SIZE {
            return Err("program headers of another size");
        }
        Ok(header)
    }

    pub fn is_exec(&self) -> bool {
        self.kind == ET_EXEC
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ProgramHeader {
    pub kind: u32,
    pub offset: usize,
    pub vaddr: usize,
    paddr: usize,
    pub filesz: usize,
    pub memsz: usize,
    pub flags: u32,
    pub align: usize,
}

unsafe impl Plain for ProgramHeader {}

impl ProgramHeader {
    pub const SIZE: usize = size_of::<ProgramHeader>();

    pub fn end(&self) -> usize {
        self.vaddr + self.memsz
    }

    pub fn has_valid_size(&self) -> bool {
        self.filesz <= self.memsz && self.vaddr.checked_add(self.memsz).is_some_and(|end| end <= usize::MAX - PAGE)
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SectionHeader {
    name: u32,
    kind: u32,
    flags: u32,
    pub address: usize,
    offset: usize,
    pub size: usize,
    link: u32,
    info: u32,
    align: usize,
    entsize: usize,
}

unsafe impl Plain for SectionHeader {}

impl SectionHeader {
    pub const SIZE: usize = size_of::<SectionHeader>();

    pub fn is_code(&self) -> bool {
        self.flags & SHF_ALLOC != 0 && self.flags & SHF_EXECINSTR != 0 && self.kind != SHT_NOBITS
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SymbolEntry {
    pub name: u32,
    pub value: usize,
    size: usize,
    info: u8,
    other: u8,
    section: u16,
}

unsafe impl Plain for SymbolEntry {}

impl SymbolEntry {
    pub const SIZE: usize = size_of::<SymbolEntry>();

    fn kind(&self) -> u8 {
        self.info & 0xf
    }

    fn binding(&self) -> u8 {
        self.info >> 4
    }

    pub fn is_defined(&self) -> bool {
        self.section != 0
    }

    // The base address of the library does not move such a symbol.
    pub fn is_absolute(&self) -> bool {
        self.section == SHN_ABS
    }

    pub fn is_local(&self) -> bool {
        self.binding() == STB_LOCAL
    }

    pub fn is_weak(&self) -> bool {
        self.binding() == STB_WEAK
    }

    pub fn is_unique(&self) -> bool {
        self.binding() == STB_GNU_UNIQUE
    }

    pub fn is_thread_local(&self) -> bool {
        self.kind() == STT_TLS
    }

    pub fn is_ifunc(&self) -> bool {
        self.kind() == STT_GNU_IFUNC
    }

    pub fn has_default_visibility(&self) -> bool {
        self.other & 3 == 0
    }

    // Bit 0 of a function address selects Thumb code.
    pub fn start(&self) -> usize {
        if matches!(self.kind(), STT_FUNC | STT_GNU_IFUNC) { self.value & !1 } else { self.value }
    }

    pub fn covers(&self, offset: usize) -> bool {
        let start = self.start();
        offset == start & !1 || (start..start + self.size).contains(&offset)
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Relocation {
    pub offset: usize,
    info: u32,
}

unsafe impl Plain for Relocation {}

impl Relocation {
    pub const SIZE: usize = size_of::<Relocation>();

    pub fn kind(&self) -> u32 {
        self.info & 0xff
    }

    pub fn symbol(&self) -> usize {
        (self.info >> 8) as usize
    }
}

// The version of one symbol: an index, and a flag for a version that is not the default one.
#[derive(Clone, Copy)]
pub struct SymbolVersion(u16);

impl SymbolVersion {
    pub unsafe fn read(address: usize) -> SymbolVersion {
        SymbolVersion(read(address))
    }

    pub fn index(self) -> usize {
        (self.0 & VERSYM_INDEX) as usize
    }

    pub fn is_hidden(self) -> bool {
        self.0 & VERSYM_HIDDEN != 0
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct NeededLibrary {
    version: u16,
    count: u16,
    file: u32,
    first: usize,
    next: usize,
}

unsafe impl Plain for NeededLibrary {}

#[repr(C)]
#[derive(Clone, Copy)]
struct NeededVersion {
    hash: u32,
    flags: u16,
    index: u16,
    name: u32,
    next: usize,
}

unsafe impl Plain for NeededVersion {}

#[repr(C)]
#[derive(Clone, Copy)]
struct DefinedVersion {
    version: u16,
    flags: u16,
    index: u16,
    count: u16,
    hash: u32,
    names: usize,
    next: usize,
}

unsafe impl Plain for DefinedVersion {}

#[repr(C)]
#[derive(Clone, Copy)]
struct DynamicEntry {
    tag: i32,
    value: usize,
}

unsafe impl Plain for DynamicEntry {}

// The addresses are those in memory, and 0 is an absent table.
#[derive(Default)]
pub struct Dynamic {
    pub needed: Vec<String>,
    pub soname: Option<String>,
    pub nodelete: bool,
    pub strtab: usize,
    pub symtab: usize,
    pub hash: usize,
    pub gnu_hash: usize,
    pub versym: usize,
    verdef: usize,
    verdefnum: usize,
    verneed: usize,
    verneednum: usize,
    pub relr: usize,
    pub relrsz: usize,
    pub rel: usize,
    pub relsz: usize,
    pub jmprel: usize,
    pub pltrelsz: usize,
    pub init: usize,
    pub init_array: usize,
    pub init_arraysz: usize,
    pub fini: usize,
    pub fini_array: usize,
    pub fini_arraysz: usize,
}

impl Dynamic {
    pub unsafe fn parse(mut address: usize, base: usize) -> Result<Dynamic, &'static str> {
        let mut d = Dynamic::default();
        let (mut needed, mut soname) = (Vec::new(), None);
        loop {
            let DynamicEntry { tag, value } = read(address);
            match tag {
                DT_NULL => break,
                DT_NEEDED => needed.push(value),
                DT_SONAME => soname = Some(value),
                DT_FLAGS_1 => d.nodelete = value & DF_1_NODELETE != 0,
                DT_STRTAB => d.strtab = base + value,
                DT_SYMTAB => d.symtab = base + value,
                DT_HASH => d.hash = base + value,
                DT_GNU_HASH => d.gnu_hash = base + value,
                DT_VERSYM => d.versym = base + value,
                DT_VERDEF => d.verdef = base + value,
                DT_VERDEFNUM => d.verdefnum = value,
                DT_VERNEED => d.verneed = base + value,
                DT_VERNEEDNUM => d.verneednum = value,
                DT_RELR => d.relr = base + value,
                DT_RELRSZ => d.relrsz = value,
                DT_REL => d.rel = base + value,
                DT_RELSZ => d.relsz = value,
                DT_RELENT if value != Relocation::SIZE => return Err("relocations of another size"),
                DT_JMPREL => d.jmprel = base + value,
                DT_PLTRELSZ => d.pltrelsz = value,
                DT_INIT => d.init = base + value,
                DT_INIT_ARRAY => d.init_array = base + value,
                DT_INIT_ARRAYSZ => d.init_arraysz = value,
                DT_FINI => d.fini = base + value,
                DT_FINI_ARRAY => d.fini_array = base + value,
                DT_FINI_ARRAYSZ => d.fini_arraysz = value,
                DT_RELA => return Err("DT_RELA is not used on ARM"),
                _ => {}
            }
            address += size_of::<DynamicEntry>();
        }
        if d.hash == 0 && d.gnu_hash == 0 {
            return Err("no symbol hash table");
        }
        let string = |offset: usize| String::from(text(d.strtab + offset));
        let (needed, soname) = (needed.into_iter().map(string).collect(), soname.map(string));
        Ok(Dynamic { needed, soname, ..d })
    }

    // The address of the name of each version index, from the needed and from the defined versions. 0 is an index without a name.
    pub unsafe fn version_names(&self) -> Vec<usize> {
        let mut names = Vec::new();
        let mut set = |index: u16, name: u32| {
            let index = SymbolVersion(index).index();
            if names.len() <= index {
                names.resize(index + 1, 0);
            }
            names[index] = self.strtab + name as usize;
        };
        let mut address = self.verneed;
        for _ in 0..self.verneednum {
            let library: NeededLibrary = read(address);
            let mut entry = address + library.first;
            for _ in 0..library.count {
                let version: NeededVersion = read(entry);
                set(version.index, version.name);
                entry += version.next;
            }
            address += library.next;
        }
        let mut address = self.verdef;
        for _ in 0..self.verdefnum {
            let version: DefinedVersion = read(address);
            if version.flags & VER_FLG_BASE == 0 {
                set(version.index, read(address + version.names));
            }
            address += version.next;
        }
        names
    }
}
