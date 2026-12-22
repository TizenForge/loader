# tizenforge-root-physmap

The crate `tizenforge-root-physmap` ports the direct credential patch of Vetro `VetroPhysmapPersist` 2.12.32. It gives root to the current process on Samsung Tizen TVs with firmware in the physmap allowlist: `1722` and `1740` families and `NKL...-0090`.

The crate reads the firmware version from `/etc/prd_info.ini` or `/etc/version.info`. It maps physical memory through a video, ALSA or `/dev/sdp_mem` device node. It finds the kernel image with the 16-byte signature of a known variant, or with the dynamic layout scan for an unknown `DYN-1722.0` image. It walks the task list to the current process and writes the root credential values. It reads the values back and checks `getuid`, `geteuid`, `getgid` and `getegid` before it reports success.

The crate does not install a boot hook, start a daemon, disarm UEP, or use `vetro-cve.elf` or `modprobe_path`. The root exists for one process session and ends with the process.

`root_current_process()` returns a diagnostic report on success. On failure, it returns `PhysmapError` with a short message and the full report. The crate also exports `firmware_supported()`, `firmware_version()`, `read_prd_info_value()` and `parse_prd_info_value()`.

The crate writes kernel memory. A wrong address or offset can hang or reboot the TV. A firmware update can move the kernel symbols and break the variant table or the dynamic scan. PC unit tests cover parts of the crate. A temporary test app with the firmware gate bypassed got uid, gid, euid and egid 0 on a Samsung S90C with firmware `T-PTMCDEUC-2000.2` (Tizen 7.0.0, Linux 5.4.77). The coordinator switch path and the allowlisted firmware families are not verified on a TV.

See [physmap.md](../../docs/root/physmap.md) for the method and the TizenForge integration.

## License

Copyright (C) 2026 TizenForge contributors.

The crate is under the GNU General Public License v3.0 (GPL-3.0-only), see `LICENSE`.

The crate adapts `VetroPhysmapPersist` 2.12.32 of Vetro, under the MIT License (see `LICENSE-vetro`).
