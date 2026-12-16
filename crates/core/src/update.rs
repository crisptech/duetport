//! Update check: compares our version with the latest GitHub release. The app only tells the
//! user and links to the release page; it never downloads or installs anything by itself.

use serde_json::Value;

pub const RELEASES_API: &str = "https://api.github.com/repos/crisptech/duetport/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/crisptech/duetport/releases";
pub const CHECK_EVERY_SECS: u64 = 24 * 60 * 60;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// `None` sorts after any pre-release, so 1.0.0 > 1.0.0-beta.
    pub stable: Option<()>,
    pub pre: String,
}

/// Parses `1.2.3`, `v1.2.3` and `1.2.3-beta.1` (build metadata after `+` is ignored).
pub fn parse_version(s: &str) -> Option<Version> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let s = s.split('+').next()?;
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, p.to_string()),
        None => (s, String::new()),
    };
    let mut it = core.split('.');
    let major = it.next()?.parse().ok()?;
    let minor = it.next()?.parse().ok()?;
    let patch = it.next()?.parse().ok()?;
    if it.next().is_some() {
        return None;
    }
    Some(Version { major, minor, patch, stable: pre.is_empty().then_some(()), pre })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub url: String,
}

/// Reads GitHub's "latest release" JSON. Returns the release only when it is newer than
/// `current`, published, not a pre-release, and its page is on our repository.
pub fn newer_release(current: &str, body: &str) -> Option<Release> {
    let v: Value = serde_json::from_str(body).ok()?;
    if v["draft"].as_bool().unwrap_or(false) || v["prerelease"].as_bool().unwrap_or(false) {
        return None;
    }
    let tag = v["tag_name"].as_str()?;
    let url = v["html_url"].as_str()?;
    if !url.starts_with("https://github.com/crisptech/duetport/releases/") {
        return None;
    }
    (parse_version(tag)? > parse_version(current)?).then(|| Release { version: tag.trim_start_matches('v').to_string(), url: url.to_string() })
}

/// True when the last check is old enough (or never happened, or the clock went backwards).
pub fn check_due(last: Option<u64>, now: u64) -> bool {
    match last {
        None => true,
        Some(t) if t > now => true,
        Some(t) => now - t >= CHECK_EVERY_SECS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_order() {
        let v = |s| parse_version(s).unwrap();
        assert!(v("0.1.1") > v("0.1.0"));
        assert!(v("0.10.0") > v("0.9.9"));
        assert!(v("1.0.0") > v("1.0.0-beta.2"));
        assert!(v("v1.2.3") == v("1.2.3"));
        assert!(v("1.2.3+build.5") == v("1.2.3"));
        assert!(parse_version("1.2").is_none());
        assert!(parse_version("1.2.3.4").is_none());
        assert!(parse_version("latest").is_none());
    }

    fn release(tag: &str, draft: bool, pre: bool) -> String {
        format!(
            r#"{{"tag_name":"{tag}","html_url":"https://github.com/crisptech/duetport/releases/tag/{tag}","draft":{draft},"prerelease":{pre}}}"#
        )
    }

    #[test]
    fn finds_a_newer_release() {
        let r = newer_release("0.1.0", &release("v0.2.0", false, false)).unwrap();
        assert_eq!(r.version, "0.2.0");
        assert!(r.url.ends_with("/tag/v0.2.0"));
    }

    #[test]
    fn ignores_same_older_draft_and_prerelease() {
        assert!(newer_release("0.2.0", &release("v0.2.0", false, false)).is_none());
        assert!(newer_release("0.2.0", &release("v0.1.9", false, false)).is_none());
        assert!(newer_release("0.1.0", &release("v0.2.0", true, false)).is_none());
        assert!(newer_release("0.1.0", &release("v0.2.0", false, true)).is_none());
    }

    #[test]
    fn ignores_errors_and_foreign_links() {
        assert!(newer_release("0.1.0", r#"{"message":"Not Found"}"#).is_none());
        assert!(newer_release("0.1.0", "<html>rate limited</html>").is_none());
        let foreign = r#"{"tag_name":"v9.0.0","html_url":"https://evil.example/","draft":false,"prerelease":false}"#;
        assert!(newer_release("0.1.0", foreign).is_none());
    }

    #[test]
    fn once_a_day() {
        assert!(check_due(None, 1000));
        assert!(!check_due(Some(1000), 1000 + 3600));
        assert!(check_due(Some(1000), 1000 + CHECK_EVERY_SECS));
        assert!(check_due(Some(5000), 1000), "clock moved back");
    }
}
