pub mod claude;
pub mod codex;
pub mod demo;
pub mod git;
pub mod opencode;
pub mod transcript;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::config::ServiceSpec;
use crate::model::{Agent, Limit, Repo, Session, clip};
use crate::suggest;

pub const STALE_AFTER: u64 = 10 * 60 * 1000;

const WINDOW: u64 = 48 * 60 * 60 * 1000;
const SESSIONS: usize = 24;
const FILES: usize = 200;
const REPO_REFRESH: u64 = 8_000;
const SUGGEST_REFRESH: u64 = 60_000;
const SUGGESTIONS: usize = 24;

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub sessions: Vec<Session>,
    pub repos: BTreeMap<PathBuf, Repo>,
    pub limits: Vec<Limit>,
    pub sources: Vec<Agent>,
    pub suggestions: Vec<ServiceSpec>,
    pub problems: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Locations {
    pub claude: PathBuf,
    pub codex: PathBuf,
    pub opencode: PathBuf,
}

impl Locations {
    pub fn detect() -> Self {
        let home = std::env::home_dir().unwrap_or_default();
        let from =
            |variable: &str, fallback: PathBuf| std::env::var_os(variable).map_or(fallback, PathBuf::from);

        Self {
            claude: from("CLAUDE_CONFIG_DIR", home.join(".claude")).join("projects"),
            codex: from("CODEX_HOME", home.join(".codex")).join("sessions"),
            opencode: from("XDG_DATA_HOME", home.join(".local").join("share"))
                .join("opencode")
                .join("opencode.db"),
        }
    }
}

type Parser = fn(&Path, &[Value], &[Value], u64) -> Option<Session>;

#[derive(Debug, Clone)]
struct Cached {
    stamp: transcript::Stamp,
    session: Option<Session>,
    limits: Option<Vec<Limit>>,
    read_at: u64,
}

#[derive(Debug)]
pub struct Scanner {
    locations: Locations,
    files: HashMap<PathBuf, Cached>,
    repos: HashMap<PathBuf, (u64, Option<Repo>)>,
    opencode: Vec<Session>,
    suggested: Option<(u64, Vec<ServiceSpec>)>,
}

impl Scanner {
    pub fn new(locations: Locations) -> Self {
        Self {
            locations,
            files: HashMap::new(),
            repos: HashMap::new(),
            opencode: Vec::new(),
            suggested: None,
        }
    }

    pub fn scan(&mut self, now: u64) -> Snapshot {
        let since = now.saturating_sub(WINDOW);
        let mut snapshot = Snapshot::default();
        let mut limits: Option<(u64, Vec<Limit>)> = None;

        if self.locations.opencode.is_file() {
            snapshot.sources.push(Agent::OpenCode);

            match opencode::scan(&self.locations.opencode, since, now) {
                Ok(sessions) => self.opencode = sessions,
                Err(error) => snapshot.problems.push(format!("OpenCode: {error}")),
            }

            snapshot.sessions.extend(self.opencode.iter().cloned());
        }

        let transcripts: [(Agent, PathBuf, Parser); 2] = [
            (Agent::Claude, self.locations.claude.clone(), claude::parse),
            (Agent::Codex, self.locations.codex.clone(), codex::parse),
        ];

        for (agent, root, parser) in transcripts {
            if !root.is_dir() {
                continue;
            }

            snapshot.sources.push(agent);

            let mut accepted = 0;

            for (path, stamp) in transcript::recent(&root, since, FILES) {
                if accepted == SESSIONS {
                    break;
                }

                let cached = self.read(agent, &path, stamp, parser, now);

                snapshot.sessions.extend(cached.session.clone());
                accepted += usize::from(cached.session.is_some());

                if let Some(found) = &cached.limits
                    && limits.as_ref().is_none_or(|(newest, _)| stamp.modified > *newest)
                {
                    limits = Some((stamp.modified, found.clone()));
                }
            }
        }

        snapshot.limits = limits.map(|(_, limits)| limits).unwrap_or_default();
        snapshot.limits.retain(|limit| limit.resets_at > now);
        snapshot.sessions.sort_by_key(|session| std::cmp::Reverse(session.updated));

        for session in &snapshot.sessions {
            if !snapshot.repos.contains_key(&session.directory)
                && let Some(repo) = self.repo(&session.directory, now)
            {
                snapshot.repos.insert(session.directory.clone(), repo);
            }
        }

        snapshot.suggestions = self.suggestions(&snapshot.sessions, now);
        snapshot
    }

    fn suggestions(&mut self, sessions: &[Session], now: u64) -> Vec<ServiceSpec> {
        if let Some((read_at, found)) = &self.suggested
            && now.saturating_sub(*read_at) < SUGGEST_REFRESH
        {
            return found.clone();
        }

        let mut directories: Vec<&Path> = Vec::new();

        for session in sessions {
            if !directories.contains(&session.directory.as_path()) {
                directories.push(&session.directory);
            }
        }

        let mut found: Vec<ServiceSpec> = Vec::new();

        for spec in directories.into_iter().flat_map(suggest::detect) {
            if found.len() < SUGGESTIONS && !found.iter().any(|other| other.directory == spec.directory) {
                found.push(spec);
            }
        }

        self.suggested = Some((now, found.clone()));
        found
    }

    fn read(
        &mut self,
        agent: Agent,
        path: &Path,
        stamp: transcript::Stamp,
        parser: Parser,
        now: u64,
    ) -> &Cached {
        let outdated = self.files.get(path).is_none_or(|cached| {
            let went_stale =
                cached.read_at < stamp.modified + STALE_AFTER && now >= stamp.modified + STALE_AFTER;

            cached.stamp != stamp || went_stale
        });

        if outdated {
            let head = transcript::head(path);
            let relevant = if agent == Agent::Codex { codex::is_relevant } else { claude::is_relevant };
            let tail = transcript::tail(path, stamp.length, relevant);
            let cached = Cached {
                stamp,
                session: parser(path, &head, &tail, stamp.modified),
                limits: (agent == Agent::Codex).then(|| codex::limits(&tail, now)).flatten(),
                read_at: now,
            };
            self.files.insert(path.to_path_buf(), cached);
        }

        &self.files[path]
    }

    fn repo(&mut self, directory: &Path, now: u64) -> Option<Repo> {
        let outdated =
            self.repos.get(directory).is_none_or(|(read_at, _)| now.saturating_sub(*read_at) >= REPO_REFRESH);

        if outdated {
            self.repos.insert(directory.to_path_buf(), (now, git::inspect(directory)));
        }

        self.repos.get(directory).and_then(|(_, repo)| repo.clone())
    }
}

pub fn excerpt(markdown: &str, limit: usize) -> String {
    clip(&markdown.replace("**", "").replace(['`', '#'], ""), limit)
}

pub fn describe_input(tool: &str, input: &Value) -> String {
    let detail =
        ["command", "cmd", "file_path", "filePath", "path", "pattern", "query", "url", "description"]
            .into_iter()
            .find_map(|key| match &input[key] {
                Value::String(text) => Some(text.clone()),
                Value::Array(items) => {
                    Some(items.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))
                }
                _ => None,
            })
            .or_else(|| input["questions"][0]["question"].as_str().map(str::to_string));

    match detail {
        Some(detail) if !detail.trim().is_empty() => clip(&detail, 160),
        _ => tool.to_string(),
    }
}
