//! The privilege contexts that an app can request.

use std::fmt;

/// Capability names of Linux 5.4 in bit order.
pub const CAPABILITIES: &[(&str, u32)] = &[
    ("cap_chown", 0),
    ("cap_dac_override", 1),
    ("cap_dac_read_search", 2),
    ("cap_fowner", 3),
    ("cap_fsetid", 4),
    ("cap_kill", 5),
    ("cap_setgid", 6),
    ("cap_setuid", 7),
    ("cap_setpcap", 8),
    ("cap_linux_immutable", 9),
    ("cap_net_bind_service", 10),
    ("cap_net_broadcast", 11),
    ("cap_net_admin", 12),
    ("cap_net_raw", 13),
    ("cap_ipc_lock", 14),
    ("cap_ipc_owner", 15),
    ("cap_sys_module", 16),
    ("cap_sys_rawio", 17),
    ("cap_sys_chroot", 18),
    ("cap_sys_ptrace", 19),
    ("cap_sys_pacct", 20),
    ("cap_sys_admin", 21),
    ("cap_sys_boot", 22),
    ("cap_sys_nice", 23),
    ("cap_sys_resource", 24),
    ("cap_sys_time", 25),
    ("cap_sys_tty_config", 26),
    ("cap_mknod", 27),
    ("cap_lease", 28),
    ("cap_audit_write", 29),
    ("cap_audit_control", 30),
    ("cap_setfcap", 31),
    ("cap_mac_override", 32),
    ("cap_mac_admin", 33),
    ("cap_syslog", 34),
    ("cap_wake_alarm", 35),
    ("cap_block_suspend", 36),
    ("cap_audit_read", 37),
];

/// The mask of the 38 capabilities of kernel 5.4.
pub const ALL_CAPABILITIES: u64 = (1 << 38) - 1;

const ROOT_GROUPS: &[&str] = &[
    "root",
    "audio",
    "video",
    "display",
    "log",
    "app_logging",
    "usb_device",
    "priv_externalstorage",
    "priv_externalstorage_appdata",
    "priv_tee_client",
    "priv_peripheralio",
    "priv_platform",
    "priv_camera",
    "priv_mediastorage",
    "priv_recorder",
    "priv_internet",
    "priv_network_get",
    "priv_tethering_admin",
    "priv_email",
    "priv_message_read",
    "priv_mapservice",
    "priv_appdebugging",
];

const SDK_GROUPS: &[&str] = &[
    "audio",
    "video",
    "display",
    "sdk",
    "system_share",
    "log",
    "usb_device",
    "priv_externalstorage",
    "priv_tee_client",
    "priv_peripheralio",
    "priv_platform",
    "priv_camera",
    "priv_mediastorage",
    "priv_recorder",
    "priv_internet",
    "priv_network_get",
    "priv_tethering_admin",
    "priv_email",
    "priv_message_read",
    "priv_mapservice",
    "priv_appdebugging",
];

const INHERITABLE_DEFAULT: u64 = 0x20_00e2;

/// A parsed manifest or CLI context request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Owner,
    Root,
    Sdk,
    Exact(Exact),
}

/// Exact uid, gid, groups, capabilities and Smack label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exact {
    pub uid: u32,
    pub gid: u32,
    pub groups: Vec<String>,
    pub capabilities: Vec<String>,
    pub smack: String,
}

/// A request with numeric masks and resolved groups.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Context {
    pub uid: u32,
    pub gid: u32,
    pub groups: Vec<String>,
    pub group_gids: Vec<u32>,
    pub cap_inheritable: u64,
    pub cap_permitted: u64,
    pub cap_effective: u64,
    pub cap_bounding: u64,
    pub cap_ambient: u64,
    pub no_new_privs: bool,
    pub smack: String,
}

/// The identity of a process, as it appears in `/proc/<pid>/status` and `/proc/<pid>/attr/current`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub uid: u32,
    pub gid: u32,
    pub groups: Vec<u32>,
    pub cap_inheritable: u64,
    pub cap_permitted: u64,
    pub cap_effective: u64,
    pub cap_bounding: u64,
    pub cap_ambient: u64,
    pub no_new_privs: u8,
    pub smack: String,
}

impl Request {
    /// Parses `owner`, `root`, `sdk` or `exact:uid=..;gid=..;groups=..;caps=..;smack=..`.
    pub fn parse(text: &str) -> Result<Request, String> {
        match text {
            "owner" => Ok(Request::Owner),
            "root" => Ok(Request::Root),
            "sdk" => Ok(Request::Sdk),
            _ => {
                let body = text.strip_prefix("exact:").ok_or_else(|| format!("unknown privilege context {text:?}"))?;
                let mut uid = None;
                let mut gid = None;
                let mut groups = None;
                let mut caps = None;
                let mut smack = None;
                for part in body.split(';') {
                    let (key, value) = part.split_once('=').ok_or_else(|| "exact context field has no value".to_string())?;
                    match key {
                        "uid" => uid = Some(value.parse::<u32>().map_err(|_| "uid is not a number".to_string())?),
                        "gid" => gid = Some(value.parse::<u32>().map_err(|_| "gid is not a number".to_string())?),
                        "groups" => {
                            groups = Some(if value.is_empty() { Vec::new() } else { value.split(',').map(str::to_string).collect() });
                        }
                        "caps" => {
                            caps = Some(if value.is_empty() { Vec::new() } else { value.split(',').map(str::to_string).collect() });
                        }
                        "smack" => smack = Some(value.to_string()),
                        _ => return Err(format!("unknown exact context field {key:?}")),
                    }
                }
                let exact = Exact {
                    uid: uid.ok_or_else(|| "exact context needs uid".to_string())?,
                    gid: gid.ok_or_else(|| "exact context needs gid".to_string())?,
                    groups: groups.ok_or_else(|| "exact context needs groups".to_string())?,
                    capabilities: caps.ok_or_else(|| "exact context needs caps".to_string())?,
                    smack: smack.ok_or_else(|| "exact context needs smack".to_string())?,
                };
                validate_exact(&exact)?;
                Ok(Request::Exact(exact))
            }
        }
    }

    /// Resolves group names and capability names to numeric values.
    pub fn resolve(&self, groups: &dyn Fn(&str) -> Option<u32>) -> Result<Context, String> {
        match self {
            Request::Owner => Err("the owner context does not use a privilege switch".to_string()),
            Request::Root => Ok(Context {
                uid: 0,
                gid: 0,
                groups: ROOT_GROUPS.iter().map(|name| (*name).to_string()).collect(),
                group_gids: resolve_group_names(ROOT_GROUPS, groups)?,
                cap_inheritable: INHERITABLE_DEFAULT,
                cap_permitted: ALL_CAPABILITIES,
                cap_effective: ALL_CAPABILITIES,
                cap_bounding: ALL_CAPABILITIES,
                cap_ambient: 0,
                no_new_privs: false,
                smack: "User".to_string(),
            }),
            Request::Sdk => Ok(Context {
                uid: 901,
                gid: 901,
                groups: SDK_GROUPS.iter().map(|name| (*name).to_string()).collect(),
                group_gids: resolve_group_names(SDK_GROUPS, groups)?,
                cap_inheritable: INHERITABLE_DEFAULT,
                cap_permitted: 0,
                cap_effective: 0,
                cap_bounding: ALL_CAPABILITIES,
                cap_ambient: 0,
                no_new_privs: true,
                smack: "System".to_string(),
            }),
            Request::Exact(exact) => {
                let masks = capability_mask(&exact.capabilities)?;
                let group_gids = resolve_group_names(&exact.groups, groups)?;
                if exact.uid == 0 {
                    Ok(Context {
                        uid: 0,
                        gid: exact.gid,
                        groups: exact.groups.clone(),
                        group_gids,
                        cap_inheritable: masks,
                        cap_permitted: masks,
                        cap_effective: masks,
                        cap_bounding: masks,
                        cap_ambient: 0,
                        no_new_privs: false,
                        smack: exact.smack.clone(),
                    })
                } else {
                    Ok(Context {
                        uid: exact.uid,
                        gid: exact.gid,
                        groups: exact.groups.clone(),
                        group_gids,
                        cap_inheritable: masks,
                        cap_permitted: masks,
                        cap_effective: masks,
                        cap_bounding: ALL_CAPABILITIES,
                        cap_ambient: masks,
                        no_new_privs: true,
                        smack: exact.smack.clone(),
                    })
                }
            }
        }
    }
}

fn validate_exact(exact: &Exact) -> Result<(), String> {
    for name in &exact.groups {
        if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-') {
            return Err(format!("invalid group name {name:?}"));
        }
    }
    capability_mask(&exact.capabilities)?;
    if exact.smack.is_empty() || !exact.smack.bytes().all(|byte| byte.is_ascii_alphanumeric() || b":_.-".contains(&byte)) {
        return Err(format!("invalid Smack label {:?}", exact.smack));
    }
    Ok(())
}

pub fn capability_mask(names: &[String]) -> Result<u64, String> {
    let mut mask = 0u64;
    for name in names {
        let bit = CAPABILITIES
            .iter()
            .find(|(capability, _)| capability == name)
            .map(|(_, bit)| *bit)
            .ok_or_else(|| format!("unknown capability {name:?}"))?;
        mask |= 1u64 << bit;
    }
    Ok(mask)
}

fn resolve_group_names<S: AsRef<str>>(names: &[S], groups: &dyn Fn(&str) -> Option<u32>) -> Result<Vec<u32>, String> {
    names.iter().map(|name| groups(name.as_ref()).ok_or_else(|| format!("unknown group {:?}", name.as_ref()))).collect()
}

impl Context {
    /// The identity that the final process must have after a switch on a kernel with or without ambient capabilities.
    ///
    /// Linux before 4.3 has no ambient capabilities. A non-root context with capabilities then keeps its
    /// permitted and effective sets, because the switched app starts without `execve`.
    pub fn expected_with(&self, ambient_supported: bool) -> Identity {
        let groups = self.group_gids.clone();
        if self.uid == 0 {
            Identity {
                uid: 0,
                gid: self.gid,
                groups,
                cap_inheritable: self.cap_inheritable,
                cap_permitted: self.cap_bounding,
                cap_effective: self.cap_bounding,
                cap_bounding: self.cap_bounding,
                cap_ambient: 0,
                no_new_privs: u8::from(self.no_new_privs),
                smack: self.smack.clone(),
            }
        } else if ambient_supported {
            let ambient = self.cap_ambient;
            Identity {
                uid: self.uid,
                gid: self.gid,
                groups,
                cap_inheritable: self.cap_inheritable,
                cap_permitted: ambient,
                cap_effective: ambient,
                cap_bounding: self.cap_bounding,
                cap_ambient: ambient,
                no_new_privs: u8::from(self.no_new_privs),
                smack: self.smack.clone(),
            }
        } else {
            Identity {
                uid: self.uid,
                gid: self.gid,
                groups,
                cap_inheritable: self.cap_inheritable,
                cap_permitted: self.cap_permitted,
                cap_effective: self.cap_effective,
                cap_bounding: self.cap_bounding,
                cap_ambient: 0,
                no_new_privs: u8::from(self.no_new_privs),
                smack: self.smack.clone(),
            }
        }
    }
}

impl Identity {
    /// Compares two identities, without regard to the order of the supplementary groups.
    pub fn same_as(&self, other: &Identity) -> bool {
        let mut left = self.groups.clone();
        let mut right = other.groups.clone();
        left.sort_unstable();
        right.sort_unstable();
        left == right
            && self.uid == other.uid
            && self.gid == other.gid
            && self.cap_inheritable == other.cap_inheritable
            && self.cap_permitted == other.cap_permitted
            && self.cap_effective == other.cap_effective
            && self.cap_bounding == other.cap_bounding
            && self.cap_ambient == other.cap_ambient
            && self.no_new_privs == other.no_new_privs
            && self.smack == other.smack
    }

    pub fn encode(&self) -> String {
        format!(
            "uid={};gid={};groups={};inh=0x{:x};prm=0x{:x};eff=0x{:x};bnd=0x{:x};amb=0x{:x};nnp={};smack={}",
            self.uid,
            self.gid,
            self.groups.iter().map(u32::to_string).collect::<Vec<_>>().join(","),
            self.cap_inheritable,
            self.cap_permitted,
            self.cap_effective,
            self.cap_bounding,
            self.cap_ambient,
            self.no_new_privs,
            self.smack,
        )
    }

    pub fn parse(text: &str) -> Result<Identity, String> {
        let mut uid = None;
        let mut gid = None;
        let mut groups = None;
        let mut inh = None;
        let mut prm = None;
        let mut eff = None;
        let mut bnd = None;
        let mut amb = None;
        let mut nnp = None;
        let mut smack = None;
        for part in text.split(';') {
            let (key, value) = part.split_once('=').ok_or_else(|| "identity field has no value".to_string())?;
            let number = |value: &str| -> Result<u64, String> {
                if let Some(hex) = value.strip_prefix("0x") { u64::from_str_radix(hex, 16) } else { value.parse::<u64>() }
                    .map_err(|_| format!("invalid number {value:?}"))
            };
            match key {
                "uid" => uid = Some(number(value)? as u32),
                "gid" => gid = Some(number(value)? as u32),
                "groups" => {
                    groups = Some(if value.is_empty() {
                        Vec::new()
                    } else {
                        value
                            .split(',')
                            .map(|item| item.parse::<u32>().map_err(|_| format!("invalid group {item:?}")))
                            .collect::<Result<Vec<_>, _>>()?
                    });
                }
                "inh" => inh = Some(number(value)?),
                "prm" => prm = Some(number(value)?),
                "eff" => eff = Some(number(value)?),
                "bnd" => bnd = Some(number(value)?),
                "amb" => amb = Some(number(value)?),
                "nnp" => nnp = Some(number(value)? as u8),
                "smack" => smack = Some(value.to_string()),
                _ => return Err(format!("unknown identity field {key:?}")),
            }
        }
        Ok(Identity {
            uid: uid.ok_or_else(|| "identity needs uid".to_string())?,
            gid: gid.ok_or_else(|| "identity needs gid".to_string())?,
            groups: groups.ok_or_else(|| "identity needs groups".to_string())?,
            cap_inheritable: inh.ok_or_else(|| "identity needs inh".to_string())?,
            cap_permitted: prm.ok_or_else(|| "identity needs prm".to_string())?,
            cap_effective: eff.ok_or_else(|| "identity needs eff".to_string())?,
            cap_bounding: bnd.ok_or_else(|| "identity needs bnd".to_string())?,
            cap_ambient: amb.ok_or_else(|| "identity needs amb".to_string())?,
            no_new_privs: nnp.ok_or_else(|| "identity needs nnp".to_string())?,
            smack: smack.ok_or_else(|| "identity needs smack".to_string())?,
        })
    }
}

impl fmt::Display for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.encode())
    }
}

/// Parses the names and GIDs of `/etc/group`.
pub fn parse_group_table(text: &str) -> std::collections::HashMap<String, u32> {
    let mut table = std::collections::HashMap::new();
    for line in text.lines() {
        let mut fields = line.split(':');
        let (Some(name), Some(_), Some(gid)) = (fields.next(), fields.next(), fields.next()) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        if let Ok(gid) = gid.parse::<u32>() {
            table.insert(name.to_string(), gid);
        }
    }
    table
}

/// Reads the group table of the TV from `/etc/group`.
pub fn read_group_table() -> Result<std::collections::HashMap<String, u32>, String> {
    let text = std::fs::read_to_string("/etc/group").map_err(|error| format!("cannot read /etc/group: {error}"))?;
    Ok(parse_group_table(&text))
}

/// Resolves a context text with the group table of the TV.
pub fn resolve_context(text: &str) -> Result<Context, String> {
    let table = read_group_table()?;
    Request::parse(text)?.resolve(&|name| table.get(name).copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(name: &str) -> Option<u32> {
        match name {
            "root" => Some(0),
            "audio" => Some(29),
            "video" => Some(44),
            "display" => Some(201),
            "log" => Some(1901),
            "app_logging" => Some(6509),
            "usb_device" => Some(6525),
            "sdk" => Some(901),
            "system_share" => Some(1051),
            other if other.starts_with("priv_") => Some(10000),
            _ => None,
        }
    }

    #[test]
    fn presets_parse_and_resolve() {
        let root = Request::parse("root").unwrap().resolve(&lookup).unwrap();
        assert_eq!((root.uid, root.gid), (0, 0));
        assert_eq!(root.smack, "User");
        assert_eq!(root.cap_effective, ALL_CAPABILITIES);
        assert_eq!(root.expected_with(true).cap_effective, ALL_CAPABILITIES);
        let sdk = Request::parse("sdk").unwrap().resolve(&lookup).unwrap();
        assert_eq!((sdk.uid, sdk.gid), (901, 901));
        assert_eq!(sdk.smack, "System");
        assert_eq!(sdk.cap_effective, 0);
        assert!(sdk.no_new_privs);
        assert!(Request::parse("owner").unwrap().resolve(&lookup).is_err());
    }

    #[test]
    fn exact_contexts_parse_and_validate() {
        let request =
            Request::parse("exact:uid=5001;gid=100;groups=audio,video;caps=cap_net_bind_service,cap_kill;smack=User::Pkg::x").unwrap();
        let context = request.resolve(&lookup).unwrap();
        assert_eq!(context.uid, 5001);
        assert_eq!(context.group_gids, vec![29, 44]);
        assert_eq!(context.cap_ambient, (1 << 5) | (1 << 10));
        assert_eq!(context.expected_with(true).cap_effective, (1 << 5) | (1 << 10));
        assert_eq!(
            Request::parse("exact:uid=0;gid=0;groups=;caps=cap_net_bind_service;smack=User")
                .unwrap()
                .resolve(&lookup)
                .unwrap()
                .expected_with(true)
                .cap_bounding,
            1 << 10
        );
        assert!(
            Request::parse("exact:uid=1;gid=1;groups=missing;caps=;smack=User").is_err()
                || Request::parse("exact:uid=1;gid=1;groups=missing;caps=;smack=User").unwrap().resolve(&lookup).is_err()
        );
        assert!(Request::parse("exact:uid=1;gid=1;groups=;caps=cap_fake;smack=User").is_err());
        assert!(Request::parse("exact:uid=1;gid=1;groups=;caps=;smack=bad label").is_err());
        assert!(Request::parse("other").is_err());
    }

    #[test]
    fn a_kernel_without_ambient_keeps_non_root_capabilities_without_exec() {
        let context = Request::parse("exact:uid=5001;gid=100;groups=audio;caps=cap_net_bind_service,cap_kill;smack=User")
            .unwrap()
            .resolve(&lookup)
            .unwrap();
        let masks = (1 << 5) | (1 << 10);
        let without = context.expected_with(false);
        assert_eq!(without.cap_permitted, masks);
        assert_eq!(without.cap_effective, masks);
        assert_eq!(without.cap_ambient, 0);
        let with = context.expected_with(true);
        assert_eq!(with.cap_permitted, masks);
        assert_eq!(with.cap_effective, masks);
        assert_eq!(with.cap_ambient, masks);
        let sdk = Request::parse("sdk").unwrap().resolve(&lookup).unwrap();
        assert_eq!(sdk.expected_with(false), sdk.expected_with(true));
        let root = Request::parse("root").unwrap().resolve(&lookup).unwrap();
        assert_eq!(root.expected_with(false), root.expected_with(true));
        let empty = Request::parse("exact:uid=5001;gid=100;groups=;caps=;smack=User").unwrap().resolve(&lookup).unwrap();
        assert_eq!(empty.expected_with(false), empty.expected_with(true));
    }

    #[test]
    fn group_tables_parse_names_and_ids() {
        let table = parse_group_table("root:x:0:\naudio:x:29:\nbroken\nempty:x::\nsdk:x:901:user\n");
        assert_eq!(table.get("root"), Some(&0));
        assert_eq!(table.get("audio"), Some(&29));
        assert_eq!(table.get("sdk"), Some(&901));
        assert!(!table.contains_key("broken"));
        assert!(!table.contains_key("empty"));
    }

    #[test]
    fn identities_round_trip() {
        let identity = Identity {
            uid: 901,
            gid: 901,
            groups: vec![29, 44, 901],
            cap_inheritable: 0x20_00e2,
            cap_permitted: 0,
            cap_effective: 0,
            cap_bounding: ALL_CAPABILITIES,
            cap_ambient: 0,
            no_new_privs: 1,
            smack: "System".to_string(),
        };
        assert_eq!(Identity::parse(&identity.encode()).unwrap(), identity);
        assert!(Identity::parse("uid=1").is_err());
    }
}
