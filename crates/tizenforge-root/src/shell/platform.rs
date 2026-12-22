use std::fs;

const TIZEN_RELEASE: &str = "/etc/tizen-release";

/// The bootstrap backend for the TV's Tizen generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RootBackend {
    Archive,
    VddebugMenu,
}

/// Reads the platform version from `/etc/tizen-release`.
pub(crate) fn release_platform_version() -> Option<String> {
    let text = fs::read_to_string(TIZEN_RELEASE).ok()?;
    parse_release_platform_version(&text)
}

/// Parses `VERSION = 10.0.0` or `Tizen10/TV ...` from a release file.
pub(crate) fn parse_release_platform_version(text: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("VERSION") {
            let rest = rest.trim_start();
            if let Some(rest) = rest.strip_prefix('=') {
                let version = version_prefix(rest.trim_start());
                if let Some(version) = version {
                    return Some(version);
                }
            }
        }
    }
    for line in text.lines() {
        let line = line.trim_start();
        if let Some(rest) = line.strip_prefix("Tizen") {
            let version = version_prefix(rest.trim_start());
            if let Some(version) = version {
                return Some(version);
            }
        }
    }
    None
}

fn version_prefix(text: &str) -> Option<String> {
    let version: String = text.chars().take_while(|character| character.is_ascii_digit() || *character == '.').collect();
    let parts: Vec<&str> = version.split('.').collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let major = parts.first()?;
    if major.is_empty() || major.len() > 2 || !major.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    for part in &parts[1..] {
        if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
    }
    Some(version)
}

fn platform_major(value: Option<&str>) -> Option<u32> {
    let value = value?;
    if version_prefix(value).as_deref() != Some(value) {
        return None;
    }
    value.split('.').next()?.parse().ok()
}

/// Chooses the backend from the platform major version. Unknown versions keep the archive path.
pub(crate) fn backend_for_platform_version(value: Option<&str>) -> RootBackend {
    if platform_major(value) == Some(10) { RootBackend::VddebugMenu } else { RootBackend::Archive }
}

/// Vetro falls back from the archive route to vddebugmenu once on Tizen 6-9 when the archive route is blocked.
pub(crate) fn allows_vddebug_fallback(value: Option<&str>) -> bool {
    matches!(platform_major(value), Some(6..=9))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_versions_are_parsed_like_vetro() {
        assert_eq!(parse_release_platform_version("VERSION = 10.0.0\n"), Some("10.0.0".into()));
        assert_eq!(parse_release_platform_version("Tizen10/TV 2025\nVERSION = 10.0.0\n"), Some("10.0.0".into()));
        assert_eq!(parse_release_platform_version("Tizen7/TV\n"), Some("7".into()));
        assert_eq!(parse_release_platform_version("VERSION=7.0\n"), Some("7.0".into()));
        assert_eq!(parse_release_platform_version("VERSION = 10.0.0.1\n"), None);
        assert_eq!(parse_release_platform_version("not a version\n"), None);
    }

    #[test]
    fn tizen_10_selects_vddebugmenu() {
        assert_eq!(backend_for_platform_version(Some("10.0.0")), RootBackend::VddebugMenu);
        assert_eq!(backend_for_platform_version(Some("7.0.0")), RootBackend::Archive);
        assert_eq!(backend_for_platform_version(None), RootBackend::Archive);
        assert!(allows_vddebug_fallback(Some("6.5")));
        assert!(allows_vddebug_fallback(Some("9.0")));
        assert!(!allows_vddebug_fallback(Some("10.0")));
        assert!(!allows_vddebug_fallback(Some("5.5")));
        assert!(!allows_vddebug_fallback(None));
    }
}
