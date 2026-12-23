# tizenforge-root

The crate `tizenforge-root` is the privilege escalation library `libtfroot.so` for TizenForge apps. The .NET host loads it when a package manifest requests a context other than `owner`, for example `sdk`, `root` or an exact identity.

The coordinator writes a switch specification in the app data folder and sends the switch command to the persistent TizenForge Root service over its Unix socket. The service runs the switch as root. When the service is not active, the coordinator logs the error and the app exits with code 1. The crate does not start the root service and does not use SDB.

The switch child sets the Smack label, uid, gid, groups, capabilities, securebits and `no_new_privs`, then execs the .NET host with the same app library. The new process checks its identity with the switch marker, writes the confirmation byte to the coordinator and loads the app library directly. The original owner process never loads the app library. It stays alive as the service process and ends when the switched process ends. The confirmation includes the switched process id. A watchdog in the switched process exits it when the owner process ends.

The manifest value declares intent and is not a security boundary. Every app of loader can use the root route. The first version supports headless service apps.

The crate does not depend on the `tizenforge` platform crate or on crates of the root repository. The `host` and `service` modules duplicate the small loader interface and root service client protocol that the crate needs.

## License

Copyright (C) 2026 TizenForge contributors.

The crate is under the GNU General Public License v3.0 (GPL-3.0-only), see `LICENSE`.
