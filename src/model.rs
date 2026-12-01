use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Agent {
    Claude,
    Codex,
    OpenCode,
}

impl Agent {
    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "Claude Code",
            Agent::Codex => "Codex",
            Agent::OpenCode => "OpenCode",
        }
    }

    pub fn resume_arguments(self, id: &str) -> Option<[String; 2]> {
        let safe = !id.starts_with('-')
            && !id.is_empty()
            && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        let flag = match self {
            Agent::Claude => "--resume",
            Agent::Codex => "resume",
            Agent::OpenCode => "--session",
        };

        safe.then(|| [flag.to_string(), id.to_string()])
    }

    pub fn resume_command(self, id: &str) -> Option<String> {
        let program = match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
            Agent::OpenCode => "opencode",
        };

        self.resume_arguments(id).map(|arguments| format!("{program} {}", arguments.join(" ")))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Waiting,
    Failed,
    Running,
    Done,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Waiting => "Needs your answer",
            Status::Failed => "Failed",
            Status::Running => "Working",
            Status::Done => "Finished",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    Read,
    Edit,
    Command,
    Tool,
    Ask,
    Fail,
    Reply,
    You,
}

impl EventKind {
    pub fn label(self) -> &'static str {
        match self {
            EventKind::Read => "Explored",
            EventKind::Edit => "Edited",
            EventKind::Command => "Ran",
            EventKind::Tool => "Used",
            EventKind::Ask => "Asked you",
            EventKind::Fail => "Failed",
            EventKind::Reply => "Replied",
            EventKind::You => "You",
        }
    }

    pub fn from_tool(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "read" | "grep" | "glob" | "ls" | "websearch" | "webfetch" | "toolsearch" => EventKind::Read,
            "edit" | "write" | "patch" | "apply_patch" | "multiedit" | "notebookedit" => EventKind::Edit,
            "bash" | "shell" | "powershell" | "exec_command" | "shell_command" => EventKind::Command,
            "question" | "askuserquestion" | "exitplanmode" => EventKind::Ask,
            _ => EventKind::Tool,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub kind: EventKind,
    pub text: String,
    pub at: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub id: String,
    pub agent: Agent,
    pub title: String,
    pub model: String,
    pub directory: PathBuf,
    pub status: Status,
    pub summary: String,
    pub request: Option<String>,
    pub updated: u64,
    pub started: u64,
    pub events: Vec<Event>,
}

impl Session {
    pub fn key(&self) -> String {
        format!("{}:{}", self.agent.name(), self.id)
    }

    pub fn preview(&self) -> String {
        let latest = || self.events.iter().find(|event| event.kind == EventKind::Reply);

        match self.status {
            Status::Waiting => self.request.clone().unwrap_or_else(|| self.summary.clone()),
            Status::Failed => self.summary.clone(),
            Status::Running => format!("Now: {}", self.summary),
            Status::Done => latest().map_or_else(|| self.summary.clone(), |event| event.text.clone()),
        }
    }

    pub fn desktop_link(&self) -> Option<String> {
        let uuid = self.id.len() == 36
            && self.id.char_indices().all(|(index, c)| match index {
                8 | 13 | 18 | 23 => c == '-',
                _ => c.is_ascii_hexdigit(),
            });

        (self.agent == Agent::Claude && uuid).then(|| format!("claude://resume?session={}", self.id))
    }

    pub fn project(&self) -> String {
        self.directory
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.directory.display().to_string())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FileChange {
    pub path: String,
    pub added: u32,
    pub removed: u32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Repo {
    pub branch: String,
    pub files: Vec<FileChange>,
    pub truncated: bool,
}

impl Repo {
    pub fn additions(&self) -> u32 {
        self.files.iter().map(|file| file.added).sum()
    }

    pub fn deletions(&self) -> u32 {
        self.files.iter().map(|file| file.removed).sum()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Limit {
    pub agent: Agent,
    pub label: String,
    pub used: f32,
    pub resets_at: u64,
}

pub fn brief(session: &Session, repo: Option<&Repo>) -> String {
    let mut lines = vec![
        format!("# Continue this task: {}", session.title),
        String::new(),
        format!("- Agent so far: {}", session.agent.name()),
        format!("- Folder: {}", session.directory.display()),
    ];

    if let Some(repo) = repo {
        lines.push(format!("- Branch: {}", repo.branch));
    }

    lines.push(format!("- State: {} ({})", session.status.label(), session.summary));

    if let Some(request) = &session.request {
        lines.push(format!("- Open question: {request}"));
    }

    if !session.events.is_empty() {
        lines.extend([String::new(), "## Recent steps, oldest first".into()]);
        lines.extend(
            session.events.iter().rev().map(|event| format!("- {}: {}", event.kind.label(), event.text)),
        );
    }

    if let Some(repo) = repo.filter(|repo| !repo.files.is_empty()) {
        lines.extend([String::new(), "## Uncommitted changes in the repository".into()]);
        lines.extend(
            repo.files
                .iter()
                .take(40)
                .map(|file| format!("- {} (+{} -{})", file.path, file.added, file.removed)),
        );
    }

    lines.push(String::new());
    lines.join("\n")
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_millis() as u64)
}

pub fn ago(then: u64, now: u64) -> String {
    let seconds = now.saturating_sub(then) / 1000;

    match seconds {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86400 => format!("{} h ago", seconds / 3600),
        _ => format!("{} d ago", seconds / 86400),
    }
}

pub fn clip(text: &str, limit: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");

    if line.chars().count() <= limit {
        line
    } else {
        let mut short: String = line.chars().take(limit.saturating_sub(1)).collect();
        short.push('…');
        short
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_collapses_whitespace_and_respects_unicode() {
        assert_eq!(clip("  one\n\ttwo  ", 20), "one two");
        assert_eq!(clip("привет мир", 6), "приве…");
    }

    #[test]
    fn ago_uses_the_largest_sensible_unit() {
        assert_eq!(ago(0, 30_000), "just now");
        assert_eq!(ago(0, 5 * 60_000), "5 min ago");
        assert_eq!(ago(0, 3 * 3_600_000), "3 h ago");
        assert_eq!(ago(10, 0), "just now");
    }

    #[test]
    fn the_brief_carries_the_question_steps_and_changes() {
        let session = Session {
            id: "a".into(),
            agent: Agent::Claude,
            title: "Fix checkout".into(),
            model: String::new(),
            directory: "C:/code/shop".into(),
            status: Status::Waiting,
            summary: "Waiting for your answer".into(),
            request: Some("Which database?".into()),
            updated: 0,
            started: 0,
            events: vec![
                Event { kind: EventKind::Command, text: "newer".into(), at: 2 },
                Event { kind: EventKind::You, text: "older".into(), at: 1 },
            ],
        };
        let repo = Repo {
            branch: "fix".into(),
            files: vec![FileChange { path: "a.rs".into(), added: 2, removed: 1 }],
            truncated: false,
        };

        let text = brief(&session, Some(&repo));

        assert!(text.contains("Open question: Which database?"));
        assert!(text.contains("Branch: fix"));
        assert!(text.find("older").unwrap() < text.find("newer").unwrap());
        assert!(text.contains("a.rs (+2 -1)"));
    }

    #[test]
    fn only_claude_sessions_with_a_uuid_get_a_desktop_link() {
        let mut session = Session {
            id: "0b3f6c1a-9d2e-4f10-8a77-1c2d3e4f5a6b".into(),
            agent: Agent::Claude,
            title: String::new(),
            model: String::new(),
            directory: PathBuf::new(),
            status: Status::Done,
            summary: String::new(),
            request: None,
            updated: 0,
            started: 0,
            events: Vec::new(),
        };

        assert!(session.desktop_link().unwrap().ends_with(&session.id));
        session.agent = Agent::OpenCode;
        assert!(session.desktop_link().is_none());
        session.agent = Agent::Claude;
        session.id = "0b3f6c1a-9d2e-4f10-8a77-1c2d3e4f5a6b&q=x".into();
        assert!(session.desktop_link().is_none());
    }

    #[test]
    fn resume_command_rejects_ids_that_could_inject_shell_syntax() {
        assert_eq!(Agent::Claude.resume_command("ab-1_2").as_deref(), Some("claude --resume ab-1_2"));
        assert_eq!(Agent::Codex.resume_command("a & calc"), None);
        assert_eq!(Agent::OpenCode.resume_command(""), None);
        assert_eq!(Agent::Claude.resume_command("--dangerously-skip-permissions"), None);
    }
}
