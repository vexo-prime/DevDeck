use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde_json::Value;

use crate::model::{Agent, Event, EventKind, Session, Status, clip};
use crate::source::{STALE_AFTER, describe_input, excerpt};

const EVENTS: usize = 8;

pub fn scan(database: &Path, since: u64, now: u64) -> rusqlite::Result<Vec<Session>> {
    let connection = Connection::open_with_flags(
        database,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(Duration::from_millis(400))?;

    let mut statement = connection.prepare(
        "select id, coalesce(title, ''), coalesce(directory, ''), coalesce(model, ''),
                time_created, time_updated, time_busy, time_idle, idle_outcome
         from session_v2
         where parent_id is null and time_archived is null and time_updated >= ?1
         order by time_updated desc
         limit 30",
    )?;

    let rows = statement
        .query_map(params![since as i64], |row| {
            Ok(Row {
                id: row.get(0)?,
                title: row.get(1)?,
                directory: row.get(2)?,
                model: row.get(3)?,
                created: row.get::<_, i64>(4)? as u64,
                updated: row.get::<_, i64>(5)? as u64,
                busy: row.get::<_, Option<i64>>(6)?.map(|value| value as u64),
                idle: row.get::<_, Option<i64>>(7)?.map(|value| value as u64),
                outcome: row.get(8)?,
            })
        })?
        .filter_map(Result::ok)
        .collect::<Vec<_>>();

    let mut sessions = Vec::new();

    for mut row in rows {
        if row.title.trim().is_empty() {
            match first_prompt(&connection, &row.id)? {
                Some(prompt) => row.title = prompt,
                None => continue,
            }
        }

        sessions.push(session(&connection, row, now)?);
    }

    Ok(sessions)
}

fn first_prompt(connection: &Connection, id: &str) -> rusqlite::Result<Option<String>> {
    let text = connection
        .query_row(
            "select json_extract(data, '$.text') from session_message
             where session_id = ?1 and type = 'user'
             order by seq
             limit 1",
            params![id],
            |row| row.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten();

    Ok(text.filter(|text| !text.trim().is_empty()))
}

struct Row {
    id: String,
    title: String,
    directory: String,
    model: String,
    created: u64,
    updated: u64,
    busy: Option<u64>,
    idle: Option<u64>,
    outcome: Option<String>,
}

fn session(connection: &Connection, row: Row, now: u64) -> rusqlite::Result<Session> {
    let mut parts = connection.prepare_cached(
        "select type, data, time_created, coalesce(time_updated, time_created)
         from session_part
         where session_id = ?1 and type in ('tool', 'text')
         order by time_created desc
         limit 24",
    )?;

    let mut events = Vec::new();
    let mut question = None;
    let mut latest = row.updated;
    let mut found = parts.query(params![row.id])?;

    while let Some(part) = found.next()? {
        let kind: String = part.get(0)?;
        let data: String = part.get(1)?;
        let created = part.get::<_, i64>(2)? as u64;
        latest = latest.max(part.get::<_, i64>(3)? as u64);

        let Ok(data) = serde_json::from_str::<Value>(&data) else {
            continue;
        };

        if kind == "tool" {
            let name = data["name"].as_str().unwrap_or("tool");
            let state = &data["state"];

            if name == "question" && state["status"] == "running" {
                question = Some(question_text(&state["input"]));
            }

            let event_kind =
                if state["status"] == "error" { EventKind::Fail } else { EventKind::from_tool(name) };
            events.push(Event { kind: event_kind, text: describe_input(name, &state["input"]), at: created });
        } else if let Some(text) = data["text"].as_str().filter(|text| !text.trim().is_empty()) {
            events.push(Event { kind: EventKind::Reply, text: excerpt(text, 160), at: created });
        }
    }

    events.truncate(EVENTS);

    let working = row.busy.is_some_and(|busy| row.idle.is_none_or(|idle| busy > idle));
    let fresh = now.saturating_sub(latest) < STALE_AFTER;

    let (status, summary) = if working && question.is_some() {
        (Status::Waiting, "Waiting for your answer".to_string())
    } else if working && fresh {
        let summary = events.first().map_or_else(|| "Working".to_string(), |event| event.text.clone());
        (Status::Running, summary)
    } else if working {
        (Status::Done, "No recent activity".to_string())
    } else {
        match row.outcome.as_deref() {
            Some("failed") => (Status::Failed, "The last run ended with an error".to_string()),
            Some("interrupted") => (Status::Done, "Interrupted".to_string()),
            _ => (Status::Done, "Finished".to_string()),
        }
    };

    Ok(Session {
        id: row.id,
        agent: Agent::OpenCode,
        title: clip(&row.title, 120),
        model: model_name(&row.model),
        directory: PathBuf::from(row.directory),
        status,
        summary,
        request: (status == Status::Waiting).then_some(question).flatten(),
        updated: latest,
        started: row.busy.filter(|_| working).unwrap_or(row.created),
        events,
    })
}

fn model_name(raw: &str) -> String {
    serde_json::from_str::<Value>(raw)
        .ok()
        .and_then(|value| value["id"].as_str().map(str::to_string))
        .unwrap_or_else(|| raw.to_string())
}

fn question_text(input: &Value) -> String {
    input["questions"][0]["question"]
        .as_str()
        .map_or_else(|| "The agent asked a question".to_string(), |text| clip(text, 280))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 10_000_000;

    fn database() -> (tempfile::TempDir, PathBuf) {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("opencode.db");
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "create table session_v2 (id text, parent_id text, title text, directory text, model text,
                    time_created integer, time_updated integer, time_busy integer, time_idle integer,
                    idle_outcome text, time_archived integer);
                 create table session_message (session_id text, type text, seq integer, data text);
                 create table session_part (session_id text, type text, data text,
                    time_created integer, time_updated integer);
                 insert into session_v2 values
                    ('run', null, 'Running', 'C:/code/app', '{\"id\":\"model-a\"}', 1, 9999000, 9000000, 8000000, null, null),
                    ('ask', null, 'Asking', 'C:/code/app', '', 1, 9998000, 9000000, null, null, null),
                    ('bad', null, 'Broken', 'C:/code/app', '', 1, 9997000, 100, 200, 'failed', null),
                    ('child', 'run', 'Child', 'C:/code/app', '', 1, 9999000, 1, 2, null, null);
                 insert into session_part values
                    ('run', 'tool', '{\"name\":\"shell\",\"state\":{\"status\":\"running\",\"input\":{\"command\":\"cargo test\"}}}', 9999000, 9999000),
                    ('ask', 'tool', '{\"name\":\"question\",\"state\":{\"status\":\"running\",\"input\":{\"questions\":[{\"question\":\"Which database?\"}]}}}', 9998000, 9998000);",
            )
            .unwrap();
        (directory, path)
    }

    #[test]
    fn derives_status_from_session_rows_and_running_tools() {
        let (_guard, path) = database();
        let sessions = scan(&path, 0, NOW).unwrap();
        let find = |id: &str| sessions.iter().find(|session| session.id == id).unwrap();

        assert_eq!(sessions.len(), 3);
        assert_eq!(find("run").status, Status::Running);
        assert_eq!(find("run").summary, "cargo test");
        assert_eq!(find("run").model, "model-a");
        assert_eq!(find("ask").status, Status::Waiting);
        assert_eq!(find("ask").request.as_deref(), Some("Which database?"));
        assert_eq!(find("bad").status, Status::Failed);
    }

    #[test]
    fn untitled_sessions_use_the_first_prompt_and_empty_ones_are_hidden() {
        let (_guard, path) = database();
        Connection::open(&path)
            .unwrap()
            .execute_batch(
                "insert into session_v2 values
                    ('named', null, '', 'C:/code/app', '', 1, 9999000, null, null, null, null),
                    ('empty', null, '', 'C:/code/app', '', 1, 9999000, null, null, 'failed', null);
                 insert into session_message values ('named', 'user', 1, '{\"text\":\"Add dark mode\"}');",
            )
            .unwrap();
        let sessions = scan(&path, 0, NOW).unwrap();

        assert!(sessions.iter().any(|session| session.title == "Add dark mode"));
        assert!(sessions.iter().all(|session| session.id != "empty"));
    }

    #[test]
    fn a_silent_busy_session_is_not_reported_as_working() {
        let (_guard, path) = database();
        let sessions = scan(&path, 0, NOW + STALE_AFTER * 2).unwrap();
        let run = sessions.iter().find(|session| session.id == "run").unwrap();

        assert_eq!(run.status, Status::Done);
        assert_eq!(run.summary, "No recent activity");
    }
}
