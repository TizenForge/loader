use super::format::{Dynamic, FileHeader, PF_R, PF_W, PF_X, PT_ARM_EXIDX, PT_DYNAMIC, PT_LOAD, PT_TLS, ProgramHeader, SectionHeader};
use super::module::{LinkMap, Module, all_modules, unlink};
use super::symbols::SymbolTable;
use super::tls::TlsImage;
use crate::ffi::{self, Ptr};
use crate::fs::{self, File};
use crate::lock;
use crate::memory::{PAGE, decode, page_down, page_up};
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::OnceCell;
use core::ffi::CStr;
use core::ops::Range;
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize};

// A mapped library of a load that is not complete. Without `publish`, it removes the library again.
pub struct Pending {
    pub module: &'static Module,
    pub dynamic: Dynamic,
    parts: Vec<Part>,
}

// A part of a segment in memory. Only the parts with code become executable.
struct Part {
    range: Range<usize>,
    flags: u32,
}

impl Drop for Pending {
    fn drop(&mut self) {
        let module = self.module;
        if module.is_published() {
            return;
        }
        if let Some(tls) = &module.tls {
            tls.release();
        }
        unsafe {
            ffi::munmap(module.start as Ptr, module.end - module.start);
            drop(Box::from_raw(module as *const Module as *mut Module));
        }
    }
}

impl Pending {
    // With `reuse`, a closed library gets its old address again, so that an address which outlives dlclose stays valid.
    pub fn map(path: &str, reuse: bool) -> Result<Pending, String> {
        let error = |text: &str| format!("{path}: {text}");
        let file = File::open(path)?;
        let header = FileHeader::parse(&file.read(0, FileHeader::SIZE)?).map_err(error)?;
        let image = Image::read(&file, header)?;
        if image.segments.iter().any(|segment| matches!(segment.kind, PT_LOAD | PT_TLS) && !segment.has_valid_size()) {
            return Err(error("a segment has a wrong size"));
        }
        // A file-backed mapping of a segment that ends after the file gives a SIGBUS on first access. The copy path
        // detects a short file, so this check guards the file-backed path and matches the check in ART's ElfOatFile.
        let file_size = file.size()?;
        if image.loads().any(|segment| segment.offset + segment.filesz > file_size) {
            return Err(error("a segment ends after the file"));
        }
        let range = image.range().ok_or_else(|| error("no PT_LOAD segment"))?;
        let name = fs::cstring(path);
        let fixed = header.is_exec();
        let old = if reuse && !fixed { closed_copy(&name, range.len()) } else { None };
        let memory = if fixed {
            Memory::reserve_at(range.start, range.len())
                .ok_or_else(|| error(&format!("the address range 0x{:x}-0x{:x} is not free", range.start, range.start + range.len())))?
        } else {
            Memory::reserve(old, range.len()).ok_or_else(|| error(&format!("mmap of {} bytes failed", range.len())))?
        };
        let base = memory.start.wrapping_sub(range.start);

        let mut parts = Vec::new();
        for segment in image.loads() {
            image.map_segment(segment, base, &mut parts)?;
        }
        let dynamic = base + image.segment(PT_DYNAMIC).ok_or_else(|| error("no PT_DYNAMIC segment"))?.vaddr;
        let d = unsafe { Dynamic::parse(dynamic, base) }.map_err(error)?;
        let tls = image.segment(PT_TLS).map(|segment| TlsImage::new(segment, base)).transpose().map_err(error)?;
        let module = Box::leak(Box::new(Module {
            link: LinkMap {
                base,
                name: name.as_ptr(),
                dynamic,
                next: AtomicPtr::new(ptr::null_mut()),
                previous: AtomicPtr::new(ptr::null_mut()),
            },
            real_path: fs::real_path(path).unwrap_or_else(|| String::from(path)),
            file_name: String::from(fs::file_name(path)),
            soname: d.soname.clone(),
            path: name,
            start: memory.start,
            end: memory.start + memory.size,
            entry: base + header.entry,
            symbols: unsafe { SymbolTable::new(base, &d) },
            tls,
            exidx: image.segment(PT_ARM_EXIDX).map(|segment| (base + segment.vaddr, segment.memsz / 8)),
            segments: image.segments,
            links: OnceCell::new(),
            published: AtomicBool::new(false),
            global: AtomicBool::new(false),
            nodelete: AtomicBool::new(d.nodelete),
            closed: AtomicBool::new(false),
            opens: AtomicUsize::new(0),
        }));
        core::mem::forget(memory);
        Ok(Pending { module, dynamic: d, parts })
    }

    pub fn closed_copy(&self) -> Option<&'static Module> {
        closed_copy(&self.module.path, self.module.end - self.module.start)
    }

    // Pages that two parts share get the union of both protections. The pages of `writable` stay writable.
    pub fn protect(&self, writable: impl Iterator<Item = usize>) -> Result<(), String> {
        let Module { start, end, .. } = *self.module;
        let page = |address: usize| (address - start) / PAGE;
        let mut pages = alloc::vec![0; page(end)];
        for Part { range, flags } in &self.parts {
            let bits = [(PF_R, ffi::PROT_READ), (PF_W, ffi::PROT_WRITE), (PF_X, ffi::PROT_EXEC)];
            let protection = bits.iter().filter(|(flag, _)| flags & flag != 0).fold(0, |all, (_, bit)| all | bit);
            pages[page(range.start)..page(page_up(range.end))].iter_mut().for_each(|p| *p |= protection);
        }
        writable.for_each(|place| pages[page(place)] |= ffi::PROT_WRITE);
        let mut address = start;
        for run in pages.chunk_by(|a, b| a == b) {
            let size = run.len() * PAGE;
            unsafe {
                if ffi::mprotect(address as Ptr, size, run[0]) != 0 {
                    let errno = ffi::errno();
                    copy_and_protect(address, size, run[0])?;
                    log!("elf: {} runs from a copy, mprotect of the file gave errno {errno}", self.module.file_name);
                }
                if run[0] & ffi::PROT_EXEC != 0 {
                    ffi::syscall(ffi::SYS_CACHEFLUSH, address, address + size, 0);
                }
            }
            address += size;
        }
        Ok(())
    }
}

// UEP of a TV before Tizen 7 can refuse the executable mapping of an unsigned file, but it does not check anonymous
// memory. The copy has the relocations of the pages that it replaces.
unsafe fn copy_and_protect(address: usize, size: usize, protection: i32) -> Result<(), String> {
    let content = core::slice::from_raw_parts(address as *const u8, size).to_vec();
    let flags = ffi::MAP_PRIVATE | ffi::MAP_ANONYMOUS | ffi::MAP_FIXED;
    if ffi::mmap(address as Ptr, size, ffi::PROT_READ | ffi::PROT_WRITE, flags, -1, 0) == ffi::MAP_FAILED {
        return Err(format!("mmap of a copy failed with errno {}", ffi::errno()));
    }
    ptr::copy_nonoverlapping(content.as_ptr(), address as *mut u8, size);
    if ffi::mprotect(address as Ptr, size, protection) != 0 {
        return Err(format!("mprotect of a copy failed with errno {}", ffi::errno()));
    }
    Ok(())
}

fn closed_copy(path: &CStr, size: usize) -> Option<&'static Module> {
    all_modules().find(|m| m.is_closed() && m.path.as_c_str() == path && m.end - m.start == size)
}

struct Memory {
    start: usize,
    size: usize,
}

impl Memory {
    // Takes the place of the old library, or any place.
    fn reserve(old: Option<&'static Module>, size: usize) -> Option<Memory> {
        let (address, fixed) = old.map_or((0, 0), |m| (m.start, ffi::MAP_FIXED));
        if let Some(module) = old {
            lock::with_lists(|| unlink(module));
            if let Some(tls) = &module.tls {
                tls.release();
            }
        }
        let flags = ffi::MAP_PRIVATE | ffi::MAP_ANONYMOUS | fixed;
        let map = unsafe { ffi::mmap(address as Ptr, size, ffi::PROT_READ | ffi::PROT_WRITE, flags, -1, 0) };
        (map != ffi::MAP_FAILED).then_some(Memory { start: map as usize, size })
    }

    // An ET_EXEC file runs at the addresses of its program headers. A hint keeps the map away from other mappings.
    fn reserve_at(start: usize, size: usize) -> Option<Memory> {
        let flags = ffi::MAP_PRIVATE | ffi::MAP_ANONYMOUS;
        let map = unsafe { ffi::mmap(start as Ptr, size, ffi::PROT_READ | ffi::PROT_WRITE, flags, -1, 0) };
        if map == ffi::MAP_FAILED {
            return None;
        }
        if map as usize != start {
            unsafe { ffi::munmap(map, size) };
            return None;
        }
        Some(Memory { start, size })
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        unsafe { ffi::munmap(self.start as Ptr, self.size) };
    }
}

struct Image<'a> {
    file: &'a File,
    header: FileHeader,
    segments: Box<[ProgramHeader]>,
}

impl Image<'_> {
    fn read(file: &File, header: FileHeader) -> Result<Image<'_>, String> {
        let table = file.read(header.phoff, header.phnum as usize * ProgramHeader::SIZE)?;
        let segments = table.chunks_exact(ProgramHeader::SIZE).map(decode).collect();
        Ok(Image { file, header, segments })
    }

    fn segment(&self, kind: u32) -> Option<&ProgramHeader> {
        self.segments.iter().find(|segment| segment.kind == kind)
    }

    fn loads(&self) -> impl Iterator<Item = &ProgramHeader> {
        self.segments.iter().filter(|segment| segment.kind == PT_LOAD)
    }

    fn range(&self) -> Option<Range<usize>> {
        let start = self.loads().map(|segment| page_down(segment.vaddr)).min()?;
        let end = self.loads().map(ProgramHeader::end).max()?;
        Some(start..start + page_up(end - start))
    }

    fn shares_page(&self, segment: &ProgramHeader) -> bool {
        let pages = |s: &ProgramHeader| page_down(s.vaddr)..page_up(s.end());
        let own = pages(segment);
        self.loads().filter(|other| !ptr::eq(*other, segment)).map(pages).any(|other| other.start < own.end && own.start < other.end)
    }

    fn map_segment(&self, segment: &ProgramHeader, base: usize, parts: &mut Vec<Part>) -> Result<(), String> {
        let &ProgramHeader { offset, vaddr, filesz, memsz, flags, .. } = segment;
        let mut add = |start: usize, end: usize, flags: u32| parts.push(Part { range: base + start..base + end, flags });
        if flags & PF_W != 0 || filesz != memsz || offset % PAGE != vaddr % PAGE || self.shares_page(segment) {
            self.file.read_at(offset, base + vaddr, filesz)?;
            add(vaddr, segment.end(), flags);
            return Ok(());
        }
        let end = segment.end();
        let code = if flags & PF_X != 0 { self.code_range(segment) } else { vaddr..vaddr };
        let code_start = page_down(code.start).max(vaddr);
        let code_end = page_up(code.end).min(end).max(code_start);
        for (from, to) in [(vaddr, code_start), (code_end, end)] {
            if from < to {
                let first = page_down(from);
                self.file.map_at(page_down(offset + from - vaddr), base + first, page_up(to) - first)?;
                add(from, to, flags & !PF_X);
            }
        }
        if code_start < code_end {
            // A file-backed mapping lets the page cache share the clean code pages between the processes that map
            // the same file. A relocation of the code, which is rare, copies only the touched page. UEP accepts a
            // private executable mapping of the file on Tizen 7, and `protect` copies the code if a TV refuses it.
            let first = page_down(code_start);
            self.file.map_at(page_down(offset + first - vaddr), base + first, page_up(code_end) - first)?;
            add(code_start, code_end, flags);
        }
        Ok(())
    }

    // The addresses from the first to the last section with code. Many libraries have one segment for the code and
    // the constants. Without a section table, the whole segment counts as code.
    fn code_range(&self, segment: &ProgramHeader) -> Range<usize> {
        let (start, end) = (segment.vaddr, segment.end());
        let FileHeader { shoff, shentsize, shnum, .. } = self.header;
        let entry = shentsize as usize;
        if shoff == 0 || shnum == 0 || entry < SectionHeader::SIZE {
            return start..end;
        }
        let Ok(table) = self.file.read(shoff, entry * shnum as usize) else {
            return start..end;
        };
        let sections = table.chunks_exact(entry).map(decode::<SectionHeader>);
        let code = sections.filter(|s| s.is_code() && s.address >= start && s.address + s.size <= end);
        let (first, last) = code.fold((end, start), |(first, last), s| (first.min(s.address), last.max(s.address + s.size)));
        if first < last { first..last } else { start..start }
    }
}
