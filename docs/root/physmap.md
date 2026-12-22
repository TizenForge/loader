# Vetro physmap root method and TizenForge design

The GitHub release of Vetro is still v0.7.6 at commit `7879bd2`. The `physmap` backend appears in the unsigned 0.7.7 preview test builds in the Vetro Discord server. This page records the decoded method from `VetroPhysmapPersist-2.9.46.tpk` and a design plan for a possible TizenForge backend. See [vetro.md](vetro.md) for the released Vetro backends.

## Preview status

- The preview flow uses `vetro-0.7.7-preview-unsigned.wgt` with a `VetroPhysmapPersist` TPK. The test channel names `VetroPhysmapPersist-2.12.13.tpk` as the build from 2026-12-19.
- The preview reports `rooting.backend = "physmap"`.
- Testers report root on Tizen 6.5 firmware 1722.x models, including S95B, QN85B, QN90B and QN95B, and on a 1740.x monitor. Results on other models are not known.
- Later builds differ from the decoded 2.9.46 package. Discord reports describe changes to activation, service mode, lock handling, hook checks and firmware family targeting. Treat 2.9.46 as a description of the method, not as the final implementation.
- The authors expect a future Samsung firmware update to break this payload. The route depends on kernel memory access and on a boot hook.

## Decoded method (2.9.46)

The package is `VetroPhysmapPersist-2.9.46.tpk` (`org.vetro.physmap`, version 2.9.46), SHA-256 `3e2adc661fdd047f5abd9909b4bb96367fd4de7834209da623e41fb06271f5d8`. It contains two apps and several helpers:

- UI app `org.vetro.physmap`, which runs `VetroPhysmapProbe.dll`.
- Service app `org.vetro.physmap.svc`, which runs `PhysmapSvc.dll` with `on-boot="true"` and `auto-restart="true"`.
- `vetro-cve.elf`, `dotnet1720`, `libsystemd-shared-244.so` and `R12Probe.dll`.

### Kernel access and escalation

The .NET payload opens `/dev/sdp_hwmem` and ALSA nodes, maps physical memory with `mmap64`, converts kernel virtual addresses to physical addresses, and scans for the kernel image and `init_task`. The bundled `vetro-cve.elf` is a static ARM EABI5 payload with strings and code for FUSE, SysV message queues, `/proc/sys/kernel/modprobe`, `/proc/sys/kernel/msgmax`, `/dev/sdp_hwmem` and markers under `/dev/shm/xrun`. The escalation uses the `modprobe_path` overwrite. Discord reports from later builds show the same route with firmware-specific address discovery.

### Persistence and boot hook

`Persist::Install()` checks the existing `/opt/etc/parseinfo.sh`, saves it as `/opt/etc/parseinfo.sh.physmap-orig`, and replaces it with an AWK script. The hook contains `# VETRO_PERSIST_ROOT_HOOK`. `/opt` is the writable VDFS data partition, so the change survives a normal reboot.

`AT-HUB.service` runs `/opt/etc/parseinfo.sh` as root at boot. The hook starts the saved vendor script in the background, writes `PERSIST_BOOT_OK` to `/tmp/vetro-persist-boot.txt` and to copies under `/opt`, reads `Build` and `Model` from `/etc/prd_info.ini`, and writes `__<Build>__<Model>` to `/proc/target_version`. When `/opt/usr/media/vprobe/vetro-agent.sh` exists, it starts it with `setsid /bin/bash -c "$(cat /opt/usr/media/vprobe/vetro-agent.sh)"`.

`Persist::Restore()` writes the backup back only if the current `/opt/etc/parseinfo.sh` still contains the hook marker. It writes the backup through a temporary file, moves it over the hook, sets mode `0755` and deletes the backup. It does not restore the original mode `0777`.

The replacement hook has no UEP trailer. The flow depends on the exploit disabling UEP at runtime and on the signed on-boot service. If UEP blocks the hook on the first boot, the hook does not run.

### Root agent

`vetro-agent.sh` is a bash daemon that starts as root from the hook. It copies `dotnet1720` and `libsystemd-shared-244.so` into `/dev/shm`, sets `LD_LIBRARY_PATH=/dev/shm:/usr/lib/systemd`, takes a lock in `/tmp`, and tries to move itself into a systemd cgroup. It reads `port` and `secret_hex` from `/opt/usr/home/owner/share/vetro-physmap-agent.json`.

The daemon connects to `127.0.0.1:<port>` and speaks `SAMSUNG-TV-ROOT/1` as the agent side. It requires uid, euid, gid and egid 0. It answers `EXEC`, `PING` and `SHUTDOWN`, and reconnects when the connection drops. A hard reboot after the hook install is needed before the root agent connects.

### Limits

- The method writes kernel memory. A wrong address or offset can hang or reboot the TV.
- The boot hook replaces a system script and shares that file with Vetro. A second writer can break both flows.
- Some builds on 1722.x and 1740.x failed with `NO-KERNEL-BASE`, `ENOENT`, `task not found` or a missing boot hook. Later builds still need firmware-specific checks.
- The root daemon uses `openssl` and `awk` from the TV. Samsung can remove or restrict those tools in a future firmware.

## TizenForge design plan

### Goals and boundaries

The backend must add root on firmware where `sdb-archive` and `vddebugmenu` fail, starting with Tizen 6.5 firmware 1722.x and 1740.x. It must not change the released archive and vddebugmenu routes. The new route must be explicit, reversible and disabled unless the firmware matches a tested list. TizenForge must not reuse Vetro's keys, port, daemon script or `vetro-cve.elf`.

### Backend selection

- Add `RootBackend::Physmap` to `crates/tizenforge-root/src/shell/platform.rs`.
- Keep the archive route as the default. Add a firmware check that reads the build and model lines from `/etc/prd_info.ini`, the file the decoded hook uses. Select physmap only for firmware in an allowlist and only when the platform version is 6.5.
- Add a manual override for tests, as the existing backend selection does for Vetro.
- Fall back to the current route when the firmware is unknown, when the device nodes are absent, or when the platform is not in the allowlist. Add unit tests for all selection branches.

### Bootstrap path

- Add a new crate for the physmap stage, for example `tizenforge-root-physmap`. It must map the required device nodes, find the kernel base and the target offset for the known firmware family, perform the `modprobe_path` escalation, and verify each write.
- Start with a temporary route. The app process runs the physmap stage, then starts the existing root agent with a fresh per-session secret. Reuse `SAMSUNG-TV-ROOT/1`, `RootConnection` and the existing session daemon without protocol changes.
- Candidate code points are `bootstrap_with_fallback` and the two bootstrap functions in `crates/tizenforge-root/src/shell/root.rs`. The physmap stage does not need the archive preflight or the debug menu stream.
- Add a test for the new backend branch in `shell/root.rs` and for the firmware allowlist in `shell/platform.rs`.

### Persistence

Do not add a boot hook in the first version. Test the temporary flow first on target firmware. If persistence is required, compare two options:

- An on-boot TizenForge service app with `on-boot` and `auto-restart`, using the existing .NET host and root agent.
- The Vetro `/opt/etc/parseinfo.sh` hook, which needs a backup, a marker check, restore support and a guard against an existing Vetro hook.

Any hook must refuse to overwrite a file that contains `VETRO_PERSIST_ROOT_HOOK` or an unknown shape. It must save the original bytes and mode before it writes. Restore must check the marker and verify the written bytes.

### Safety and recovery

- Fail closed when the firmware build is unknown, a device node differs, or a kernel write does not read back as expected.
- Keep a read-only diagnosis mode that reports the device nodes, kernel base and candidate offsets without writes.
- Since UEP rejects unsigned scripts in `/opt` and `/tmp`, run hook content through `/bin/bash -c "$(cat <file>)"` or through the signed .NET host. Do not execute an unsigned script path.
- Remove the hook and daemon on uninstall. Keep a manual restore command in the app.
- Document that a firmware update can remove the hook and that the route writes kernel memory.

### Tests and rollout

PC tests cover firmware selection, hook generation, backup and restore checks, marker validation, path validation and stale lock handling. TV tests on a 1722.1 model and a 1740.x monitor cover cold boot, hook restart, uninstall and restore, and coexistence with Vetro. No TV result exists for a TizenForge physmap backend yet.

Ship behind an explicit opt-in. Keep the existing archive and vddebugmenu paths as the default for all other firmware.

## Sources

- `VetroPhysmapPersist-2.9.46.tpk`, package `org.vetro.physmap` version 2.9.46, SHA-256 `3e2adc661fdd047f5abd9909b4bb96367fd4de7834209da623e41fb06271f5d8`.
- Messages of the Vetro community on Discord.
- [vetro.md](vetro.md) for the released Vetro backends.
