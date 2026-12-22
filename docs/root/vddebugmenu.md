# Tizen 10 `vddebugmenu` backend

This page records the Tizen 10 `vddebugmenu` backend of `tizenforge-root`. It is ported from Vetro. The method follows `geckods/samsung-tizen-root` (MIT), and Vetro credits MaomaoADHD for its implementation. See [`vetro` #221](https://github.com/andrearicci93/vetro/issues/221) for the provenance and [vetro.md](vetro.md) for the upstream design.

## Platform selection and fallback

- Backend selection checks the firmware version in the [physmap](physmap.md) allowlist first. When it does not match, platform selection reads `/etc/tizen-release` (`VERSION = ...` or `Tizen10/TV ...`). Major 10 selects `vddebugmenu`, other numeric majors use the archive route, and an unknown version keeps the archive default.
- On Tizen 6-9, a failed archive preflight or an appinstall `.NET` gate refusal retries once through the debug menu. The `TIZENFORGE_ROOT_BACKEND` environment variable overrides the selection.
- The `vddebugmenu` route skips the archive preflight and selects only the .NET runtime.

## Staging and launch

- Staging uses the same `archive-root-<hex>` directory under `/home/owner/share/tmp/sdk_tools` with the .NET host files, `res/app/libtizenforge_root_agent.so`, `root-agent.token` (mode `0600`) and `l.sh` (mode `0755`).
- `l.sh` starts the agent library through `/usr/bin/dotnet TizenForge.Loader.dll` in the background and sleeps 3 s, as Vetro does.
- The TV menu command is `cat /tmp/tf-<id>/l.sh|/bin/sh`. The per-session short symlink keeps the task name short, avoids a fixed-link race, and feeds the script to `sh` via stdin so the UEP file-open check does not reject it.
- Unlike Vetro, this implementation uses its own link name and an ephemeral listener port. Vetro uses a `/tmp/vetro` link and fixed port 26202.

## Menu sequence

- The service is `shell:0 hyperuart_vddebugmenu`.
- The Tizen 10 profile writes the published one-shot sequence: `20089999`, `94`, `7`, `1`, `x;pkill -f dlogd_sdb;#`, `1`, task `x;echo VB<id>;<cmd>;echo VE<id>;echo VD<id>;#`, then `99`×3.
- A fallback on Tizen 6-9 uses the paced profile. It sends one line per step and waits for each prompt: `[ VDTizen Debug Menu ]`/`Please Select a menu`, `Logging Framework Menu`, `Dlog ByPass List Menu`, `Please Select TASK NAME`, the kill line and `Dlog ByPass List Menu`, `Please Select TASK NAME`, the task and its `VE<id>` end marker, then exit. Each step has 8 s. If the paced profile fails for another reason than a task-name refusal, the one-shot profile is tried once.
- Success is a line beginning with `VD<id>`. The menu may append a separator. The echoed `echo VD...` text does not count.
- `Invalid Task Name (contains forbidden characters)` is the firmware refusal message on 1722.x/1740.x and fails the attempt quickly. Vetro 0.7.7 and TizenForge select the separate [physmap](physmap.md) backend for allowlisted firmware in these families.

## Live result

On a live Tizen 7 S90C, the menu fallback started the agent when the archive preflight was made to fail. The archive route worked once the appinstall stream handling was fixed.
