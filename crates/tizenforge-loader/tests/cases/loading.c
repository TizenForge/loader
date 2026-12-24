#include "test.h"
#include <link.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

void failed_load(void) {
    for (int i = 0; i < 2; i++) {
        CHECK(load("libbad.so") == NULL);
        const char *reason = dlerror();
        CHECK(reason && strstr(reason, "defined_nowhere"));
        CHECK(dlerror() == NULL);
    }
    CHECK(dlsym(RTLD_DEFAULT, "bad_dependency") == NULL);
    CHECK(CALL(load("libbad_dep.so"), "bad_dependency") == 5);
}

void names(void) {
    char path[256];
    child_path(path, sizeof path, "one/libsame.so");
    void *one = load(path);
    child_path(path, sizeof path, "two/libsame.so");
    CHECK(CALL(one, "id") == 1);
    CHECK(CALL(load(path), "id") == 2);
    child_path(path, sizeof path, "two/../one/libsame.so");
    CHECK(load(path) == one);
    CHECK(load("/build/machine/libsame.so") == NULL);
    void *no_soname = load("libno_soname.so");
    CHECK(no_soname != NULL);
    CHECK(load("/build/machine/") == NULL);
    CHECK(load("\xff") == NULL);
    dlclose(no_soname);

    CHECK(CALL(load("libversion.so.1.0"), "next") == 1);
    CHECK(CALL(load("libversion_user.so"), "run") == 2);

    CHECK(dlopen("libargs.so", RTLD_NOW | RTLD_NOLOAD) == NULL);
    CHECK(CALL(load("libargs.so"), "run") == 1);
    void *again = dlopen("libargs.so", RTLD_NOW | RTLD_NOLOAD);
    CHECK(again && again == load("libargs.so"));

    load("libclash.so");
    CHECK(CALL(load("libcaller.so"), "run") == 1);

    void *counter = load("libtv_counter.so");
    snprintf(path, sizeof path, "%s/libtv_counter.so", getenv("TV"));
    CHECK(CALL(counter, "next") == 1);
    CHECK(CALL(load(path), "next") == 2);
    snprintf(path, sizeof path, "%s/libtv_path.so", getenv("TV"));
    CHECK(CALL(load(path), "next") == 1);
    CHECK(CALL(load("libtv_path_user.so"), "run") == 2);
    snprintf(path, sizeof path, "%s/libtv_needed_path.so", getenv("TV"));
    CHECK(CALL(load(path), "needed_path_next") == 1);
    CHECK(CALL(load("libneeds_path.so"), "run") == 2);

    snprintf(path, sizeof path, "%s/libboth.so", getenv("TV"));
    CHECK(CALL(load(path), "both_next") == 1);
    CHECK(CALL(load("libown_copy.so"), "run") == 1);
    CHECK(CALL(load("libboth.so"), "both_next") == 2);
}

void failed_reload(void) {
    char path[256], moved[256];
    child_path(path, sizeof path, "libreload_dep.so");
    child_path(moved, sizeof moved, "moved.so");
    void *library = load("libreload.so");
    int (*run)(void) = symbol(library, "run");
    CHECK(run() == 11);
    dlclose(library);
    rename(path, moved);
    CHECK(load("libreload.so") == NULL);
    CHECK(run() == 12);
    rename(moved, path);
    CHECK(symbol(load("libreload.so"), "run") == run);
    CHECK(run() == 11);
}

static void *other_error(void *unused) { return dlerror(); }

void thread_errors(void) {
    CHECK(load("libabsent.so") == NULL);
    pthread_t thread;
    void *other;
    pthread_create(&thread, NULL, other_error, NULL);
    pthread_join(thread, &other);
    CHECK(other == NULL);
    CHECK(dlerror() != NULL);
}

void reopen(void) {
    void *first = load("libstate.so"), *second = load("libstate.so");
    void *address = symbol(first, "next");
    CHECK(CALL(first, "next") == 11);
    CHECK(CALL(first, "next_tls") == 1);
    dlclose(second);
    CHECK(CALL(load("libstate.so"), "next") == 12);
    dlclose(first);
    dlclose(first);
    void *again = load("libstate.so");
    CHECK(symbol(again, "next") == address);
    CHECK(CALL(again, "next") == 11);
    CHECK(CALL(again, "next_tls") == 1);

    for (int i = 0; i < 2; i++) {
        void *head = load("libhead.so");
        CHECK(CALL(head, "run") == 11);
        dlclose(head);
    }
    CHECK(dlsym(RTLD_DEFAULT, "tail") == NULL);

    void *kept = dlopen("libstate_kept.so", RTLD_NOW | RTLD_NODELETE);
    CHECK(CALL(kept, "next") == 11);
    dlclose(kept);
    CHECK(CALL(load("libstate_kept.so"), "next") == 12);

    void *dependency = load("libdep.so");
    CHECK(CALL(dependency, "next") == 1);
    dlclose(dependency);
    CHECK(CALL(load("libdep.so"), "next") == 2);
}

void formats(void) {
    CHECK(CALL(load("libneeds_tv.so"), "run") == 't');
    CHECK(CALL(load("libtv_rival.so"), "tv") == 'r');
    CHECK(CALL(load("libneeds_tv_late.so"), "run") == 't');
    CHECK(CALL(load("libneeds_tv_unlisted.so"), "run") == 't');
    CHECK(CALL(load("libneeds_absent.so"), "run") == -1);
    const char *reason = dlerror();
    CHECK(reason && strstr(reason, "libremoved.so"));
    CHECK(CALL(load("librelr.so"), "run") == 64);
    void *ifunc = load("libifunc.so");
    CHECK(CALL(ifunc, "run") == 3);
    CHECK(CALL(ifunc, "chosen") == 3);
    CHECK(CALL(load("librelocations.so"), "indirect") == 4);
}

static char data[1 << 20];
static size_t size;

static ElfW(Phdr) *read_library(const char *name) {
    char path[256];
    child_path(path, sizeof path, name);
    FILE *file = fopen(path, "rb");
    size = fread(data, 1, sizeof data, file);
    fclose(file);
    ElfW(Ehdr) *header = (void *)data;
    return (void *)(data + header->e_phoff);
}

static void *load_copy(const char *copy) {
    char path[256];
    child_path(path, sizeof path, copy);
    FILE *file = fopen(path, "wb");
    fwrite(data, 1, size, file);
    fclose(file);
    return load(path);
}

static ElfW(Dyn) *find_entry(ElfW(Phdr) *segment, int tag) {
    while (segment->p_type != PT_DYNAMIC)
        segment++;
    ElfW(Dyn) *entry = (void *)(data + segment->p_offset);
    while (entry->d_tag != tag && entry->d_tag != DT_NULL)
        entry++;
    return entry->d_tag == tag ? entry : NULL;
}

static void *load_relative(void) {
    ElfW(Dyn) *table = find_entry(read_library("librelocations.so"), DT_REL);
    ElfW(Rel) *relocation = (void *)(data + table->d_un.d_ptr);
    while (ELF32_R_TYPE(relocation->r_info) != R_ARM_ABS32)
        relocation++;
    relocation->r_info = ELF32_R_INFO(ELF32_R_SYM(relocation->r_info), R_ARM_REL32);
    return load_copy("relative.so");
}

#define ENTRY -1

// Loads a copy of the library in which the entry of the dynamic section, or the word at this offset from its address, has another value.
static void *load_changed(const char *name, const char *copy, int tag, int offset, unsigned value) {
    ElfW(Dyn) *entry = find_entry(read_library(name), tag);
    if (!entry)
        return NULL;
    *(unsigned *)(offset == ENTRY ? (char *)&entry->d_un : data + entry->d_un.d_ptr + offset) = value;
    return load_copy(copy);
}

void changed_files(void) {
    CHECK(CALL(load_relative(), "relative") == 1);
    CHECK(load_changed("libdep.so", "changed_relent.so", DT_RELENT, ENTRY, 0) == NULL);
    const char *reason = dlerror();
    CHECK(reason && strstr(reason, "relocations of another size"));
    CHECK(load_changed("libdep.so", "changed_type.so", DT_REL, offsetof(ElfW(Rel), r_info), 99) == NULL);
    reason = dlerror();
    CHECK(reason && strstr(reason, "relocation type 99"));
    ElfW(Phdr) *segment = read_library("libdep.so");
    while (segment->p_type != PT_LOAD || !(segment->p_flags & PF_W))
        segment++;
    segment->p_memsz = segment->p_filesz - 1;
    CHECK(load_copy("short_segment.so") == NULL);
    reason = dlerror();
    CHECK(reason && strstr(reason, "segment"));
    void *sysv = load("libsysv.so");
    CHECK(CALL(sysv, "next") == 11);
    CHECK(dlsym(sysv, "absent_name") == NULL);
    void *no_sysv = load_changed("libsysv.so", "no_sysv.so", DT_HASH, 0, 0);
    CHECK(no_sysv && dlsym(no_sysv, "next") == NULL);
    Dl_info info;
    void *next = symbol(load("libgnu.so"), "next");
    CHECK(dladdr(next, &info) && info.dli_sname && !strcmp(info.dli_sname, "next"));
    void *no_gnu = load_changed("libgnu.so", "no_gnu.so", DT_GNU_HASH, 0, 0);
    CHECK(no_gnu && dlsym(no_gnu, "next") == NULL);
}

// Writes a copy of the last read library cut to `length` bytes, so a file-backed segment can end after the file.
static void *load_truncated(const char *copy, size_t length) {
    char path[256];
    child_path(path, sizeof path, copy);
    FILE *file = fopen(path, "wb");
    fwrite(data, 1, length, file);
    fclose(file);
    return load(path);
}

// A short file must give a load error, not a SIGBUS when the loader maps a segment that ends after the file.
void short_file(void) {
    ElfW(Phdr) *segments = read_library("libstd.so");
    ElfW(Ehdr) *header = (void *)data;
    size_t last = 0;
    for (int i = 0; i < header->e_phnum; i++)
        if (segments[i].p_type == PT_LOAD && segments[i].p_offset + segments[i].p_filesz > last)
            last = segments[i].p_offset + segments[i].p_filesz;
    CHECK(load_truncated("short_file.so", last - 1) == NULL);
    const char *reason = dlerror();
    CHECK(reason && strstr(reason, "after the file"));
}

void cxx(void) {
    void *a = load("libthrow.so"), *b = load("libunique.so");
    CHECK(CALL(a, "run") == 77);
    CHECK(CALL(a, "throw_through_glibc") == 5);
    CHECK(CALL(a, "unique") == 1);
    CHECK(CALL(b, "unique") == 2);
    struct dl_find_object found;
    CHECK(_dl_find_object(symbol(a, "run"), &found) == 0 && found.dlfo_eh_frame && found.dlfo_eh_count > 0);
    dlclose(a);
    CHECK(dlopen("libthrow.so", RTLD_NOW | RTLD_NOLOAD) == a);
    CHECK(CALL(b, "unique") == 3);
}

void rust(void) {
    void *library = load("libstd.so");
    CHECK(CALL(library, "threads") == 10);
    CHECK(CALL(library, "panics") == 7);
    CHECK(CALL(library, "arguments") == 5);
    CHECK(CALL(library, "command") == 42);
}

// Finds the mapping that holds the address, and tells if it is executable and backed by a file whose name holds `name`.
static int file_backed_code(void *addr, const char *name) {
    FILE *maps = fopen("/proc/self/maps", "re");
    if (!maps)
        return 0;
    char line[512];
    unsigned long target = (unsigned long)addr, start, end;
    int result = 0;
    while (fgets(line, sizeof line, maps)) {
        char perm[8], path[400] = "";
        if (sscanf(line, "%lx-%lx %7s %*x %*x:%*x %*u %399[^\n]", &start, &end, perm, path) < 3)
            continue;
        if (target >= start && target < end) {
            result = perm[2] == 'x' && strstr(path, name) != NULL;
            break;
        }
    }
    fclose(maps);
    return result;
}

// The loader maps the code from the file, so the pages share through the page cache. It copies the code if UEP refuses that.
void shared_code(void) {
    void *library = load("libstd.so");
    CHECK(CALL(library, "arguments") == 5);
    CHECK(file_backed_code(symbol(library, "arguments"), "libstd.so") == !getenv("UEP"));
}
