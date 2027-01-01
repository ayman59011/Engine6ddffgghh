//! Asks GitHub once a day whether there is a newer version. Nothing is downloaded or installed,
//! and nothing about the user or their projects is sent.
use crate::current;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The newest release of the app. By number, so that the repository's name may change.
const ASK: &str = "https://api.github.com/repositories/1331334664/releases/latest";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct News {
    pub version: String,
    /// What changed: in Arabic, then `---`, then in English.
    notes: String,
    /// Where it is downloaded from.
    pub page: String,
}

impl News {
    /// What changed, a few lines at most.
    pub fn notes(&self, english: bool) -> String {
        let (arabic, other) = self.notes.split_once("\n---\n").unwrap_or((&self.notes, &self.notes));
        let lines = if english { other } else { arabic }.lines().map(str::trim).filter(|l| !l.is_empty());
        let short = |l: &str| l.trim_start_matches(['-', '*', '#', ' ']).chars().take(160).collect::<String>();
        lines.take(6).map(short).collect::<Vec<_>>().join("\n")
    }
}

/// What was learned the last time.
#[derive(Serialize, Deserialize)]
struct Seen {
    /// Seconds since 1970.
    at: u64,
    news: Option<News>,
}

fn numbers(version: &str) -> Option<Vec<u32>> {
    version.trim_start_matches('v').split('.').map(|n| n.parse().ok()).collect()
}

/// Whether version `a` comes after `b`. What is not a version never does.
fn newer(a: &str, b: &str) -> bool {
    matches!((numbers(a), numbers(b)), (Some(a), Some(b)) if a > b)
}

/// The newest version, if it is newer than this app. Quiet about everything that goes wrong.
pub fn look() -> Option<News> {
    let url = std::env::var("MOTION_STUDIO_NEWS").ok().filter(|_| cfg!(debug_assertions));
    look_in(&current::home().join("news.json"), url.as_deref().unwrap_or(ASK), env!("CARGO_PKG_VERSION"))
}

fn look_in(file: &Path, url: &str, now: &str) -> Option<News> {
    let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let seen: Option<Seen> = std::fs::read(file).ok().and_then(|d| serde_json::from_slice(&d).ok());
    // A clock that was set back does not stop it from asking.
    let fresh = seen.filter(|s| (s.at..s.at + 24 * 3600).contains(&time));
    let news = match fresh {
        Some(seen) => seen.news,
        None => {
            let news = ask(url)?;
            let seen = Seen { at: time, news: Some(news) };
            if let (Some(dir), Ok(data)) = (file.parent(), serde_json::to_vec(&seen)) {
                let _ = std::fs::create_dir_all(dir);
                let _ = std::fs::write(file, data);
            }
            seen.news
        }
    };
    news.filter(|n| newer(&n.version, now) && n.page.starts_with("https://github.com/"))
}

fn ask(url: &str) -> Option<News> {
    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
        #[serde(default)]
        body: Option<String>,
        html_url: String,
    }
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
    let data = runtime.block_on(async {
        let client = reqwest::Client::builder().timeout(Duration::from_secs(20)).user_agent("Motion-Studio").build();
        let mut reply = client.ok()?.get(url).send().await.ok()?.error_for_status().ok()?;
        let mut data = Vec::new();
        while let Some(piece) = reply.chunk().await.ok()? {
            data.extend_from_slice(&piece);
            if data.len() > 1_000_000 {
                return None;
            }
        }
        Some(data)
    })?;
    let release: Release = serde_json::from_slice(&data).ok()?;
    let version = release.tag_name.trim_start_matches('v').to_string();
    let notes = release.body.unwrap_or_default().replace("\r\n", "\n");
    Some(News { version, notes, page: release.html_url })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn server(status: u16, body: String) -> (String, Arc<AtomicUsize>) {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}/latest", server.server_addr().to_ip().unwrap());
        let count = Arc::new(AtomicUsize::new(0));
        let c = count.clone();
        std::thread::spawn(move || {
            for request in server.incoming_requests() {
                c.fetch_add(1, Ordering::SeqCst);
                let _ = request.respond(tiny_http::Response::from_string(body.clone()).with_status_code(status));
            }
        });
        (url, count)
    }

    fn release(tag: &str, page: &str) -> String {
        serde_json::json!({ "tag_name": tag, "body": "- جديد\r\n\r\n---\r\n- New", "html_url": page }).to_string()
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(newer("0.10.0", "0.9.0") && newer("v1.0.0", "0.9.9") && newer("0.2.1", "0.2.0"));
        assert!(!newer("0.9.0", "0.10.0") && !newer("0.2.0", "0.2.0") && !newer("next", "0.2.0") && !newer("", "0"));
    }

    #[test]
    fn only_a_newer_version_is_told_and_github_is_asked_once_a_day() {
        let dir = std::env::temp_dir().join(format!("studio-news-{}", std::process::id()));
        let good = "https://github.com/a/b/releases/tag/v0.10.0";
        let (url, asked) = server(200, release("v0.10.0", good));
        let file = dir.join("a.json");
        let news = look_in(&file, &url, "0.9.0").unwrap();
        assert_eq!((news.version.as_str(), news.page.as_str()), ("0.10.0", good));
        assert_eq!((news.notes(false).as_str(), news.notes(true).as_str()), ("جديد", "New"));
        assert_eq!(look_in(&file, &url, "0.9.0"), Some(news));
        // After the update itself, without asking again.
        assert_eq!(look_in(&file, &url, "0.10.0"), None);
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        // The next day.
        let mut seen: Seen = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        seen.at -= 25 * 3600;
        std::fs::write(&file, serde_json::to_vec(&seen).unwrap()).unwrap();
        look_in(&file, &url, "0.9.0").unwrap();
        assert_eq!(asked.load(Ordering::SeqCst), 2);

        let quiet = |name: &str, status, body: String| look_in(&dir.join(name), &server(status, body).0, "0.9.0");
        assert_eq!(quiet("older", 200, release("v0.8.0", good)), None);
        assert_eq!(quiet("elsewhere", 200, release("v0.10.0", "https://example.com/")), None);
        assert_eq!(quiet("broken", 200, "{\"tag_name\": 5".into()), None);
        assert_eq!(quiet("none", 404, "{}".into()), None);
        assert_eq!(look_in(&dir.join("offline"), "http://127.0.0.1:9/", "0.9.0"), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_present_version_has_its_notes() {
        let all = include_str!("../../../CHANGES.md").replace("\r\n", "\n");
        let own = all.split("\n## ").find(|s| s.lines().next() == Some(env!("CARGO_PKG_VERSION")));
        let (_, notes) = own.expect("add this version to CHANGES.md").split_once('\n').unwrap();
        let news = News { version: String::new(), notes: notes.into(), page: String::new() };
        assert!(!news.notes(true).is_empty() && news.notes(true) != news.notes(false));
    }
}
