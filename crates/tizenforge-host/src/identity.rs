//! Checks the identity of the switched process against the switch marker.

use std::collections::HashMap;

/// Compares the expected identity text with `/proc/self/status` and the Smack label.
///
/// Kernel 4.1 has no `CapAmb` line and no `NoNewPrivs` line in the status file. A missing `CapAmb`
/// is zero. A missing `NoNewPrivs` comes from `nnp_fallback`.
pub fn identity_matches(expected_text: &str, status: &str, smack: &str, nnp_fallback: impl FnOnce() -> Option<u8>) -> Result<(), String> {
    let mut expected = HashMap::new();
    for part in expected_text.split(';') {
        let (key, value) = part.split_once('=').ok_or_else(|| "the expected identity is invalid".to_string())?;
        if key.is_empty() {
            return Err("the expected identity is invalid".to_string());
        }
        expected.insert(key, value);
    }
    let field = |name: &str| expected.get(name).copied().ok_or_else(|| "the expected identity is incomplete".to_string());
    let uid: u32 = field("uid")?.parse().map_err(|_| "the expected identity has invalid numbers".to_string())?;
    let gid: u32 = field("gid")?.parse().map_err(|_| "the expected identity has invalid numbers".to_string())?;
    let inh = parse_expected_capability(field("inh")?)?;
    let prm = parse_expected_capability(field("prm")?)?;
    let eff = parse_expected_capability(field("eff")?)?;
    let bnd = parse_expected_capability(field("bnd")?)?;
    let amb = parse_expected_capability(field("amb")?)?;
    let nnp: u8 = field("nnp")?.parse().map_err(|_| "the expected identity has invalid numbers".to_string())?;
    let smack_expected = field("smack")?;
    let mut expected_groups = Vec::new();
    for item in field("groups")?.split(',').filter(|item| !item.is_empty()) {
        expected_groups.push(item.parse::<u32>().map_err(|_| "the expected groups are invalid".to_string())?);
    }
    expected_groups.sort_unstable();

    let mut have_uid = false;
    let mut have_gid = false;
    let mut have_groups = false;
    let mut have_inh = false;
    let mut have_prm = false;
    let mut have_eff = false;
    let mut have_bnd = false;
    let mut have_nnp = false;
    let mut actual_uid = 0;
    let mut actual_gid = 0;
    let mut actual_groups = Vec::new();
    let mut actual_inh = 0;
    let mut actual_prm = 0;
    let mut actual_eff = 0;
    let mut actual_bnd = 0;
    let mut actual_amb = 0;
    let mut actual_nnp = 0;
    for line in status.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if key == "Uid" || key == "Gid" {
            let fields: Vec<&str> = value.split_whitespace().collect();
            if fields.len() != 4 {
                return Err(format!("the {key} fields are invalid"));
            }
            let mut numbers = [0u32; 4];
            for (index, field) in fields.iter().enumerate() {
                numbers[index] = field.parse::<u32>().map_err(|_| format!("the {key} fields differ"))?;
                if numbers[index] != numbers[0] {
                    return Err(format!("the {key} fields differ"));
                }
            }
            if key == "Uid" {
                actual_uid = numbers[0];
                have_uid = true;
            } else {
                actual_gid = numbers[0];
                have_gid = true;
            }
            continue;
        }
        if key == "Groups" {
            actual_groups.clear();
            for item in value.split_whitespace() {
                actual_groups.push(item.parse::<u32>().map_err(|_| "the process groups are invalid".to_string())?);
            }
            actual_groups.sort_unstable();
            have_groups = true;
            continue;
        }
        if key == "NoNewPrivs" {
            actual_nnp = value.parse::<u8>().map_err(|_| "the NoNewPrivs field is invalid".to_string())?;
            have_nnp = true;
            continue;
        }
        if key == "CapInh" || key == "CapPrm" || key == "CapEff" || key == "CapBnd" || key == "CapAmb" {
            let capability = parse_status_capability(value).map_err(|_| format!("the {key} field is invalid"))?;
            match key {
                "CapInh" => {
                    actual_inh = capability;
                    have_inh = true;
                }
                "CapPrm" => {
                    actual_prm = capability;
                    have_prm = true;
                }
                "CapEff" => {
                    actual_eff = capability;
                    have_eff = true;
                }
                "CapBnd" => {
                    actual_bnd = capability;
                    have_bnd = true;
                }
                _ => actual_amb = capability,
            }
        }
    }
    if !have_uid || !have_gid || !have_groups || !have_inh || !have_prm || !have_eff || !have_bnd {
        return Err("the process status is incomplete".to_string());
    }
    if !have_nnp {
        actual_nnp = nnp_fallback().ok_or_else(|| "the process status is incomplete".to_string())?;
    }
    if actual_uid != uid {
        return Err(format!("uid {actual_uid} is not {uid}"));
    }
    if actual_gid != gid {
        return Err(format!("gid {actual_gid} is not {gid}"));
    }
    if actual_groups != expected_groups {
        return Err("the groups differ".to_string());
    }
    if actual_inh != inh || actual_prm != prm || actual_eff != eff || actual_bnd != bnd || actual_amb != amb {
        return Err(format!(
            "the capability sets differ: inh=0x{actual_inh:x} prm=0x{actual_prm:x} eff=0x{actual_eff:x} bnd=0x{actual_bnd:x} amb=0x{actual_amb:x}"
        ));
    }
    if actual_nnp != nnp {
        return Err(format!("NoNewPrivs {actual_nnp} is not {nnp}"));
    }
    let actual_smack = smack.trim_matches(|character| matches!(character, '\0' | '\n' | '\r' | ' ' | '\t'));
    if actual_smack != smack_expected {
        return Err(format!("the Smack label is {actual_smack} not {smack_expected}"));
    }
    Ok(())
}

fn parse_expected_capability(text: &str) -> Result<u64, String> {
    if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).map_err(|_| "the expected identity has invalid numbers".to_string())
    } else {
        text.parse::<u64>().map_err(|_| "the expected identity has invalid numbers".to_string())
    }
}

fn parse_status_capability(text: &str) -> Result<u64, String> {
    let text = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")).unwrap_or(text);
    u64::from_str_radix(text, 16).map_err(|_| "the status capability field is invalid".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPECTED: &str =
        "uid=0;gid=0;groups=0,29,44;inh=0x2000e2;prm=0x3fffffffff;eff=0x3fffffffff;bnd=0x3fffffffff;amb=0x0;nnp=0;smack=User";

    #[test]
    fn a_matching_status_is_accepted() {
        let status = "Uid:\t0\t0\t0\t0\nGid:\t0\t0\t0\t0\nGroups:\t44 0 29 \nCapInh:\t00000000002000e2\nCapPrm:\t0000003fffffffff\nCapEff:\t0000003fffffffff\nCapBnd:\t0000003fffffffff\nCapAmb:\t0000000000000000\nNoNewPrivs:\t0\n";
        assert!(identity_matches(EXPECTED, status, "User\n", || None).is_ok());
    }

    #[test]
    fn kernel_4_1_status_without_cap_amb_and_no_new_privs_is_accepted() {
        let expected = "uid=901;gid=901;groups=29;inh=0x2000e2;prm=0x0;eff=0x0;bnd=0x3fffffffff;amb=0x0;nnp=1;smack=System";
        let status = "Uid:\t901\t901\t901\t901\nGid:\t901\t901\t901\t901\nGroups:\t29 \nCapInh:\t00000000002000e2\nCapPrm:\t0000000000000000\nCapEff:\t0000000000000000\nCapBnd:\t0000003fffffffff\n";
        assert!(identity_matches(expected, status, "System", || Some(1)).is_ok());
        assert!(identity_matches(expected, status, "System", || Some(0)).is_err());
        assert!(identity_matches(expected, status, "System", || None).is_err());
    }

    #[test]
    fn different_values_are_rejected() {
        let status = "Uid:\t0\t0\t0\t0\nGid:\t0\t0\t0\t0\nGroups:\t0 29 44\nCapInh:\t00000000002000e2\nCapPrm:\t0000003fffffffff\nCapEff:\t0000003fffffffff\nCapBnd:\t0000003fffffffff\nCapAmb:\t0000000000000000\nNoNewPrivs:\t0\n";
        assert!(identity_matches(&EXPECTED.replace("uid=0", "uid=901"), status, "User", || None).is_err());
        assert!(identity_matches(EXPECTED, status, "System", || None).is_err());
        assert!(identity_matches(&EXPECTED.replace("groups=0,29,44", "groups=0,29"), status, "User", || None).is_err());
        assert!(identity_matches(&EXPECTED.replace("prm=0x3fffffffff", "prm=0x0"), status, "User", || None).is_err());
        assert!(identity_matches(&EXPECTED.replace("amb=0x0", "amb=0x400"), status, "User", || None).is_err());
        assert!(identity_matches("uid=0", status, "User", || None).is_err());
        let differ = "Uid:\t0\t0\t1\t0\nGid:\t0\t0\t0\t0\nGroups:\t0 29 44\nCapInh:\t0\nCapPrm:\t0\nCapEff:\t0\nCapBnd:\t0\nCapAmb:\t0\nNoNewPrivs:\t0\n";
        assert!(identity_matches(&EXPECTED.replace("0x2000e2", "0").replace("0x3fffffffff", "0"), differ, "User", || None).is_err());
    }
}
