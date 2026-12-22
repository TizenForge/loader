#include "test.h"
#include <libgen.h>
#include <link.h>
#include <stdint.h>
#include <string.h>

struct seen {
    int main, libc, calls;
};

static int see(struct dl_phdr_info *info, size_t size, void *data) {
    struct seen *seen = data;
    seen->calls++;
    if (strstr(info->dlpi_name, "/libmain.so"))
        for (int i = 0; i < info->dlpi_phnum; i++) {
            uintptr_t start = info->dlpi_addr + info->dlpi_phdr[i].p_vaddr;
            seen->main += info->dlpi_phdr[i].p_type == PT_LOAD && (uintptr_t)see - start < info->dlpi_phdr[i].p_memsz;
        }
    seen->libc += strstr(info->dlpi_name, "libc.so.6") != NULL;
    return 0;
}

static int stop_at_first(struct dl_phdr_info *info, size_t size, void *data) {
    ++*(int *)data;
    return 9;
}

void program_headers(void) {
    struct seen seen = {0};
    int calls = 0;
    CHECK(dl_iterate_phdr(see, &seen) == 0 && seen.main == 1 && seen.libc == 1);
    CHECK(dl_iterate_phdr(stop_at_first, &calls) == 9 && calls == 1);
}

void found_object(void) {
    struct dl_find_object found;
    struct link_map *map = NULL;
    dlinfo(dlopen(NULL, RTLD_NOW), RTLD_DI_LINKMAP, &map);
    CHECK(_dl_find_object((void *)found_object, &found) == 0 && found.dlfo_link_map == map);
    CHECK(_dl_find_object(NULL, &found) == -1);
}

void *__tls_get_addr(size_t *index);

void link_maps(void) {
    char path[256], origin[256];
    child_path(path, sizeof path, "libtls.so");
    void *library = load("libtls.so"), *data = NULL;
    void *next = symbol(library, "next"), *value = symbol(library, "value");
    struct link_map *map = NULL, *found = NULL;
    CHECK(dlinfo(library, RTLD_DI_LINKMAP, &map) == 0 && map == library);
    CHECK(!strcmp(map->l_name, path));
    Dl_info info;
    ElfW(Sym) *entry = NULL;
    CHECK(dladdr1(next, &info, (void **)&found, RTLD_DL_LINKMAP) && found == map);
    CHECK(dladdr1(next, &info, (void **)&entry, RTLD_DL_SYMENT) && entry && map->l_addr + entry->st_value == (uintptr_t)next);
    CHECK(info.dli_saddr == next && !strcmp(info.dli_sname, "next"));
    const char *names = NULL;
    for (ElfW(Dyn) *d = map->l_ld; d->d_tag != DT_NULL; d++)
        if (d->d_tag == DT_STRTAB)
            names = (char *)map->l_addr + d->d_un.d_ptr;
    CHECK(names && !strcmp(names + entry->st_name, "next"));
    CHECK(dlinfo(library, RTLD_DI_ORIGIN, origin) == 0 && !strcmp(origin, dirname(path)));
    CHECK(dlinfo(library, RTLD_DI_TLS_DATA, &data) == 0 && (char *)value >= (char *)data && (char *)value < (char *)data + 128);
    size_t index[2] = {0};
    CHECK(dlinfo(library, RTLD_DI_TLS_MODID, index) == 0 && __tls_get_addr(index) == data);
    ElfW(Phdr) *phdr = NULL;
    int count = dlinfo(library, 11, &phdr), loads = 0;
    for (int i = 0; i < count; i++)
        loads += phdr[i].p_type == PT_LOAD;
    CHECK(loads > 0);
    CHECK(dlinfo(library, RTLD_DI_SERINFO, origin) == -1 && dlerror());

    void *first = load("libmap_first.so"), *second = load("libmap_second.so");
    dlclose(first);
    load("libmap_first.so");
    struct link_map *head, *last = NULL;
    CHECK(dlinfo(dlopen(NULL, RTLD_NOW), RTLD_DI_LINKMAP, &head) == 0 && head->l_prev == NULL);
    CHECK(strstr(head->l_name, "/libmain.so") != NULL);
    int seen = 0, broken = 0;
    for (struct link_map *m = head; m; last = m, m = m->l_next) {
        broken += m->l_prev != last;
        seen += (void *)m == library || (void *)m == second || (void *)m == load("libmap_first.so");
    }
    CHECK(seen == 3 && broken == 0);

    void *system = load("libc.so.6");
    CHECK(dlinfo(system, RTLD_DI_LINKMAP, &map) == 0 && strstr(map->l_name, "libc.so.6"));
    CHECK(dladdr1(symbol(system, "getpid"), &info, (void **)&found, RTLD_DL_LINKMAP) && found == map);
    CHECK(dlinfo(system, 99, &map) == -1 && dlerror());
    CHECK(dlinfo(NULL, RTLD_DI_LINKMAP, &map) == -1 && dlerror());
}
