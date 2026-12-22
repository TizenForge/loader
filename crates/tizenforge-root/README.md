# tizenforge-root

The crate `tizenforge-root` is the privilege escalation library `libtfroot.so` for TizenForge apps. The .NET host loads it when a package manifest requests a context other than `owner`, for example `sdk`, `root` or an exact identity.

The coordinator writes a switch specification in the app data folder and runs the switch through the .NET host. On firmware in the physmap allowlist, or with `TIZENFORGE_ROOT_BACKEND=physmap`, the coordinator first runs the one-shot credential patch of `tizenforge-root-physmap` in the app process. It sets the Smack label to `User` and runs the switch locally with `/bin/sh -c`. If the patch fails, the coordinator logs the report and falls back to the paths below.

The coordinator reuses the persistent TSR1 root session when one answers a PING with uid 0. The session port, secret and staging directory live in `tizenforge-session` in the app data folder. The file lock `tizenforge-session.lock` serializes concurrent app processes, so only one process starts the daemon and the other process reuses it. If the session is not available, the coordinator starts a one-shot root shell. Backend selection checks the firmware version before the Tizen platform version. The archive route stays the default for unknown firmware. Tizen 10 selects the `vddebugmenu` route, and Tizen 6-9 can fall back to it when the archive route is blocked.

The physmap path does not install a boot hook or a daemon and does not disarm UEP. See [physmap.md](../../docs/root/physmap.md) for details.

The archive backend reuses the RSA-2048 signing key in `tizenforge-signing-key` in the app data folder. The crate creates the key with mode `0600` when it is missing, so later starts do not generate a new key.

The switch child sets the Smack label, uid, gid, groups, capabilities, securebits and `no_new_privs`, then execs the .NET host with the same app library. The new process checks its identity with the switch marker, writes the confirmation byte to the coordinator and loads the app library directly. The original owner process never loads the app library. It stays alive as the service process and ends when the switched process ends. The confirmation includes the switched process id. A watchdog in the switched process exits it when the owner process ends.

The manifest value declares intent and is not a security boundary. Every app of loader can use the root route. The first version supports headless service apps.

The crate does not depend on the `tizenforge` platform crate. Its `shell` and `loopback` modules drive the bootstrap and SDB loopback, and it uses `tizenforge-root-core` and `tizenforge-sdb` from this workspace.

## License

Copyright (C) 2026 TizenForge contributors.

The crate is under the GNU General Public License v3.0 (GPL-3.0-only), see `LICENSE`.

The `shell` module adapts `vetro`, under the MIT License (see `LICENSE-vetro`). The crate `tizenforge-root-physmap` adapts `VetroPhysmapPersist` 2.12.32 of `vetro`, under the MIT License. The Tizen 10 `vddebugmenu` route follows `geckods/samsung-tizen-root`, under the MIT License (see `LICENSE-samsung-tizen-root`). Vetro credits MaomaoADHD for that implementation. The archive and runtime preflight adapt `samsung-tv-root`, released into the public domain under the Unlicense (see `LICENSE-samsung-tv-root`).
