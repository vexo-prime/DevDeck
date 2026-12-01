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

    pub fn resume_command(self, id: &str) -> Option<String> {
        let safe = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');

        safe.then(|| match self {
            Agent::Claude => format!("claude --resume {id}"),
            Agent::Codex => format!("codex resume {id}"),
            Agent::OpenCode => format!("opencode --session {id}"),
        })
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
    fn resume_command_rejects_ids_that_could_inject_shell_syntax() {
        assert_eq!(Agent::Claude.resume_command("ab-1_2").as_deref(), Some("claude --resume ab-1_2"));
        assert_eq!(Agent::Codex.resume_command("a & calc"), None);
        assert_eq!(Agent::OpenCode.resume_command(""), None);
    }
}
