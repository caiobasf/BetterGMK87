//! Optional check for a newer app release on GitHub. It only reads; nothing is downloaded or installed.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use semver::Version;

pub const REPOSITORY: &str = "https://github.com/caiobasf/BetterGMK87";
const LATEST_API: &str = "https://api.github.com/repos/caiobasf/BetterGMK87/releases/latest";
const ENDPOINT_ENV: &str = "GMK87_RELEASES_URL";
const INTERVAL_SECS: i64 = 24 * 60 * 60;
const TIMEOUT: Duration = Duration::from_secs(8);
const MAX_NOTES: usize = 2000;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Release {
    pub version: Version,
    pub url: String,
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Failed(String),
}

#[derive(Default)]
pub struct Shared {
    state: Mutex<State>,
}

impl Shared {
    pub fn state(&self) -> State {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Starts a check on its own thread; does nothing while one is running.
    pub fn start(self: &Arc<Self>, ctx: &eframe::egui::Context) {
        if let Ok(mut state) = self.state.lock() {
            if *state == State::Checking {
                return;
            }
            *state = State::Checking;
        }
        let shared = self.clone();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("app-update".into())
            .spawn(move || {
                let result = fetch();
                if let Err(e) = &result {
                    tracing::info!(error = %e, "app update check failed");
                }
                if let Ok(mut state) = shared.state.lock() {
                    *state = match result {
                        Ok(Some(r)) if is_newer(&current(), &r.version) => State::Available(r),
                        Ok(_) => State::UpToDate,
                        Err(e) => State::Failed(e),
                    };
                }
                ctx.request_repaint();
            });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "no update-check thread");
            if let Ok(mut state) = self.state.lock() {
                *state = State::Failed(e.to_string());
            }
        }
    }
}

pub fn current() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or_else(|_| Version::new(0, 0, 0))
}

pub fn is_newer(current: &Version, latest: &Version) -> bool {
    latest > current
}

/// Whether a release found earlier is still worth showing: newer, and not dismissed.
pub fn worth_showing(found: &Release, current: &Version, dismissed: Option<&str>) -> bool {
    is_newer(current, &found.version) && dismissed != Some(found.version.to_string().as_str())
}

pub fn due(last_check: Option<i64>, now: i64) -> bool {
    last_check.is_none_or(|t| now.saturating_sub(t) >= INTERVAL_SECS || t > now)
}

fn fetch() -> Result<Option<Release>, String> {
    let url = std::env::var(ENDPOINT_ENV).unwrap_or_else(|_| LATEST_API.to_string());
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .build()
        .into();
    let response = agent
        .get(&url)
        .header("User-Agent", "BetterGMK87")
        .header("Accept", "application/vnd.github+json")
        .call();
    match response {
        Ok(mut r) => {
            let body = r.body_mut().read_to_string().map_err(|e| e.to_string())?;
            parse(&body)
        }
        // No published release, or a private repository: nothing to offer.
        Err(ureq::Error::StatusCode(404)) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// `None` for drafts, pre-releases and pages that are not on github.com.
pub fn parse(json: &str) -> Result<Option<Release>, String> {
    let value: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let flag = |key: &str| value.get(key).and_then(|v| v.as_bool()).unwrap_or(false);
    if flag("draft") || flag("prerelease") {
        return Ok(None);
    }
    let tag = value
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or("no tag_name")?;
    let version = Version::parse(tag.trim_start_matches(['v', 'V'])).map_err(|e| e.to_string())?;
    let url = value
        .get("html_url")
        .and_then(|v| v.as_str())
        .filter(|u| u.starts_with("https://github.com/"))
        .ok_or("no release page")?
        .to_string();
    let notes = plain_notes(value.get("body").and_then(|v| v.as_str()).unwrap_or_default());
    Ok(Some(Release {
        version,
        url,
        notes,
    }))
}

/// Release notes without Markdown markers, cut to a size that fits a dialog.
pub fn plain_notes(body: &str) -> String {
    let lines: Vec<String> = body
        .lines()
        .map(|l| {
            let l = l.trim();
            let l = l.replace("**", "");
            if let Some(item) = l.strip_prefix("* ").or_else(|| l.strip_prefix("- ")) {
                format!("• {item}")
            } else {
                l.trim_start_matches('#').trim().to_string()
            }
        })
        .collect();
    let text = lines.join("\n");
    let text = text.trim();
    match text.char_indices().nth(MAX_NOTES) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn orders_versions_like_semver() {
        assert!(is_newer(&v("0.1.0"), &v("0.1.1")));
        assert!(is_newer(&v("0.9.0"), &v("0.10.0")));
        assert!(is_newer(&v("0.2.0-beta.1"), &v("0.2.0")));
        assert!(is_newer(&v("0.2.0-beta.1"), &v("0.2.0-beta.2")));
        assert!(!is_newer(&v("0.2.0"), &v("0.2.0")));
        assert!(!is_newer(&v("0.3.0"), &v("0.2.0")));
        assert!(!is_newer(&v("0.2.0"), &v("0.2.0-rc.1")));
    }

    #[test]
    fn reads_a_release() {
        let json = r#"{"tag_name":"v0.2.0","html_url":"https://github.com/o/r/releases/tag/v0.2.0","draft":false,"prerelease":false}"#;
        let r = parse(json).unwrap().unwrap();
        assert_eq!(r.version, v("0.2.0"));
        assert!(r.url.ends_with("v0.2.0"));
    }

    #[test]
    fn notes_lose_markdown_markers_and_are_cut() {
        let body = "## What's Changed\r\n* Add a thing by @a in #1\r\n- Fix another\r\n\r\n**Full Changelog**";
        assert_eq!(
            plain_notes(body),
            "What's Changed\n• Add a thing by @a in #1\n• Fix another\n\nFull Changelog"
        );
        let long = "x".repeat(MAX_NOTES + 50);
        assert_eq!(plain_notes(&long).chars().count(), MAX_NOTES + 1);
        assert_eq!(plain_notes(""), "");
    }

    #[test]
    fn a_release_carries_its_notes() {
        let json = r#"{"tag_name":"v0.2.0","html_url":"https://github.com/o/r","body":"* One"}"#;
        assert_eq!(parse(json).unwrap().unwrap().notes, "• One");
    }

    #[test]
    fn ignores_drafts_and_prereleases() {
        let pre = r#"{"tag_name":"v0.2.0-beta.1","html_url":"https://github.com/o/r","prerelease":true}"#;
        let draft = r#"{"tag_name":"v0.2.0","html_url":"https://github.com/o/r","draft":true}"#;
        assert_eq!(parse(pre).unwrap(), None);
        assert_eq!(parse(draft).unwrap(), None);
    }

    #[test]
    fn refuses_a_page_outside_github() {
        let json = r#"{"tag_name":"v0.2.0","html_url":"file:///c:/windows/system32/calc.exe"}"#;
        assert!(parse(json).is_err());
    }

    #[test]
    fn rejects_bad_tags_and_bodies() {
        assert!(parse(r#"{"tag_name":"latest","html_url":"https://github.com/o/r"}"#).is_err());
        assert!(parse("not json").is_err());
        assert!(parse("{}").is_err());
    }

    #[test]
    fn checks_at_most_once_a_day() {
        assert!(due(None, 1_000));
        assert!(!due(Some(1_000), 1_000 + INTERVAL_SECS - 1));
        assert!(due(Some(1_000), 1_000 + INTERVAL_SECS));
        assert!(due(Some(5_000), 1_000));
    }

    fn serve_once(status: &str, body: &str) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/releases/latest", listener.local_addr().unwrap());
        let reply = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            stream.write_all(reply.as_bytes()).unwrap();
        });
        url
    }

    #[test]
    fn fetches_over_http_and_treats_404_as_no_release() {
        let body = r#"{"tag_name":"v9.9.9","html_url":"https://github.com/o/r/releases/tag/v9.9.9"}"#;
        std::env::set_var(ENDPOINT_ENV, serve_once("200 OK", body));
        assert_eq!(fetch().unwrap().unwrap().version, v("9.9.9"));
        std::env::set_var(ENDPOINT_ENV, serve_once("404 Not Found", "{}"));
        assert_eq!(fetch().unwrap(), None);
        std::env::set_var(ENDPOINT_ENV, serve_once("500 Internal Server Error", "{}"));
        assert!(fetch().is_err());
        std::env::remove_var(ENDPOINT_ENV);
    }

    #[test]
    #[ignore = "needs internet"]
    fn reaches_github_over_tls() {
        assert!(fetch().is_ok());
    }

    #[test]
    fn a_found_release_shows_until_dismissed_or_installed() {
        let r = Release {
            version: v("0.2.0"),
            url: "https://github.com/x".into(),
            notes: String::new(),
        };
        let now = v("0.1.0");
        assert!(worth_showing(&r, &now, None));
        assert!(worth_showing(&r, &now, Some("0.1.9")));
        assert!(!worth_showing(&r, &now, Some("0.2.0")));
        assert!(!worth_showing(&r, &v("0.2.0"), None), "already installed");
        let kept: Release = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert_eq!(kept, r);
    }
}
