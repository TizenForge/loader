// Runs before the loader is relocated, as the bootstrap of ld.so does: no statics, no calls
// into other libraries, no panics. Only PC-relative code, raw memory and the given dlsym.
use core::ffi::{c_char, c_void};

pub type Dlsym = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void;

const PT_DYNAMIC: u32 = 2;
const DT_NULL: u32 = 0;
const DT_PLTRELSZ: u32 = 2;
const DT_STRTAB: u32 = 5;
const DT_SYMTAB: u32 = 6;
const DT_REL: u32 = 17;
const DT_RELSZ: u32 = 18;
const DT_RELENT: u32 = 19;
const DT_JMPREL: u32 = 23;
const R_ARM_NONE: u32 = 0;
const R_ARM_ABS32: u32 = 2;
const R_ARM_GLOB_DAT: u32 = 21;
const R_ARM_JUMP_SLOT: u32 = 22;
const R_ARM_RELATIVE: u32 = 23;
const STB_WEAK: u8 = 2;

#[inline(always)]
unsafe fn rd32(address: usize) -> u32 {
    (address as *const u32).read_unaligned()
}

#[inline(always)]
unsafe fn rd16(address: usize) -> u16 {
    (address as *const u16).read_unaligned()
}

#[inline(always)]
unsafe fn wr32(address: usize, value: u32) {
    (address as *mut u32).write_unaligned(value)
}

struct Tables {
    symtab: usize,
    strtab: usize,
}

// Gives the number of strong symbols that dlsym does not find, or u32::MAX for an unknown relocation type.
// nix/loader.nix checks that the loader has only the relocation types of this function.
#[inline(never)]
pub unsafe fn relocate_self(base: usize, dlsym: Dlsym) -> u32 {
    let phoff = rd32(base + 28) as usize;
    let phentsize = rd16(base + 42) as usize;
    let phnum = rd16(base + 44) as usize;
    let mut dynamic = 0;
    let mut i = 0;
    while i < phnum {
        let ph = base + phoff + i * phentsize;
        if rd32(ph) == PT_DYNAMIC {
            dynamic = base + rd32(ph + 8) as usize;
        }
        i += 1;
    }
    if dynamic == 0 {
        return u32::MAX;
    }
    let (mut rel, mut relsz, mut relent, mut jmprel, mut pltrelsz) = (0, 0, 8, 0, 0);
    let mut tables = Tables { symtab: 0, strtab: 0 };
    let mut entry = dynamic;
    loop {
        let tag = rd32(entry);
        let value = rd32(entry + 4) as usize;
        if tag == DT_NULL {
            break;
        } else if tag == DT_REL {
            rel = base + value;
        } else if tag == DT_RELSZ {
            relsz = value;
        } else if tag == DT_RELENT {
            relent = value;
        } else if tag == DT_JMPREL {
            jmprel = base + value;
        } else if tag == DT_PLTRELSZ {
            pltrelsz = value;
        } else if tag == DT_SYMTAB {
            tables.symtab = base + value;
        } else if tag == DT_STRTAB {
            tables.strtab = base + value;
        }
        entry += 8;
    }
    let first = relocate(base, &tables, rel, relsz, relent, dlsym);
    let second = relocate(base, &tables, jmprel, pltrelsz, relent, dlsym);
    if first == u32::MAX || second == u32::MAX {
        return u32::MAX;
    }
    first + second
}

#[inline(always)]
unsafe fn relocate(base: usize, tables: &Tables, table: usize, size: usize, relent: usize, dlsym: Dlsym) -> u32 {
    let mut missing = 0;
    let mut entry = table;
    while entry < table + size {
        let place = base + rd32(entry) as usize;
        let info = rd32(entry + 4);
        entry += relent;
        let kind = info & 0xff;
        if kind == R_ARM_NONE {
            continue;
        }
        if kind == R_ARM_RELATIVE {
            wr32(place, rd32(place).wrapping_add(base as u32));
            continue;
        }
        if kind != R_ARM_ABS32 && kind != R_ARM_GLOB_DAT && kind != R_ARM_JUMP_SLOT {
            return u32::MAX;
        }
        let symbol = tables.symtab + (info >> 8) as usize * 16;
        let address = if info >> 8 == 0 {
            0
        } else if rd16(symbol + 14) != 0 {
            base + rd32(symbol + 4) as usize
        } else {
            let found = dlsym(core::ptr::null_mut(), (tables.strtab + rd32(symbol) as usize) as *const c_char) as usize;
            if found == 0 && *((symbol + 12) as *const u8) >> 4 != STB_WEAK {
                missing += 1;
            }
            found
        };
        if kind == R_ARM_ABS32 {
            wr32(place, rd32(place).wrapping_add(address as u32));
        } else {
            wr32(place, address as u32);
        }
    }
    missing
}
