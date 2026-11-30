//! Update check: compares the latest GitHub release with the running version.
//! Only parsing lives here (testable anywhere); the HTTP request is in the UI.

/// GitHub API endpoint for the newest published release.
pub const LATEST_URL: &str = "https://api.github.com/repos/Dalabad/echopad/releases/latest";

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// Tag as published, e.g. "v0.2.0".
    pub tag: String,
    /// The release's page on GitHub.
    pub url: String,
}

/// "v1.2.3" or "1.2.3-beta" -> (1, 2, 3). Missing parts count as 0.
pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let core = s.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|p| p.parse::<u64>());
    let major = parts.next()?.ok()?;
    let minor = parts.next().unwrap_or(Ok(0)).ok()?;
    let patch = parts.next().unwrap_or(Ok(0)).ok()?;
    Some((major, minor, patch))
}

/// True when `tag` is a strictly newer version than `current`.
pub fn is_newer(tag: &str, current: &str) -> bool {
    matches!((parse_version(tag), parse_version(current)), (Some(t), Some(c)) if t > c)
}

/// Read the GitHub "latest release" JSON: its tag and release page.
pub fn parse_release(json: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let tag = v["tag_name"].as_str()?.to_string();
    let url = v["html_url"].as_str()?.to_string();
    Some(Release { tag, url })
}

/// The release worth offering, if it is newer than `current`.
pub fn available(json: &str, current: &str) -> Option<Release> {
    parse_release(json).filter(|r| is_newer(&r.tag, current))
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"{
        "tag_name": "v0.2.0",
        "html_url": "https://github.com/Dalabad/echopad/releases/tag/v0.2.0",
        "assets": [
            {"name": "notes.txt", "browser_download_url": "https://example.test/notes.txt"},
            {"name": "echopad-v0.2.0-windows-x64.exe", "browser_download_url": "https://example.test/echopad.exe"}
        ]
    }"#;

    #[test]
    fn parses_versions() {
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("0.10"), Some((0, 10, 0)));
        assert_eq!(parse_version("v2.0.0-beta.1"), Some((2, 0, 0)));
        assert_eq!(parse_version("dev-abc"), None);
    }

    #[test]
    fn compares_numerically_not_as_text() {
        assert!(is_newer("v0.10.0", "0.9.0"));
        assert!(is_newer("v0.1.1", "0.1.0"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("v0.0.9", "0.1.0"));
        assert!(!is_newer("garbage", "0.1.0"));
    }

    #[test]
    fn links_to_the_release_page_not_the_exe() {
        let r = parse_release(JSON).unwrap();
        assert_eq!(r.tag, "v0.2.0");
        assert_eq!(r.url, "https://github.com/Dalabad/echopad/releases/tag/v0.2.0");
    }

    #[test]
    fn release_without_page_is_ignored() {
        assert_eq!(parse_release(r#"{"tag_name":"v0.2.0"}"#), None);
    }

    #[test]
    fn offers_only_newer_releases() {
        assert!(available(JSON, "0.1.0").is_some());
        assert!(available(JSON, "0.2.0").is_none());
        assert!(available("not json", "0.1.0").is_none());
    }
}
