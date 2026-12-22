# Privilege levels on the TV

This page records the privilege contexts on the TV and the credentials each one holds. The measurements use Tizen 7.0.0 (`T-PTMCDEUC-REL-202408210126`) with kernel 5.4.77, taken on 2026-12-17. Other models and firmwares can differ.

The three contexts are:

- A regular Tizen app process. The app framework runs the process as the `owner` user (uid 5001) with Smack label `User::Pkg::<package>` and no capabilities.
- The SDB SDK shell. Arbitrary commands over SDB use the appinstall injection, and the command runs as the `sdk` user. This route needs no root session.
- The SDB root shell. `tizenforge exec` sends commands to the on-demand root session daemon, which runs in the root context.

The restricted `shell:` service and the services `appcmd:` and `vd_appinstall` are fixed handlers of `sdbd`. They are not a general command shell and are not part of these measurements.

## Summary

| Context | UID:GID | Smack label | CapInh | CapPrm | CapEff | CapBnd | CapAmb |
|---|---|---|---|---|---|---|---|
| App process (`owner`) | 5001:100 | `User::Pkg::<package>` | 0 | 0 | 0 | 0 | 0 |
| SDB SDK shell | 901:901 | `System` | `00000000002000e2` | 0 | 0 | `0000003fffffffff` | 0 |
| SDB root shell | 0:0 | `User` | `00000000002000e2` | `0000003fffffffff` | `0000003fffffffff` | `0000003fffffffff` | 0 |

All three have `NoNewPrivs` 0 and seccomp 0.

The capability sets are:

- `CapInh` is the inheritable set. The kernel carries these bits across `execve` into the permitted set when the new file also marks them inheritable.
- `CapPrm` is the permitted set. A process can move these bits into its effective set.
- `CapEff` is the effective set. The kernel checks this set for privileged operations.
- `CapBnd` is the bounding set. No exec and no file capability can add a bit outside this set.
- `CapAmb` is the ambient set. It preserves selected capabilities across exec of a file without capabilities.

Kernel 5.4.77 defines capabilities 0 through 37. `0000003fffffffff` is all 38 bits. Newer kernels add `CAP_PERFMON` (38), `CAP_BPF` (39) and `CAP_CHECKPOINT_RESTORE` (40). This kernel has none of those.

`00000000002000e2` sets bits 1, 5, 6, 7 and 21: `CAP_DAC_OVERRIDE`, `CAP_KILL`, `CAP_SETGID`, `CAP_SETUID` and `CAP_SYS_ADMIN`.

## What each context can gain on exec

The owner app process has an empty bounding set as well as an empty effective set. A setuid binary can change the effective UID, but `CapBnd = 0` blocks every capability grant. File capabilities also grant nothing.

The SDB SDK shell has no effective capability, but its bounding set is full. It can execute the Samsung binaries with file capabilities:

- `/usr/bin/dotnet` has `cap_setgid,cap_sys_admin+ei`.
- `/usr/sbin/sdbd-tarlauncher` has `cap_setgid,cap_setuid+eip`.

These binaries are the start of the root route. The SDK shell also has the `getcap` tool at `/usr/sbin/getcap`.

The SDB root shell has every bit in its effective set. `/sys/fs/smackfs/onlycap` is empty, so `CAP_MAC_OVERRIDE` and `CAP_MAC_ADMIN` are active. `CAP_MAC_OVERRIDE` passes Smack checks that the rule table denies. `CAP_MAC_ADMIN` changes Smack rules, file labels and the process label.

## Capability reference

| Bit | Name | Operation |
|---|---|---|
| 0 | `CAP_CHOWN` | Change file owner and group. |
| 1 | `CAP_DAC_OVERRIDE` | Bypass file read, write and execute checks. |
| 2 | `CAP_DAC_READ_SEARCH` | Bypass file read and directory search checks. |
| 3 | `CAP_FOWNER` | Bypass checks that require the file owner. |
| 4 | `CAP_FSETID` | Keep set-user-ID and set-group-ID bits on file changes. |
| 5 | `CAP_KILL` | Send signals to any process. |
| 6 | `CAP_SETGID` | Change process and supplementary group IDs. |
| 7 | `CAP_SETUID` | Change process user IDs. |
| 8 | `CAP_SETPCAP` | Move capabilities between sets and change securebits. |
| 9 | `CAP_LINUX_IMMUTABLE` | Set and clear immutable and append-only file flags. |
| 10 | `CAP_NET_BIND_SERVICE` | Bind to ports below 1024. |
| 11 | `CAP_NET_BROADCAST` | Send broadcast and multicast traffic. |
| 12 | `CAP_NET_ADMIN` | Configure interfaces, routes and firewall rules. |
| 13 | `CAP_NET_RAW` | Open raw and packet sockets. |
| 14 | `CAP_IPC_LOCK` | Lock memory and create large shared memory. |
| 15 | `CAP_IPC_OWNER` | Bypass System V IPC ownership checks. |
| 16 | `CAP_SYS_MODULE` | Load and remove kernel modules. |
| 17 | `CAP_SYS_RAWIO` | Access I/O ports and device memory. |
| 18 | `CAP_SYS_CHROOT` | Call `chroot`. |
| 19 | `CAP_SYS_PTRACE` | Trace and inspect other processes. |
| 20 | `CAP_SYS_PACCT` | Turn process accounting on and off. |
| 21 | `CAP_SYS_ADMIN` | Perform broad system administration, including mounts and namespaces. |
| 22 | `CAP_SYS_BOOT` | Call `reboot` and load a new kernel. |
| 23 | `CAP_SYS_NICE` | Change process priority and scheduling policy. |
| 24 | `CAP_SYS_RESOURCE` | Exceed resource limits. |
| 25 | `CAP_SYS_TIME` | Set the system clock. |
| 26 | `CAP_SYS_TTY_CONFIG` | Configure TTY devices. |
| 27 | `CAP_MKNOD` | Create device nodes. |
| 28 | `CAP_LEASE` | Create file leases. |
| 29 | `CAP_AUDIT_WRITE` | Write to the kernel audit log. |
| 30 | `CAP_AUDIT_CONTROL` | Configure kernel auditing. |
| 31 | `CAP_SETFCAP` | Set file capabilities. |
| 32 | `CAP_MAC_OVERRIDE` | Override mandatory access control rules in Smack. |
| 33 | `CAP_MAC_ADMIN` | Change mandatory access control settings in Smack. |
| 34 | `CAP_SYSLOG` | Read the kernel log and use privileged syslog operations. |
| 35 | `CAP_WAKE_ALARM` | Wake the system with an alarm timer. |
| 36 | `CAP_BLOCK_SUSPEND` | Block system suspend. |
| 37 | `CAP_AUDIT_READ` | Read the kernel audit log through netlink. |

## Smack state

The Smack configuration on this TV is:

- `/sys/fs/smackfs/onlycap` is empty. `CAP_MAC_ADMIN` and `CAP_MAC_OVERRIDE` work for a process with any label.
- `/sys/fs/smackfs/ambient` is `System::Privileged`. A packet that arrives without a Smack label gets this label. A rule from `System::Privileged` to the app label with `rwxat` then permits a connection to the app.
- `/sys/fs/smackfs/ptrace` is `1`, the exact policy. Attach requires equal labels.
- `/sys/fs/smackfs/relabel-self` is empty. A process without `CAP_MAC_ADMIN` cannot change its own label.

The Smack labels are separate from capabilities. `User`, `System` and `System::Privileged` are label strings, not privilege levels. The app label `User::Pkg::<package>` is set when the app starts.

The root shell has label `User`, not a system label. Its effective `CAP_MAC_ADMIN` lets it write another label to `/proc/self/attr/current`. Its effective `CAP_MAC_OVERRIDE` lets it pass Smack denials without a label change.

The root shell runs in a private mount namespace. The mount namespace ID differs from PID 1, but the PID and user namespace IDs match PID 1. `/usr/bin/nsenter` is present, and `CAP_SYS_ADMIN` lets the shell enter the init mount namespace with `nsenter -t 1 -m`.

## Supplementary groups

The owner app process has uid 5001 and gid 100. Its groups are `audio`, `video`, `users`, `display` and `app_logging`.

The SDB SDK shell has uid 901 and gid 901. Its groups are `audio`, `video`, `display`, `sdk`, `system_share`, `log`, `usb_device`, `priv_externalstorage`, `priv_tee_client`, `priv_peripheralio`, `priv_platform`, `priv_camera`, `priv_mediastorage`, `priv_recorder`, `priv_internet`, `priv_network_get`, `priv_tethering_admin`, `priv_email`, `priv_message_read`, `priv_mapservice` and `priv_appdebugging`.

The SDB root shell has uid 0 and gid 0. Its groups are `root`, `audio`, `video`, `display`, `log`, `app_logging`, `usb_device`, `priv_externalstorage`, `priv_externalstorage_appdata`, `priv_tee_client`, `priv_peripheralio`, `priv_platform`, `priv_camera`, `priv_mediastorage`, `priv_recorder`, `priv_internet`, `priv_network_get`, `priv_tethering_admin`, `priv_email`, `priv_message_read`, `priv_mapservice` and `priv_appdebugging`.

The `priv_*` groups are Tizen privilege groups. Tizen maps manifest privileges to these groups and adds them to the process at start. The root shell carries many, but not all, of the `priv_*` groups in `/etc/group`. It lacks, for example, `priv_power`, `priv_reboot`, `priv_systemsettings_admin`, `priv_packagemanager_admin`, `priv_keymanager`, `priv_bluetooth_admin`, `priv_call`, `priv_location`, `priv_screenshot`, `priv_telephony_admin` and `priv_vpnservice_admin`. It also lacks `sdk` and `system_share`.

The missing groups do not block the kernel permission checks of the root shell. `CAP_SETGID` lets it call `setgroups` and add any group from `/etc/group` before it starts a tool. A Tizen daemon that checks the caller app ID or signature through Cynara or the security manager can still refuse a root process without an app identity.

## Contexts of the .NET host

The `tizenforge-root` escalation library starts the app library in a new process and sets these identities. The owner launch path stays unchanged and loads the app library directly.

| Requested context | UID:GID | Smack label | Groups | CapInh | CapPrm | CapEff | CapBnd | CapAmb | NoNewPrivs |
|---|---|---|---|---|---|---|---|---|---|
| `owner` | 5001:100 | `User::Pkg::<package>` | audio, video, users, display, app_logging | 0 | 0 | 0 | 0 | 0 | 0 |
| `sdk` | 901:901 | `System` | same 21 groups as the SDB SDK shell | `00000000002000e2` | 0 | 0 | `0000003fffffffff` | 0 | 1 |
| `root` | 0:0 | `User` | same 23 groups as the SDB root shell | `00000000002000e2` | `0000003fffffffff` | `0000003fffffffff` | `0000003fffffffff` | 0 | 0 |
| exact owner-like (uid 5001, gid 100, groups audio, video, users, display, app_logging, no capabilities, label of the package) | 5001:100 | `User::Pkg::<package>` | audio, video, users, display, app_logging | 0 | 0 | 0 | `0000003fffffffff` | 0 | 1 |
| exact with `cap_net_bind_service` and `cap_kill` (uid 5001, gid 100, groups audio, video, package label) | 5001:100 | `User::Pkg::<package>` | audio, video | `0000000000000420` | `0000000000000420` | `0000000000000420` | `0000003fffffffff` | `0000000000000420` | 1 |

The exact context with uid 0 gets the capability mask in the inheritable, permitted, effective and bounding sets and clears `NoNewPrivs`. An exact non-root context gets the mask in the inheritable, permitted, effective and ambient sets, keeps the full bounding set and sets `NoNewPrivs` to 1.

The switch host uses `/usr/share/dotnet.tizen/netcoreapp/corerun`, because it has the Smack floor label `_`, no execute-label transition and no file capabilities. It keeps the label that the switch sets. `/usr/bin/dotnet-inhouse` has the label `System` and no file capabilities. `/usr/bin/dotnet` has the access label `System::Tools`, the execute label `User` and file capabilities `cap_setgid,cap_sys_admin+ei`. Those file capabilities change the identity after the switch. `/usr/bin/dotnet-launcher` has the access label `_`, the execute label `User`, and the wider file capabilities `cap_setgid,cap_setuid,cap_setpcap,cap_sys_chroot,cap_sys_ptrace,cap_sys_admin,cap_sys_nice,cap_mac_override,cap_mac_admin+eip`.

Measured switch time for a non-owner probe app is about 1.3 s on a cold start with a cached signing key, about 2.4 s on the first start that generates the key, and about 0.44 s when a TSR1 root session is already running. A cold start took about 4.4 to 4.7 s before the persistent session and the key cache.

On allowlisted firmware, the [physmap](physmap.md) backend patches the credentials of the coordinator process in kernel memory. The patched process has uid and gid 0 and all 38 capability bits in its permitted and effective sets. The coordinator sets its Smack label to `User`, then runs the switch locally. The switched process gets the requested identity from the table above in the usual way. The uid and gid values are from the payload code. A temporary test app with the firmware gate bypassed measured uid, gid, euid and egid 0 on a Samsung S90C with firmware `T-PTMCDEUC-2000.2`. The capabilities, the Smack label change and the switched process are not measured on a TV.

The coordinator uses the persistent TSR1 root session daemon. It saves the port, secret and staging directory in `tizenforge-session` in the app data folder. An exclusive `flock` on `tizenforge-session.lock` serializes app processes. Only one process starts the daemon, and a second racing process reuses the saved session. The daemon exits after 900 s without a request and removes its staging directory. The archive backend caches its RSA-2048 signing key in `tizenforge-signing-key` with mode `0600`. A cached key signs the launch archive in about 29 ms, and key generation takes about 0.8 to 1.3 s. If the daemon is not available, the coordinator falls back to a one-shot root shell. `restore_overrides()` runs at startup, and the coordinator discards stale session state when a PING fails. The confirmation line gives the switched process id to the owner process. The owner process stays alive while that process runs. When the owner process ends, a watchdog in the switched process sends `SIGTERM` to it, and ends it after 6 s. The TV ends the owner process without a terminate request when it disables or removes the app, so this signal is the only sign for the app. `tizenforge-app` gives it to the app as `Event::Terminate`.

## Reproduce the values

App process, run inside a regular Tizen app:

```sh
id; cat /proc/self/attr/current; grep -E "^(Uid|Gid|Cap|NoNewPrivs|Seccomp)" /proc/self/status
```

SDB SDK shell, through `tizenforge_sdb::capture::run` with the same command:

```rust
let sdb = Sdb::connect_to((host, 26101), timeout)?;
let capture = tizenforge_sdb::capture::run(&sdb, command, timeout)?;
```

SDB root shell:

```sh
tizenforge exec 'id; cat /proc/self/attr/current; grep -E "^(Uid|Gid|Cap|NoNewPrivs|Seccomp)" /proc/self/status'
```

Read the Smack state with `cat /sys/fs/smackfs/onlycap`, `cat /sys/fs/smackfs/ambient`, `cat /sys/fs/smackfs/ptrace` and `cat /sys/fs/smackfs/relabel-self`.

The context probe of the .NET host is a headless service app with `context` set to `owner`, `sdk`, `root` or an exact attribute set. Its app library writes `/proc/self/status` and `/proc/self/attr/current` to the app data folder. The Vetro coexistence test starts a detached process that listens on `26201`, `26202` and `8099`, keeps a live process in `archive-root-<hex>`, sets `db/sdk/develop/ip` to `127.0.0.1`, and holds an SDB CNXN connection for 2.5 s while the app starts.
