use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::Value;

use crate::model::{Agent, Limit};
use crate::source::transcript;

const CLAUDE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
const CODEX_URL: &str = "https://chatgpt.com/backend-api/wham/usage";
const FILE_LIMIT: u64 = 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Credentials {
    pub claude: PathBuf,
    pub codex: PathBuf,
}

impl Credentials {
    pub fn detect() -> Self {
        let home = std::env::home_dir().unwrap_or_default();
        let from = |variable: &str, fallback: &str| {
            std::env::var_os(variable).map_or_else(|| home.join(fallback), PathBuf::from)
        };

        Self {
            claude: from("CLAUDE_CONFIG_DIR", ".claude").join(".credentials.json"),
            codex: from("CODEX_HOME", ".codex").join("auth.json"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub agent: Agent,
    pub result: Result<Vec<Limit>, String>,
}

struct Secret(String);

struct Request {
    url: &'static str,
    headers: Vec<(&'static str, Secret)>,
}

pub fn fetch(credentials: &Credentials, now: u64, cancelled: &AtomicBool) -> Vec<Outcome> {
    fetch_with(credentials, now, cancelled, send)
}

fn fetch_with(
    credentials: &Credentials,
    now: u64,
    cancelled: &AtomicBool,
    send: impl Fn(&Request) -> Result<Value, String>,
) -> Vec<Outcome> {
    let mut outcomes = Vec::new();
    let active = || !cancelled.load(Ordering::Acquire);

    if active()
        && let Some(file) = read(&credentials.claude)
        && file["claudeAiOauth"].is_object()
        && active()
    {
        let result = claude_request(&file, now)
            .and_then(|request| send(&request))
            .and_then(|body| claude_limits(&body));
        outcomes.push(Outcome { agent: Agent::Claude, result });
    }

    if active()
        && let Some(file) = read(&credentials.codex)
        && file["tokens"].is_object()
        && active()
    {
        let result =
            codex_request(&file).and_then(|request| send(&request)).and_then(|body| codex_limits(&body));
        outcomes.push(Outcome { agent: Agent::Codex, result });
    }

    outcomes
}

fn read(path: &Path) -> Option<Value> {
    let mut text = String::new();
    fs::File::open(path).ok()?.take(FILE_LIMIT).read_to_string(&mut text).ok()?;
    serde_json::from_str(&text).ok()
}

fn claude_request(file: &Value, now: u64) -> Result<Request, String> {
    let oauth = &file["claudeAiOauth"];
    let token = oauth["accessToken"].as_str().ok_or("not signed in")?;

    if oauth["expiresAt"].as_u64().is_some_and(|expires| expires <= now) {
        return Err("sign-in expired, open Claude Code once".into());
    }

    Ok(Request {
        url: CLAUDE_URL,
        headers: vec![
            ("Authorization", Secret(format!("Bearer {token}"))),
            ("anthropic-beta", Secret("oauth-2025-04-20".into())),
        ],
    })
}

fn codex_request(file: &Value) -> Result<Request, String> {
    let tokens = &file["tokens"];
    let token = tokens["access_token"].as_str().ok_or("not signed in")?;
    let mut headers = vec![("Authorization", Secret(format!("Bearer {token}")))];

    if let Some(account) = tokens["account_id"].as_str() {
        headers.push(("ChatGPT-Account-Id", Secret(account.to_string())));
    }

    Ok(Request { url: CODEX_URL, headers })
}

fn send(request: &Request) -> Result<Value, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(12)))
        .max_redirects(0)
        .https_only(true)
        .user_agent(concat!("DevDeck/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut builder = agent.get(request.url);

    for (name, value) in &request.headers {
        builder = builder.header(*name, &value.0);
    }

    let mut response = builder.call().map_err(|error| match error {
        ureq::Error::StatusCode(401) => "sign in again in the agent".to_string(),
        ureq::Error::StatusCode(403) => "the service refused this request (403)".to_string(),
        ureq::Error::StatusCode(429) => "asked too often, will retry".to_string(),
        ureq::Error::StatusCode(code) => format!("server answered {code}"),
        _ => "no connection".to_string(),
    })?;
    let body = response
        .body_mut()
        .with_config()
        .limit(FILE_LIMIT)
        .read_to_string()
        .map_err(|_| "unreadable answer")?;

    serde_json::from_str(&body).map_err(|_| "unreadable answer".to_string())
}

fn claude_limits(body: &Value) -> Result<Vec<Limit>, String> {
    let limits: Vec<Limit> = [("five_hour", "5h"), ("seven_day", "7d")]
        .into_iter()
        .filter_map(|(key, label)| {
            let window = &body[key];

            Some(Limit {
                agent: Agent::Claude,
                label: label.into(),
                used: window["utilization"].as_f64()? as f32 / 100.0,
                resets_at: transcript::timestamp(&window["resets_at"]).unwrap_or(0),
            })
        })
        .collect();

    if limits.is_empty() { Err("the answer format changed".into()) } else { Ok(limits) }
}

fn codex_limits(body: &Value) -> Result<Vec<Limit>, String> {
    let limits: Vec<Limit> = ["primary_window", "secondary_window"]
        .into_iter()
        .filter_map(|key| {
            let window = &body["rate_limit"][key];
            let seconds = window["limit_window_seconds"].as_u64()?;
            let label = if seconds < 86_400 {
                format!("{}h", seconds / 3600)
            } else {
                format!("{}d", seconds / 86_400)
            };

            Some(Limit {
                agent: Agent::Codex,
                label,
                used: window["used_percent"].as_f64()? as f32 / 100.0,
                resets_at: window["reset_at"].as_u64().unwrap_or(0).saturating_mul(1000),
            })
        })
        .collect();

    if limits.is_empty() { Err("the answer format changed".into()) } else { Ok(limits) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_both_answer_formats() {
        let claude = claude_limits(&json!({
            "five_hour": {"utilization": 41.0, "resets_at": "2026-12-01T10:00:00.000000+00:00"},
            "seven_day": {"utilization": 7.5, "resets_at": null},
            "seven_day_opus": null
        }))
        .unwrap();
        let codex = codex_limits(&json!({"rate_limit": {
            "primary_window": {"used_percent": 12, "limit_window_seconds": 18000, "reset_at": 100},
            "secondary_window": {"used_percent": 3, "limit_window_seconds": 604800, "reset_at": 200}
        }}))
        .unwrap();

        assert_eq!((claude[0].label.as_str(), claude[1].resets_at), ("5h", 0));
        assert!((claude[0].used - 0.41).abs() < 0.001);
        assert_eq!((codex[0].label.as_str(), codex[1].label.as_str()), ("5h", "7d"));
        assert_eq!(codex[0].resets_at, 100_000);
        assert!(claude_limits(&json!({})).is_err());
    }

    #[test]
    fn tokens_only_ever_go_to_the_two_fixed_https_hosts() {
        let claude =
            claude_request(&json!({"claudeAiOauth": {"accessToken": "a", "expiresAt": 10}}), 5).unwrap();
        let codex = codex_request(&json!({"tokens": {"access_token": "b", "account_id": "c"}})).unwrap();

        assert!(claude.url.starts_with("https://api.anthropic.com/"));
        assert!(codex.url.starts_with("https://chatgpt.com/"));
        assert_eq!(codex.headers.len(), 2);
    }

    #[test]
    fn an_expired_sign_in_is_never_sent_or_refreshed() {
        let file = json!({"claudeAiOauth": {"accessToken": "a", "refreshToken": "r", "expiresAt": 10}});

        assert!(claude_request(&file, 11).is_err());
    }

    #[test]
    fn opting_out_during_claude_skips_the_codex_request() {
        let directory = tempfile::tempdir().unwrap();
        let credentials = Credentials {
            claude: directory.path().join("claude.json"),
            codex: directory.path().join("codex.json"),
        };
        fs::write(&credentials.claude, r#"{"claudeAiOauth":{"accessToken":"sample"}}"#).unwrap();
        fs::write(&credentials.codex, r#"{"tokens":{"access_token":"sample"}}"#).unwrap();
        let cancelled = AtomicBool::new(false);

        let outcomes = fetch_with(&credentials, 0, &cancelled, |request| {
            assert_eq!(request.url, CLAUDE_URL);
            cancelled.store(true, Ordering::Release);
            Ok(json!({"five_hour": {"utilization": 20}}))
        });

        assert_eq!(outcomes.len(), 1);
    }
}
