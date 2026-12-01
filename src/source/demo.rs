use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::config::ServiceSpec;
use crate::model::{Agent, Event, EventKind, FileChange, Limit, Repo, Session, Status};
use crate::services::State;
use crate::source::Snapshot;

const MINUTE: u64 = 60_000;

struct Sample {
    id: &'static str,
    agent: Agent,
    project: &'static str,
    title: &'static str,
    status: Status,
    summary: &'static str,
    request: Option<&'static str>,
    age: u64,
    events: &'static [(EventKind, &'static str, u64)],
}

const SAMPLES: [Sample; 6] = [
    Sample {
        id: "demo-checkout",
        agent: Agent::Claude,
        project: "storefront",
        title: "Stop checkout from charging twice",
        status: Status::Waiting,
        summary: "Waiting for your answer",
        request: Some("Should idempotency keys expire after 24 hours or live as long as the order?"),
        age: 2,
        events: &[
            (EventKind::Ask, "Should idempotency keys expire after 24 hours?", 2),
            (EventKind::Command, "pnpm test checkout", 4),
            (EventKind::Edit, "src/lib/payments/charge.ts", 9),
            (EventKind::You, "Customers are charged twice on slow networks", 21),
        ],
    },
    Sample {
        id: "demo-limits",
        agent: Agent::Codex,
        project: "billing-api",
        title: "Rate-limit the orders API",
        status: Status::Failed,
        summary: "stream disconnected before completion",
        request: None,
        age: 6,
        events: &[
            (EventKind::Command, "cargo test orders::limits", 7),
            (EventKind::Edit, "src/orders/limits.rs", 22),
        ],
    },
    Sample {
        id: "demo-tokens",
        agent: Agent::OpenCode,
        project: "storefront",
        title: "Move settings page to the new design tokens",
        status: Status::Running,
        summary: "pnpm test:visual",
        request: None,
        age: 0,
        events: &[
            (EventKind::Command, "pnpm test:visual", 0),
            (EventKind::Edit, "src/routes/settings/Billing.svelte", 3),
            (EventKind::Read, "var\\(--color-", 12),
        ],
    },
    Sample {
        id: "demo-webhooks",
        agent: Agent::Claude,
        project: "billing-api",
        title: "Integration tests for webhook retries",
        status: Status::Running,
        summary: "cargo test webhooks",
        request: None,
        age: 1,
        events: &[
            (EventKind::Command, "cargo test webhooks", 1),
            (EventKind::Edit, "tests/support/mock_server.rs", 4),
        ],
    },
    Sample {
        id: "demo-hydration",
        agent: Agent::Codex,
        project: "storefront",
        title: "Fix hydration warning on product grid",
        status: Status::Done,
        summary: "Finished",
        request: None,
        age: 48,
        events: &[
            (EventKind::Reply, "Prices are now formatted on the server only", 48),
            (EventKind::Edit, "src/lib/ui/ProductGrid.svelte", 55),
        ],
    },
    Sample {
        id: "demo-docs",
        agent: Agent::OpenCode,
        project: "docs",
        title: "Generate API reference from OpenAPI",
        status: Status::Done,
        summary: "Finished",
        request: None,
        age: 130,
        events: &[(EventKind::Reply, "63 endpoints rendered, all links resolve", 130)],
    },
];

pub fn snapshot(now: u64) -> Snapshot {
    let sessions = SAMPLES
        .iter()
        .map(|sample| Session {
            id: sample.id.into(),
            agent: sample.agent,
            title: sample.title.into(),
            model: String::new(),
            directory: PathBuf::from("demo").join(sample.project),
            status: sample.status,
            summary: sample.summary.into(),
            request: sample.request.map(str::to_string),
            updated: now.saturating_sub(sample.age * MINUTE),
            started: now.saturating_sub((sample.age + 14) * MINUTE),
            events: sample
                .events
                .iter()
                .map(|(kind, text, age)| Event {
                    kind: *kind,
                    text: (*text).into(),
                    at: now.saturating_sub(age * MINUTE),
                })
                .collect(),
        })
        .collect();

    let repo = |name: &str, branch: &str, files: &[(&str, u32, u32)]| {
        (
            PathBuf::from("demo").join(name),
            Repo {
                branch: branch.into(),
                truncated: false,
                files: files
                    .iter()
                    .map(|(path, added, removed)| FileChange {
                        path: (*path).into(),
                        added: *added,
                        removed: *removed,
                    })
                    .collect(),
            },
        )
    };

    Snapshot {
        sessions,
        repos: BTreeMap::from([
            repo(
                "storefront",
                "fix/checkout",
                &[("src/lib/payments/charge.ts", 61, 9), ("prisma/schema.prisma", 7, 0)],
            ),
            repo("billing-api", "feat/rate-limit", &[("src/orders/limits.rs", 112, 4), ("Cargo.toml", 1, 0)]),
            repo("docs", "main", &[]),
        ]),
        limits: vec![
            Limit { agent: Agent::Codex, label: "5h".into(), used: 0.41, resets_at: now + 134 * MINUTE },
            Limit { agent: Agent::Codex, label: "7d".into(), used: 0.78, resets_at: now + 4000 * MINUTE },
        ],
        sources: vec![Agent::Claude, Agent::Codex, Agent::OpenCode],
        problems: Vec::new(),
        suggestions: vec![ServiceSpec {
            name: "admin".into(),
            command: "pnpm run dev".into(),
            directory: PathBuf::from("demo").join("admin"),
            port: None,
        }],
    }
}

pub const SERVICE_STATES: [(State, u64); 4] =
    [(State::Running, 7421), (State::Running, 5310), (State::Running, 18240), (State::Stopped, 0)];

pub const LOG: [(&str, &str); 6] = [
    ("web", "VITE ready in 412 ms · http://localhost:5173"),
    ("api", "listening on 0.0.0.0:8080"),
    ("web", "hmr update /src/routes/settings/Profile.svelte"),
    ("api", "warn: orders::limits bucket refill drifted by 31ms"),
    ("api", "error: POST /v1/orders returned 200, expected 429"),
    ("postgres", "checkpoint complete: wrote 42 buffers"),
];

pub fn services() -> Vec<ServiceSpec> {
    [
        ("web", "pnpm dev", 5173),
        ("api", "cargo watch -x run", 8080),
        ("postgres", "docker compose up db", 5432),
        ("docs", "pnpm astro dev", 4321),
    ]
    .into_iter()
    .map(|(name, command, port)| ServiceSpec {
        name: name.into(),
        command: command.into(),
        directory: PathBuf::from("demo"),
        port: Some(port),
    })
    .collect()
}
