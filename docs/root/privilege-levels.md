# Privilege levels on the TV

This page records the privilege contexts on the TV and the credentials each one holds. The measurements use Tizen 7.0.0 (`T-PTMCDEUC-REL-202408210126`) with kernel 5.4.77, taken on 2026-12-17. Other models and firmwares can differ.

The three contexts are:

- A regular Tizen app process. The app framework runs the process as the `owner` user (uid 5001) with Smack label `User::Pkg::<package>` and no capabilities.
- The SDB SDK shell. Arbitrary commands over SDB use the appinstall injection, and the command runs as the `sdk` user. This route needs no root session.
- The SDB root shell. Root commands and file operations use SSH (Root) on port 22; the loader talks to the persistent TFR1 root service over its Unix socket for context switches.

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

## Contexts of the host

The `tizenforge-root` escalation library asks the persistent TizenForge Root service to start the app library in a new process with these identities. The owner launch path stays unchanged and loads the app library directly. On Tizen 4 and newer, `tfdotnet` from the read-only root view starts `TizenForge.Loader.dll` with the CoreCLR runtime of the TV. On Tizen 3, the native host `bin/tfhost` runs it.

### Kernel 4.1 of Tizen 3

The measurements in this section use kernel 4.1.10 and glibc 2.20. `/proc/<pid>/status` has no `CapAmb` line and no `NoNewPrivs` line. The kernel has no `PR_CAP_AMBIENT`, which Linux added in version 4.3. It has `PR_GET_NO_NEW_PRIVS` and `PR_SET_NO_NEW_PRIVS`. It has no `pidfd_open`, which Linux added in version 5.3, so the coordinator and the watchdog poll `/proc/<pid>/stat`.

The switch detects the kernel with `PR_CAP_AMBIENT` and `PR_CAP_AMBIENT_IS_SET`. The host treats a missing `CapAmb` line as zero and reads a missing `NoNewPrivs` line with `PR_GET_NO_NEW_PRIVS`.

The `root` context works with `execve` of `bin/tfhost`, because uid 0 keeps the capability sets across `execve`. The `sdk` context and exact contexts without capabilities also work with `execve`. A non-root exact context with capabilities cannot keep them across `execve` without ambient capabilities. For that context, the switch child does not call `execve`. It verifies its identity from `/proc/self/status` and `/proc/self/attr/current`, writes the confirmation byte, sets the environment, and starts the app library directly with `dlopen` of the TV glibc. The app keeps the permitted and effective sets until it ends.

| Requested context | UID:GID | Smack label | CapInh | CapPrm | CapEff | CapBnd | CapAmb | NoNewPrivs |
|---|---|---|---|---|---|---|---|---|
| `root` | 0:0 | `User` | `00000000002000e2` | `0000003fffffffff` | `0000003fffffffff` | `0000003fffffffff` | 0 | 0 |
| `sdk` | 901:901 | `System` | `00000000002000e2` | 0 | 0 | `0000003fffffffff` | 0 | 1 |
| exact non-root with `cap_net_bind_service` and `cap_kill` | 5001:100 | `User::Pkg::<package>` | `0000000000000420` | `0000000000000420` | `0000000000000420` | `0000003fffffffff` | 0 | 1 |

The switch command starts `bin/tfhost` with `--library libtfroot.so` on Tizen 3. On Tizen 4 and newer, it starts `/run/tizenforge-root-view/tfdotnet` with the `TizenForge.Loader.dll` of the app package.

| Requested context | UID:GID | Smack label | Groups | CapInh | CapPrm | CapEff | CapBnd | CapAmb | NoNewPrivs |
|---|---|---|---|---|---|---|---|---|---|
| `owner` | 5001:100 | `User::Pkg::<package>` | audio, video, users, display, app_logging | 0 | 0 | 0 | 0 | 0 | 0 |
| `sdk` | 901:901 | `System` | same 21 groups as the SDB SDK shell | `00000000002000e2` | 0 | 0 | `0000003fffffffff` | 0 | 1 |
| `root` | 0:0 | `User` | same 23 groups as the SDB root shell | `00000000002000e2` | `0000003fffffffff` | `0000003fffffffff` | `0000003fffffffff` | 0 | 0 |
| exact owner-like (uid 5001, gid 100, groups audio, video, users, display, app_logging, no capabilities, label of the package) | 5001:100 | `User::Pkg::<package>` | audio, video, users, display, app_logging | 0 | 0 | 0 | `0000003fffffffff` | 0 | 1 |
| exact with `cap_net_bind_service` and `cap_kill` (uid 5001, gid 100, groups audio, video, package label) | 5001:100 | `User::Pkg::<package>` | audio, video | `0000000000000420` | `0000000000000420` | `0000000000000420` | `0000003fffffffff` | `0000000000000420` | 1 |

The exact context with uid 0 gets the capability mask in the inheritable, permitted, effective and bounding sets and clears `NoNewPrivs`. An exact non-root context gets the mask in the inheritable, permitted, effective and ambient sets, keeps the full bounding set and sets `NoNewPrivs` to 1.

The switch host first uses `/run/tizenforge-root-view/tfdotnet`. The root supervisor creates this view with read-only bind mounts of the files that it copied to `/opt/etc/tizenforge-root/runtime`. The supervisor uses `chsmack -a _` on these files and their folders, so they have the Smack floor label `_`. Any label can execute a floor-label file, and a file without `SMACK64EXEC` keeps the Smack label of the requested context. UEP accepts the unsigned host from the read-only `vdfs` bind mount. The supervisor starts each host without arguments and accepts the host when it exits with code 2, the usage exit code of `tfdotnet`. When the kernel refuses direct exec of the dynamic view host, the supervisor and the switch start it through `/lib/ld-linux.so.3` or `/lib/ld-linux-armhf.so.3` after the same probe. A Tizen package does not keep the executable bit of a file, so the package `bin/tfdotnet` can start only through the dynamic loader. The supervisor sets mode `0755` on its runtime copy. When the view host does not start, the switch uses the hosts in this order: the package `bin/tfdotnet` directly and then through the dynamic loader, `corerun` at `/usr/share/dotnet.tizen/netcoreapp/corerun`, `/usr/bin/dotnet-inhouse` when a runtime exists, a dynamic loader with `/usr/bin/dotnet` when a runtime exists, and finally `/usr/bin/dotnet` directly. The shell command tries the next host when a host exits with code 126 or 127. The switch child tries the next host after it applies the requested credentials. `corerun` and the floor-label `tfdotnet` keep the Smack label. `/usr/bin/dotnet` has file capabilities `cap_setgid,cap_sys_admin+ei`, which can change the identity after the switch, so it is the last fallback. The supervisor holds a lock directory next to the socket, with the pid of the live supervisor, so a second boot hook run exits before it changes any mount.

The coordinator sends the switch command to the persistent TizenForge Root service at `/run/tizenforge-root.sock`. The service runs the command as root and returns its output and exit code. The coordinator checks the confirmation line, which gives the switched process id. The owner process stays alive while that process runs. When the owner process ends, a watchdog in the switched process sends `SIGTERM` to it, and ends it after 6 s. The TV ends the owner process without a terminate request when it disables or removes the app, so this signal is the only sign for the app. `tizenforge-app` gives it to the app as `Event::Terminate`. At boot, an app can start before the root service listens. So the coordinator tries again until the TV runs for 60 s. When the root service is not active after that time, the coordinator logs the error and the app exits with code 1. The [TizenForge Root](https://github.com/TizenForge/root) repository describes the boot hook and the routes that establish the root service.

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

The context probe of the .NET host is a headless service app with `context` set to `owner`, `sdk`, `root` or an exact attribute set. Its app library writes `/proc/self/status` and `/proc/self/attr/current` to the app data folder. The Vetro coexistence test starts a detached process that listens on `26201`, `26202` and `8099` and sets `db/sdk/develop/ip` to `127.0.0.1`.
