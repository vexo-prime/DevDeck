use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::model::{Agent, Event, EventKind, Session, Status, clip};
use crate::source::{STALE_AFTER, describe_input, excerpt, transcript};

const EVENTS: usize = 8;

pub fn is_relevant(record: &Value) -> bool {
    matches!(record["type"].as_str(), Some("user" | "assistant"))
}

pub fn parse(path: &Path, head: &[Value], tail: &[Value], modified: u64) -> Option<Session> {
    let entrypoint = head.iter().chain(tail).find_map(|record| record["entrypoint"].as_str());

    if entrypoint.is_some_and(|entrypoint| entrypoint == "opencode" || entrypoint.starts_with("sdk")) {
        return None;
    }

    let id = path.file_stem()?.to_string_lossy().into_owned();
    let directory = head.iter().chain(tail).find_map(directory_of)?;
    let title = tail
        .iter()
        .rev()
        .chain(head.iter().rev())
        .find_map(|record| record["customTitle"].as_str().or_else(|| record["aiTitle"].as_str()))
        .map(str::to_string)
        .or_else(|| head.iter().find_map(prompt))
        .unwrap_or_else(|| "Untitled session".into());

    let mut events = Vec::new();
    let mut pending: Vec<(String, String, Value)> = Vec::new();
    let mut model = String::new();
    let mut started = None;
    let mut ending = Ending::Open;

    for record in tail {
        if record["isSidechain"] == true || record["isMeta"] == true || record["isCompactSummary"] == true {
            continue;
        }

        let at = transcript::timestamp(&record["timestamp"]).unwrap_or(modified);
        let message = &record["message"];

        match record["type"].as_str() {
            Some("user") => {
                let mut answered = false;

                if let Some(items) = message["content"].as_array() {
                    for item in items.iter().filter(|item| item["type"] == "tool_result") {
                        pending.retain(|(call, _, _)| item["tool_use_id"] != call.as_str());
                        answered = true;
                    }
                }

                if is_interruption(message) {
                    pending.clear();
                    ending = Ending::Interrupted;
                } else if let Some(text) = prompt(record) {
                    events.push(Event { kind: EventKind::You, text, at });
                    pending.clear();
                    started = Some(at);
                    ending = Ending::Open;
                } else if answered {
                    ending = Ending::Open;
                }
            }
            Some("assistant") => {
                if let Some(name) = message["model"].as_str().filter(|name| !name.starts_with('<')) {
                    model = name.to_string();
                }

                for item in message["content"].as_array().into_iter().flatten() {
                    match item["type"].as_str() {
                        Some("tool_use") => {
                            let name = item["name"].as_str().unwrap_or("tool");
                            pending.push((
                                item["id"].as_str().unwrap_or_default().to_string(),
                                name.to_string(),
                                item["input"].clone(),
                            ));
                            events.push(Event {
                                kind: EventKind::from_tool(name),
                                text: describe_input(name, &item["input"]),
                                at,
                            });
                        }
                        Some("text") => {
                            if let Some(text) = item["text"].as_str().filter(|text| !text.trim().is_empty()) {
                                events.push(Event { kind: EventKind::Reply, text: excerpt(text, 160), at });
                            }
                        }
                        _ => {}
                    }
                }

                ending = if record["isApiErrorMessage"] == true {
                    Ending::Failed
                } else if matches!(
                    message["stop_reason"].as_str(),
                    Some("end_turn" | "max_tokens" | "stop_sequence" | "refusal")
                ) {
                    Ending::Finished
                } else {
                    Ending::Open
                };
            }
            _ => {}
        }
    }

    let question = pending.iter().find(|(_, name, _)| EventKind::from_tool(name) == EventKind::Ask).map(
        |(_, name, input)| match input["questions"][0]["question"].as_str() {
            Some(text) => clip(text, 280),
            None if name.eq_ignore_ascii_case("exitplanmode") => "A plan is ready for your approval".into(),
            None => "The agent asked a question".into(),
        },
    );

    events.reverse();
    events.truncate(EVENTS);

    let fresh = crate::model::now_ms().saturating_sub(modified) < STALE_AFTER;
    let (status, summary) = match ending {
        _ if question.is_some() => (Status::Waiting, "Waiting for your answer".to_string()),
        Ending::Failed => (Status::Failed, "The last request returned an error".to_string()),
        Ending::Interrupted => (Status::Done, "Interrupted".to_string()),
        Ending::Finished => (Status::Done, "Finished".to_string()),
        Ending::Open if fresh => (
            Status::Running,
            events.first().map_or_else(|| "Working".to_string(), |event| event.text.clone()),
        ),
        Ending::Open => (Status::Done, "No recent activity".to_string()),
    };

    Some(Session {
        id,
        agent: Agent::Claude,
        title: clip(&title, 120),
        model,
        directory,
        status,
        summary,
        request: question,
        updated: modified,
        started: started.unwrap_or(modified),
        events,
    })
}

#[derive(Debug, Clone, Copy)]
enum Ending {
    Open,
    Finished,
    Failed,
    Interrupted,
}

fn directory_of(record: &Value) -> Option<PathBuf> {
    record["cwd"]
        .as_str()
        .or_else(|| record["attachment"]["snapshot"]["workingDirectory"].as_str())
        .map(PathBuf::from)
}

fn text_of(message: &Value) -> Option<&str> {
    match &message["content"] {
        Value::String(text) => Some(text),
        Value::Array(items) => items.iter().find_map(|item| item["text"].as_str()),
        _ => None,
    }
}

fn is_interruption(message: &Value) -> bool {
    text_of(message).is_some_and(|text| text.starts_with("[Request interrupted"))
}

fn prompt(record: &Value) -> Option<String> {
    if record["type"] != "user"
        || record["isMeta"] == true
        || record["isSidechain"] == true
        || record["isCompactSummary"] == true
    {
        return None;
    }

    let text = text_of(&record["message"])?.trim();

    (!text.is_empty() && !text.starts_with('<') && !text.starts_with("[Request")).then(|| clip(text, 160))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(records: &[Value]) -> Option<Session> {
        let mut all = vec![json!({"type": "attachment", "cwd": "C:/code/app", "entrypoint": "cli"})];
        all.extend_from_slice(records);
        parse(Path::new("abc.jsonl"), &all, &all, crate::model::now_ms())
    }

    fn user(text: &str) -> Value {
        json!({"type": "user", "message": {"role": "user", "content": text}})
    }

    fn call(name: &str, input: Value) -> Value {
        json!({"type": "assistant", "message": {"model": "m", "stop_reason": "tool_use",
            "content": [{"type": "tool_use", "id": "t1", "name": name, "input": input}]}})
    }

    fn result() -> Value {
        json!({"type": "user", "message": {"role": "user",
            "content": [{"type": "tool_result", "tool_use_id": "t1"}]}})
    }

    #[test]
    fn an_unanswered_question_needs_attention_until_answered() {
        let ask = call("AskUserQuestion", json!({"questions": [{"question": "Ship it?"}]}));

        let waiting = run(&[user("go"), ask.clone()]).unwrap();
        assert_eq!(waiting.status, Status::Waiting);
        assert_eq!(waiting.request.as_deref(), Some("Ship it?"));

        let answered = run(&[user("go"), ask, result()]).unwrap();
        assert_eq!(answered.status, Status::Running);
        assert!(answered.request.is_none());
    }

    #[test]
    fn end_of_turn_finishes_and_interrupts_are_reported() {
        let done = json!({"type": "assistant", "message": {"model": "m", "stop_reason": "end_turn",
            "content": [{"type": "text", "text": "All set"}]}});
        let session = run(&[user("fix the bug"), done]).unwrap();

        assert_eq!(session.status, Status::Done);
        assert_eq!(session.title, "fix the bug");
        assert_eq!(session.events[0].text, "All set");

        let stopped = run(&[user("go"), user("[Request interrupted by user]")]).unwrap();
        assert_eq!(stopped.summary, "Interrupted");
    }

    #[test]
    fn local_commands_and_compaction_do_not_reopen_a_finished_session() {
        let done = json!({"type": "assistant", "message": {"model": "m", "stop_reason": "end_turn",
            "content": [{"type": "text", "text": "All set"}]}});
        let command = user("<command-name>/model</command-name>");
        let compact = json!({"type": "user", "isCompactSummary": true,
            "message": {"role": "user", "content": "Summary of the conversation"}});
        let session = run(&[user("go"), done, command, compact]).unwrap();

        assert_eq!(session.status, Status::Done);
        assert_eq!(session.events[0].text, "All set");
    }

    #[test]
    fn sessions_owned_by_other_hosts_are_skipped() {
        let records = [json!({"entrypoint": "opencode", "cwd": "C:/code/app"})];

        assert!(parse(Path::new("abc.jsonl"), &records, &records, 0).is_none());
    }
}
