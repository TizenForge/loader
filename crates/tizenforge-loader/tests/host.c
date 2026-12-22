// Does the work of dotnet/Loader.cs: maps the loader into anonymous memory, protects its pages and calls its ELF entry.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <elf.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <unistd.h>

typedef int (*Start)(unsigned, uintptr_t, void *, int, char **, const char *, const char *, const char *);

int main(int argc, char **argv) {
    if (argc != 5) {
        fprintf(stderr, "usage: host <loader> <root> <data folder> <library>\n");
        return 2;
    }
    static char file[4 << 20];
    int fd = open(argv[1], O_RDONLY);
    if (fd < 0 || read(fd, file, sizeof file) <= 0)
        return 2;
    close(fd);
    Elf32_Ehdr *header = (Elf32_Ehdr *)file;
    Elf32_Phdr *phdr = (Elf32_Phdr *)(file + header->e_phoff);
    size_t span = 0;
    for (int i = 0; i < header->e_phnum; i++)
        if (phdr[i].p_type == PT_LOAD && phdr[i].p_vaddr + phdr[i].p_memsz > span)
            span = phdr[i].p_vaddr + phdr[i].p_memsz;
    char *base = mmap(NULL, span, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (base == MAP_FAILED)
        return 2;
    for (int i = 0; i < header->e_phnum; i++)
        if (phdr[i].p_type == PT_LOAD)
            __builtin_memcpy(base + phdr[i].p_vaddr, file + phdr[i].p_offset, phdr[i].p_filesz);
    for (size_t page = 0; page < span; page += 4096) {
        int prot = 0;
        for (int i = 0; i < header->e_phnum; i++)
            if (phdr[i].p_type == PT_LOAD && phdr[i].p_vaddr < page + 4096 && phdr[i].p_vaddr + phdr[i].p_memsz > page)
                prot |= (phdr[i].p_flags & PF_R ? PROT_READ : 0) | (phdr[i].p_flags & PF_W ? PROT_WRITE : 0) | (phdr[i].p_flags & PF_X ? PROT_EXEC : 0);
        if (mprotect(base + page, 4096, prot) != 0)
            return 2;
    }
    __builtin___clear_cache(base, base + span);
    const char *start = getenv("START");
    int code = ((Start)(base + header->e_entry))(start ? atoi(start) : START, (uintptr_t)base, dlsym, argc, argv, argv[2], argv[3], argv[4]);
    _exit(code < 0 ? 1 : code);
}
