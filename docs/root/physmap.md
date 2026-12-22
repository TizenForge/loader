# Vetro physmap root method

Vetro v0.7.7 adds a `physmap` backend for firmware where the archive route and the Tizen 10 debug menu fail. The release includes `VetroPhysmapPersist-2.12.32.tpk` (package `org.vetro.physmap`, version 2.12.32). TizenForge ports the direct credential patch of this package in `crates/tizenforge-root-physmap`. See [vetro.md](vetro.md) for the other Vetro backends and [comparison.md](comparison.md) for the relation to TizenForge.

## Backend selection in Vetro

`rooting/service/platform.js` reads the `Version=` value from `/etc/prd_info.ini` with `firmwareVersion()`. `backendForFirmware()` selects `physmap` for these firmware families, with case ignored:

- `T-NKL...-0090`, with `.`, `-` or the end of the string after `0090`.
- `T-KSU2E...-1722.`, `T-PTM...-1722.`, `T-X22UD...-1722.` and `T-NKL...-1722.`.
- `T-PTMLWWC-1740.`, `T-PTMWWC-1740.` and `T-NKL...-1740.`.

The firmware check runs before the platform version check. The `VETRO_ROOT_BACKEND` value `vddebugmenu`, `sdb-archive` or `physmap` overrides the firmware check. All other firmware keeps the archive route.

The payload `VetroPhysmapPersist` checks the same allowlist with `FirmwareSupported`. It reads `/etc/prd_info.ini` first and then `/etc/version.info`. Other firmware fails with `UNSUPPORTED-FIRMWARE`.

## Direct credential patch (2.12.32)

The payload does not use `vetro-cve.elf` or `modprobe_path` for the normal route. It maps physical memory through a device node and writes the root credentials of the current process.

### Memory ranges and candidates

- The payload parses `mem=<size>M@<base>M` from the device-tree `chosen/bootargs` or `/proc/cmdline`. If no memory token exists, it reads the `memory*` `reg` pairs from the device tree.
- `InsideRam` checks that `[phys, phys + len)` is inside a declared range. If no memory information exists, the check returns true.
- The candidate kernel bases are the start and start + `0x8000` of each range, aligned to a page, and the fixed list `0x03008000`, `0x02008000`, `0x04008000`, `0x40000000`, `0x40008000`, `0x20008000` and `0x80008000`.

### Device nodes

- Video nodes are `/dev/video*` in sorted order. The payload also tries existing extra nodes: `/dev/dvb/adapter0/dvr0`, `/dev/dvb/adapter0/demux0`, `/dev/fb0`, `/dev/fb1`, `/dev/dri/card0`, `/dev/ion`, `/dev/dma_heap/system`, `/dev/media0`, `/dev/v4l-subdev0`, `/dev/sdp_mem` and `/dev/sdp_hwmem`.
- The first open mode is `O_RDWR | O_NONBLOCK | O_CLOEXEC` with `MAP_SHARED`. The second is `O_NONBLOCK | O_CLOEXEC` with `MAP_PRIVATE`. Both use `PROT_READ | PROT_WRITE`.
- The payload maps a candidate page at offset `candidate & ~0xfff` and reads the first 16 bytes.
- If no video node works, the payload retries the ALSA nodes `/dev/snd/compr*` up to 12 times with 1 s sleeps. It maps at `0x6C300000`, at the device-tree `sdp_mmap/samsung,ae0` base + `0x2300000` and at the sum of that address + `0x100000` (base + `0x2400000`). The strategies are fixed private, fixed shared, anonymous shared, anonymous private, reopen fixed private, reopen anonymous shared, read-only fixed shared and read-only anonymous shared.
- The final candidate is `/dev/sdp_mem` with a fixed map at `0x6C300000`, `PROT_READ | PROT_WRITE` and `MAP_SHARED`.

### Kernel signature and variants

- The first 16 bytes of the kernel page contain the variant word `S0` and the shared words `S1 = 0xe10f9000`, `S2 = 0xe229901a` and `S3 = 0xe319001f`.
- The variant table has five entries: `KSU2E-1722.0`, `PTMU-1722.1`, `NKLS-1722.1`, `PTML-1740.0` and `NKLD-0090`. Each entry gives the kernel symbol addresses (`init_task`, `init_cred`, `modprobe_path`, `flag`, `va2pa`, `uep`) and the structure offsets (`tasks_off`, `pid_off`, `real_cred_off`, `cred_off`, `comm_off`). The default offsets are `tasks_off = 0x234`, `pid_off = 0x2e0`, `real_cred_off = 0x3e4`, `cred_off = 0x3e8` and `comm_off = 0x3f0`. `NKLD-0090` uses `tasks_off = 0x23c`, `pid_off = 0`, `real_cred_off = 0x3f4`, `cred_off = 0x3f8` and `comm_off = 0x400`.
- `NKLS-1722.1` sets `flag = 0xC08A6EDC` and `va2pa = 0xC08C5224`. If a variant has no `flag` or `va2pa` address and the firmware starts with `T-NKL` and `/proc/version` contains `5.4.77`, the payload uses `0xC08A6EDC` and `0xC08C5224`.
- An unknown image with `w0 & 0xff000000 == 0xeb000000` and any nonzero word from `w1` to `w3` uses the dynamic `DYN-1722.0` layout.
- The kernel virtual base is `0xC0008000`. The direct map starts at `PAGE_OFFSET = 0xC0000000`.
- A hit must map the kernel page and the second page at `base + 0x16000`. The payload falls back to `base + 0x1000` if that address is outside RAM or the map fails. A single-page hit is kept but the task walk fails.

### Address translation

- Sparse memory uses `mem_section` entries with 4 MiB sections. For a virtual address at or above `0xC0000000`, the physical address is `(virt & 0x3fffff) | entry[(virt - 0xC0000000) >> 22]`.
- The payload reads the table location from the variant `flag` and `va2pa` addresses. If the table is absent, it scans for the table near `init_task + 0x16000`. Without a table, it uses `virt - (KIMG_VIRT - base_phys)`.

### Task walk, credential write and readback

- The payload checks that `init_task` is inside RAM, has pid 0 and has a `comm` value that starts with `swapper`.
- It walks the task list from `init_task` with a limit of 8192 entries. It looks for its own `comm`, equal `cred` and `real_cred` pointers, and the current uid, gid, euid and egid.
- If the forward walk fails, the payload walks back from the previous pointer up to 64 entries. It anchors on its own `comm`, pid and credential values.
- Before the write, the payload checks the process credential uid and gid against the current process. It also checks that `init_cred` has uid 0, gid 0 and the standard 32-byte capability set.
- The write zeroes the 8 uid and gid fields at `cred + 4`. It copies the capability bytes from `init_cred + 0x30` to `cred + 0x30`. It reads back the fields and the capabilities. It then checks `getuid`, `geteuid`, `getgid` and `getegid` for zero.
- The payload writes 0 to the UEP word for variants with a nonzero `uep` field (`DisarmUep`). The Vetro release notes do not show that unsigned code runs after this write.

### Persistence and fallback in Vetro

- Persistence uses a boot hook in `/opt/etc/parseinfo.sh`. The hook is not necessary for the first root. It starts `/opt/usr/media/vprobe/vetro-agent.sh`, which serves `SAMSUNG-TV-ROOT/1` on a loopback port.
- Vetro uses `vetro-cve.elf` and `modprobe_path` only as a fallback. It uses this fallback when the `PTMU-1722.1` ALSA credential readback fails.

## TizenForge port

TizenForge ports the one-shot direct credential patch only. The crate `crates/tizenforge-root-physmap` contains the firmware allowlist, memory range parsing, node discovery, mapping strategies, variant table, sparse translation, dynamic layout discovery and the credential patch.

- `root_current_process()` escalates the current process to uid 0. It returns a diagnostic report on success. On failure, it returns `PhysmapError` with the report.
- The firmware gate rejects a nonempty unsupported firmware with `UNSUPPORTED-FIRMWARE`.
- The crate does not install a boot hook, start a daemon, disarm UEP, or use `vetro-cve.elf` or `modprobe_path`. The root belongs to one process session and ends with the process.
- `platform.rs` selects `RootBackend::Physmap` when the firmware allowlist matches or `TIZENFORGE_ROOT_BACKEND=physmap` is set. The override also accepts `vddebugmenu`, `archive` and `sdb-archive`. Other firmware keeps the platform selection.
- The coordinator runs `root_current_process()` in the app process. It sets the Smack label to `User` with `/proc/self/attr/current` on a best-effort basis. It then runs the existing switch command locally with `/bin/sh -c`. The switch command sets the requested context and starts the .NET host. The coordinator checks the confirmation line and waits for the switched process.
- If the physmap path fails, the coordinator logs the report. It then falls back to the persistent root session and the one-shot root shell over SDB.
- The port does not change the agent protocol, the switch format or the app library interface.

### Tests and limits

- PC tests cover the firmware allowlist, product info parsing, memory ranges and device-tree parsing, kernel signatures and variants, sparse translation, ALSA strategy order, dynamic signature detection and the switch confirmation. PC tests do not run dynamic layout discovery, which needs physical memory.
- A temporary test app ran `root_current_process()` on a Samsung S90C with firmware `T-PTMCDEUC-2000.2` (Tizen 7.0.0, Linux 5.4.77 armv7l). The firmware is not in the allowlist, so the test app bypassed the firmware gate. The path mapped the kernel image through `/dev/video30` with the anonymous shared strategy at base `0x20008000`, found the dynamic `DYN-1722.0` layout, and reported `ROOT=YES getuid=0 geteuid=0 getgid=0 getegid=0`. The app process changed from uid 5001 to uid 0. The diagnostic `readcheck` line reported `FAIL` on this image, but the task walk and the credential readback passed. The coordinator switch, the Smack label change and the allowlisted firmware families are not verified on a TV.
- The method writes kernel memory. A wrong address or offset can hang or reboot the TV. A firmware update can move the kernel symbols and break the variant table or the dynamic scan.
- Vetro reports failures on some 1722.x and 1740.x builds with `NO-KERNEL-BASE`, `ENOENT`, `task not found` or a missing boot hook.

## Sources

- Vetro release `v0.7.7` (`vetro-0.7.7.wgt` and `VetroPhysmapPersist-2.12.32.tpk`), file `rooting/service/platform.js` and `companion/src/Program.cs` at tag [`v0.7.7`](https://github.com/andrearicci93/vetro/tree/v0.7.7).
- Package `VetroPhysmapPersist-2.12.32.tpk`, package `org.vetro.physmap` version 2.12.32.
- Earlier decoded package `VetroPhysmapPersist-2.9.46.tpk`, package `org.vetro.physmap` version 2.9.46, SHA-256 `3e2adc661fdd047f5abd9909b4bb96367fd4de7834209da623e41fb06271f5d8`.
- Messages of the Vetro community on Discord.
- [vetro.md](vetro.md) for the other Vetro backends.
