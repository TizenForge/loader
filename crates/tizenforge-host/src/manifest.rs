//! The small XML reader for the host values of `tizen-manifest.xml`.

/// Returns the value of the metadata key of the first app element with `app_id`.
pub fn lookup_metadata(xml: &str, app_id: &str, key: &str) -> Option<String> {
    let mut names: Vec<&str> = Vec::new();
    let mut matches: Vec<bool> = Vec::new();
    let mut index = 0;
    while let Some(relative) = xml[index..].find('<') {
        let start = index + relative;
        let rest = &xml[start..];
        if rest.starts_with("<!--") {
            index = rest.find("-->").map_or(xml.len(), |end| start + end + 3);
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            index = rest.find("]]>").map_or(xml.len(), |end| start + end + 3);
            continue;
        }
        if rest.starts_with("<?") || rest.starts_with("<!") {
            let Some(end) = find_tag_end(xml, start + 2) else {
                break;
            };
            index = end + 1;
            continue;
        }
        let Some(end) = find_tag_end(xml, start + 1) else {
            break;
        };
        let inner = xml[start + 1..end].trim();
        if let Some(closing) = inner.strip_prefix('/') {
            let name = closing.trim();
            if names.last().is_some_and(|open| *open == name) {
                names.pop();
                matches.pop();
            }
            index = end + 1;
            continue;
        }
        let self_closing = inner.ends_with('/');
        let body = if self_closing { inner[..inner.len() - 1].trim_end() } else { inner };
        let (name, attributes) = parse_start(body);
        let element_matches = if names.len() == 1 { attribute(&attributes, "appid") == Some(app_id) } else { false };
        if names.len() == 2 && matches.get(1).copied().unwrap_or(false) && name == "metadata" && attribute(&attributes, "key") == Some(key)
        {
            return attribute(&attributes, "value").map(str::to_string);
        }
        if !self_closing {
            names.push(name);
            matches.push(element_matches);
        }
        index = end + 1;
    }
    None
}

fn find_tag_end(xml: &str, start: usize) -> Option<usize> {
    let bytes = xml.as_bytes();
    let mut quote = None;
    let mut index = start;
    while index < bytes.len() {
        let byte = bytes[index];
        if let Some(active) = quote {
            if byte == active {
                quote = None;
            }
        } else if byte == b'"' || byte == b'\'' {
            quote = Some(byte);
        } else if byte == b'>' {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn parse_start(body: &str) -> (&str, Vec<(String, String)>) {
    let bytes = body.as_bytes();
    let mut index = 0;
    while index < bytes.len() && !bytes[index].is_ascii_whitespace() {
        index += 1;
    }
    let name = &body[..index];
    let mut attributes = Vec::new();
    while index < bytes.len() {
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }
        let name_start = index;
        while index < bytes.len() && !bytes[index].is_ascii_whitespace() && bytes[index] != b'=' {
            index += 1;
        }
        let attribute_name = &body[name_start..index];
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() || bytes[index] != b'=' {
            while index < bytes.len() && !bytes[index].is_ascii_whitespace() {
                index += 1;
            }
            if !attribute_name.is_empty() {
                attributes.push((attribute_name.to_string(), String::new()));
            }
            continue;
        }
        index += 1;
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }
        let quote = bytes[index];
        index += 1;
        let value_start = index;
        if quote == b'"' || quote == b'\'' {
            while index < bytes.len() && bytes[index] != quote {
                index += 1;
            }
            let value = &body[value_start..index];
            if index < bytes.len() {
                index += 1;
            }
            attributes.push((attribute_name.to_string(), unescape(value)));
        } else {
            while index < bytes.len() && !bytes[index].is_ascii_whitespace() {
                index += 1;
            }
            attributes.push((attribute_name.to_string(), unescape(&body[value_start..index])));
        }
    }
    (name, attributes)
}

fn attribute<'a>(attributes: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attributes.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
}

fn unescape(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(position) = rest.find('&') {
        output.push_str(&rest[..position]);
        let after = &rest[position + 1..];
        let Some(end) = after.find(';') else {
            output.push('&');
            output.push_str(after);
            return output;
        };
        let entity = &after[..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16).ok().and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => entity[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match decoded {
            Some(character) => output.push(character),
            None => {
                output.push('&');
                output.push_str(entity);
                output.push(';');
            }
        }
        rest = &after[end + 1..];
    }
    output.push_str(rest);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest xmlns="http://tizen.org/ns/packages" api-version="4" package="org.example.test" version="1.0.0">
    <profile name="tv-samsung"/>
    <ui-application appid="org.example.test" exec="TizenForge.Loader.dll" type="dotnet">
        <label>Test &amp; Demo</label>
        <metadata key="tizenforge.loader.library" value="libtest.so"/>
        <metadata key="tizenforge.loader.context" value="exact:uid=1;gid=2;groups=&quot;x&quot;;caps=;smack=User"/>
        <metadata key="tizenforge.loader.trace" value="/tmp/trace.request"/>
    </ui-application>
    <ui-application appid="org.example.other" exec="other">
        <metadata key="tizenforge.loader.library" value="libother.so"/>
    </ui-application>
    <service-application appid="org.example.test.service" exec="service">
        <metadata key="tizenforge.loader.library" value="libservice.so"/>
        <metadata key="extra"><!-- comment --></metadata>
    </service-application>
</manifest>
"#;

    #[test]
    fn metadata_reads_the_matching_app_only() {
        assert_eq!(lookup_metadata(MANIFEST, "org.example.test", "tizenforge.loader.library").as_deref(), Some("libtest.so"));
        assert_eq!(
            lookup_metadata(MANIFEST, "org.example.test", "tizenforge.loader.context").as_deref(),
            Some("exact:uid=1;gid=2;groups=\"x\";caps=;smack=User")
        );
        assert_eq!(lookup_metadata(MANIFEST, "org.example.test", "tizenforge.loader.trace").as_deref(), Some("/tmp/trace.request"));
        assert_eq!(lookup_metadata(MANIFEST, "org.example.other", "tizenforge.loader.library").as_deref(), Some("libother.so"));
        assert_eq!(lookup_metadata(MANIFEST, "org.example.test.service", "tizenforge.loader.library").as_deref(), Some("libservice.so"));
        assert_eq!(lookup_metadata(MANIFEST, "org.example.test", "missing"), None);
        assert_eq!(lookup_metadata(MANIFEST, "org.example.missing", "tizenforge.loader.library"), None);
    }

    #[test]
    fn single_quotes_and_self_closing_elements_work() {
        let xml = "<manifest><ui-application appid='a'><metadata value='one.png' key='k'/></ui-application></manifest>";
        assert_eq!(lookup_metadata(xml, "a", "k").as_deref(), Some("one.png"));
    }
}
