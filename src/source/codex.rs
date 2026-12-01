use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::model::{Agent, Event, EventKind, Limit, Session, Status, clip};
use crate::source::{STALE_AFTER, describe_input, excerpt, transcript};

const EVENTS: usize = 8;

pub fn is_relevant(record: &Value) -> bool {
    matches!(
        record["payload"]["type"].as_str(),
        Some(
            "task_started"
                | "task_complete"
                | "turn_aborted"
                | "message"
                | "function_call"
                | "custom_tool_call"
        )
    )
}

pub fn parse(path: &Path, head: &[Value], tail: &[Value], modified: u64) -> Option<Session> {
    let meta = head.iter().find(|record| record["type"] == "session_meta")?;
    let payload = &meta["payload"];

    if payload["source"].is_object() {
        return None;
    }

    let id = payload["id"]
        .as_str()
        .map(str::to_string)
        .or_else(|| path.file_stem().map(|stem| stem.to_string_lossy().into_owned()))?;
    let directory = PathBuf::from(payload["cwd"].as_str()?);
    let title = head.iter().find_map(prompt).unwrap_or_else(|| "Untitled session".into());
    let model = tail
        .iter()
        .rev()
        .chain(head.iter().rev())
        .filter(|record| record["type"] == "turn_context")
        .find_map(|record| record["payload"]["model"].as_str())
        .unwrap_or_default()
        .to_string();

    let mut events = Vec::new();
    let mut started = None;
    let mut open = false;
    let mut failure = None;
    let mut interrupted = false;
    let mut lifecycle = false;
    let mut questions: Vec<(String, String)> = Vec::new();

    for record in tail {
        let at = transcript::timestamp(&record["timestamp"]).unwrap_or(modified);
        let payload = &record["payload"];

        match payload["type"].as_str() {
            Some("task_started") => {
                lifecycle = true;
                open = true;
                failure = None;
                interrupted = false;
                questions.clear();
                started = Some(at);
            }
            Some("task_complete") => {
                lifecycle = true;
                open = false;
                questions.clear();
                failure = payload["error"]["message"].as_str().map(|message| clip(message, 200));
            }
            Some("turn_aborted") => {
                lifecycle = true;
                open = false;
                interrupted = true;
                questions.clear();
            }
            Some("function_call" | "custom_tool_call") => {
                let name = payload["name"].as_str().unwrap_or("tool");
                let input = payload["arguments"]
                    .as_str()
                    .and_then(|text| serde_json::from_str(text).ok())
                    .unwrap_or_else(|| payload["input"].clone());

                if name == "request_user_input" {
                    let text = input["questions"][0]["question"].as_str().unwrap_or("Codex asked a question");
                    questions.push((payload["call_id"].as_str().unwrap_or_default().into(), clip(text, 280)));
                }

                events.push(Event {
                    kind: EventKind::from_tool(name),
                    text: describe_input(name, &input),
                    at,
                });
            }
            Some("function_call_output" | "custom_tool_call_output") => {
                questions.retain(|(call, _)| payload["call_id"] != call.as_str());
            }
            Some("message") => {
                if let Some(text) = prompt(record) {
                    events.push(Event { kind: EventKind::You, text, at });
                } else if payload["role"] == "assistant"
                    && let Some(text) = content_text(payload)
                {
                    events.push(Event { kind: EventKind::Reply, text: excerpt(text, 160), at });
                }
            }
            _ => {}
        }
    }

    open |= !lifecycle && !events.is_empty();
    events.reverse();
    events.truncate(EVENTS);

    let question = questions.pop().map(|(_, text)| text);
    let fresh = crate::model::now_ms().saturating_sub(modified) < STALE_AFTER;
    let (status, summary) = if open && question.is_some() {
        (Status::Waiting, "Waiting for your answer".to_string())
    } else if open && fresh {
        (Status::Running, events.first().map_or_else(|| "Working".to_string(), |event| event.text.clone()))
    } else if open {
        (Status::Done, "No recent activity".to_string())
    } else if let Some(failure) = failure {
        (Status::Failed, failure)
    } else if interrupted {
        (Status::Done, "Interrupted".to_string())
    } else {
        (Status::Done, "Finished".to_string())
    };

    Some(Session {
        id,
        agent: Agent::Codex,
        title,
        model,
        directory,
        status,
        summary,
        request: (status == Status::Waiting).then_some(question).flatten(),
        updated: modified,
        started: started.unwrap_or(modified),
        events,
    })
}

pub fn limits(tail: &[Value], now: u64) -> Option<Vec<Limit>> {
    let rate = tail.iter().rev().find(|record| {
        record["payload"]["type"] == "token_count" && record["payload"]["rate_limits"].is_object()
    })?;
    let rate = &rate["payload"]["rate_limits"];

    let limits = ["primary", "secondary"]
        .into_iter()
        .filter_map(|slot| {
            let window = &rate[slot];
            let used = window["used_percent"].as_f64()? as f32 / 100.0;
            let minutes = window["window_minutes"].as_u64()?;
            let resets_at = window["resets_at"].as_u64()?.saturating_mul(1000);
            let label = match minutes {
                0..1440 => format!("{}h", minutes / 60),
                _ => format!("{}d", minutes / 1440),
            };

            (resets_at > now).then_some(Limit { agent: Agent::Codex, label, used, resets_at })
        })
        .collect();

    Some(limits)
}

fn content_text(payload: &Value) -> Option<&str> {
    payload["content"]
        .as_array()?
        .iter()
        .find_map(|item| item["text"].as_str())
        .filter(|text| !text.trim().is_empty())
}

fn prompt(record: &Value) -> Option<String> {
    let payload = &record["payload"];

    if payload["type"] != "message" || payload["role"] != "user" {
        return None;
    }

    let text = payload["content"]
        .as_array()?
        .iter()
        .filter_map(|item| item["text"].as_str())
        .map(str::trim)
        .find(|text| !text.is_empty() && !text.starts_with('<') && !text.starts_with("# AGENTS.md"))?;

    Some(clip(text, 120))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event(kind: &str, extra: Value) -> Value {
        let mut payload = json!({"type": kind});

        if let (Some(target), Some(source)) = (payload.as_object_mut(), extra.as_object()) {
            target.extend(source.clone());
        }

        json!({"type": "event_msg", "payload": payload})
    }

    fn run(records: &[Value]) -> Session {
        let mut all = vec![
            json!({"type": "session_meta", "payload": {"id": "s1", "cwd": "C:/code/app", "source": "cli"}}),
            json!({"type": "response_item", "payload": {"type": "message", "role": "user",
                "content": [{"type": "input_text", "text": "<environment>"}, {"type": "input_text", "text": "Fix login"}]}}),
        ];
        all.extend_from_slice(records);
        parse(Path::new("s1.jsonl"), &all, &all, crate::model::now_ms()).unwrap()
    }

    #[test]
    fn follows_the_task_lifecycle() {
        let running = run(&[event("task_started", json!({}))]);
        assert_eq!(running.status, Status::Running);
        assert_eq!(running.title, "Fix login");

        let failed = run(&[
            event("task_started", json!({})),
            event("task_complete", json!({"error": {"message": "quota exceeded"}})),
        ]);
        assert_eq!(failed.status, Status::Failed);
        assert_eq!(failed.summary, "quota exceeded");

        let done = run(&[event("task_started", json!({})), event("task_complete", json!({"error": null}))]);
        assert_eq!(done.status, Status::Done);
    }

    #[test]
    fn activity_without_a_visible_task_start_counts_as_an_open_turn() {
        let call = json!({"type": "response_item", "payload": {"type": "function_call",
            "name": "shell", "arguments": "{\"command\":\"cargo build\"}", "call_id": "c1"}});

        assert_eq!(run(&[call]).status, Status::Running);
    }

    #[test]
    fn reports_only_limit_windows_that_have_not_reset() {
        let records = [event(
            "token_count",
            json!({"rate_limits": {
                "primary": {"used_percent": 40.0, "window_minutes": 300, "resets_at": 100},
                "secondary": {"used_percent": 12.5, "window_minutes": 10080, "resets_at": 900}
            }}),
        )];

        let limits = limits(&records, 500_000).unwrap();

        assert_eq!(limits.len(), 1);
        assert_eq!(limits[0].label, "7d");
        assert!((limits[0].used - 0.125).abs() < f32::EPSILON);
    }
}
