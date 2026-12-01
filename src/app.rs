use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use iced::animation::{Animation, Easing};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{self, column, container, rule, stack};
use iced::window::{self, Direction, UserAttention};
use iced::{Element, Fill, Subscription, Task, Theme, clipboard, time};

use crate::config::{self, Memory, ServiceSpec};
use crate::limits::{self, Credentials, Outcome};
use crate::model::{self, Limit, Repo, Session, Status, now_ms};
use crate::services::{self, State, Supervisor};
use crate::source::{Locations, Scanner, Snapshot, demo};
use crate::{launch, platform, theme, ui};

pub const SEARCH: widget::Id = widget::Id::new("search");
pub const LIST: widget::Id = widget::Id::new("tasks");

const REOPEN_AFTER: Duration = Duration::from_secs(3);
const LIMITS_EVERY: Duration = Duration::from_secs(300);

const POLL: Duration = Duration::from_millis(2500);
const URGENT_FOR: u64 = 24 * 60 * 60 * 1000;
const FINISHED_SHOWN: usize = 12;
const NOTICE_FOR: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Tasks,
    Services,
}

impl View {
    pub const ALL: [View; 2] = [View::Tasks, View::Services];

    pub fn label(self) -> &'static str {
        match self {
            View::Tasks => "Tasks",
            View::Services => "Services",
        }
    }

    pub fn from_name(name: &str) -> Option<View> {
        View::ALL.into_iter().find(|view| view.label().eq_ignore_ascii_case(name))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Attention,
    Working,
    Finished,
}

impl Group {
    pub const ALL: [Group; 3] = [Group::Attention, Group::Working, Group::Finished];

    pub fn hint(self) -> &'static str {
        match self {
            Group::Attention => "an agent asked something or hit an error",
            Group::Working => "agents busy right now",
            Group::Finished => "done or idle, last 48 hours",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Group::Attention => "Needs you",
            Group::Working => "Working",
            Group::Finished => "Recent",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Report {
    pub snapshot: Snapshot,
    pub specs: Result<Vec<ServiceSpec>, String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Show(View),
    Select(String),
    Dismiss,
    Search(String),
    SearchSubmit,
    Hide(String),
    ShowHidden,
    LiveLimits(bool),
    Limits(Option<Vec<Outcome>>),
    OpenFolder(PathBuf),
    OpenTerminal(PathBuf),
    CopyBrief(String),
    OpenChat(String),
    OpenInApp(String),
    AddService(ServiceSpec),
    OpenPort(u16),
    ToggleService(usize),
    StartAll,
    StopAll,
    EditServices,
    Shine(bool),
    Key(keyboard::Event),
    Frame,
    Poll,
    Scanned(Option<Box<Report>>),
    Probed(u64, Option<BTreeSet<u16>>),
    Drag,
    Minimize,
    Maximize,
    Exit,
    Resize(Direction),
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub demo: bool,
    pub view: Option<View>,
    pub select: Option<usize>,
}

pub struct DevDeck {
    pub view: View,
    pub demo: bool,
    pub loaded: bool,
    pub selected: Option<String>,
    pub shown: Option<Session>,
    pub query: String,
    pub snapshot: Snapshot,
    pub supervisor: Supervisor,
    pub config_error: Option<String>,
    pub notice: Option<(String, Instant)>,
    pub maximized: bool,
    pub now: Instant,
    pub clock: u64,
    pub intro: Animation<bool>,
    pub panel: Animation<bool>,
    pub swap: Animation<bool>,
    pub shine: Animation<bool>,
    pub switches: Vec<Animation<bool>>,
    pub memory: Memory,
    pub claude_app: bool,
    pub online: Vec<Outcome>,
    limits_due: Instant,
    limits_cancelled: Option<Arc<AtomicBool>>,
    home: PathBuf,
    scanner: Arc<Mutex<Scanner>>,
    scanning: bool,
    probing: bool,
    opened: Option<(String, Instant)>,
    pending_specs: Option<Vec<ServiceSpec>>,
    attention: HashSet<String>,
    open_at_start: Option<usize>,
    started: Instant,
    theme: Theme,
}

fn smooth(state: bool, duration: u64) -> Animation<bool> {
    Animation::new(state).duration(Duration::from_millis(duration)).easing(Easing::EaseOutQuint)
}

impl DevDeck {
    pub fn new(options: Options, home: PathBuf, locations: Locations) -> Self {
        let now = Instant::now();
        let memory = if options.demo { Memory::default() } else { Memory::load(&home.join("state.json")) };

        let mut deck = Self {
            view: options.view.unwrap_or(View::Tasks),
            demo: options.demo,
            loaded: false,
            selected: None,
            shown: None,
            query: String::new(),
            snapshot: Snapshot::default(),
            supervisor: Supervisor::default(),
            config_error: None,
            notice: None,
            maximized: false,
            now,
            clock: now_ms(),
            intro: smooth(false, 900),
            panel: smooth(false, 420),
            swap: smooth(true, 360),
            shine: smooth(false, 760),
            switches: Vec::new(),
            memory,
            claude_app: !options.demo && launch::claude_app_installed(),
            online: Vec::new(),
            limits_due: now,
            limits_cancelled: None,
            home,
            scanner: Arc::new(Mutex::new(Scanner::new(locations))),
            scanning: false,
            probing: false,
            opened: None,
            pending_specs: None,
            attention: HashSet::new(),
            open_at_start: options.select,
            started: now,
            theme: theme::theme(),
        };

        if options.demo {
            deck.load_demo();
        }

        deck
    }

    pub fn boot(options: Options) -> (Self, Task<Message>) {
        let mut deck = Self::new(options, config::directory(), Locations::detect());
        let scan = deck.scan();

        (deck, scan)
    }

    fn load_demo(&mut self) {
        let specs = demo::services();
        self.supervisor.configure(specs);

        for (service, (state, uptime)) in self.supervisor.services.iter_mut().zip(demo::SERVICE_STATES) {
            service.state = state;
            service.started = self.clock.saturating_sub(uptime * 1000);
        }

        for (source, line) in demo::LOG {
            self.supervisor.log.push(source, line);
        }

        self.sync_switches();
        self.apply(demo::snapshot(self.clock));
    }

    pub fn theme(&self) -> Theme {
        self.theme.clone()
    }

    pub fn config_path(&self) -> PathBuf {
        self.home.join("config.toml")
    }

    fn scan(&mut self) -> Task<Message> {
        if self.demo || self.scanning {
            return Task::none();
        }

        self.scanning = true;
        let scanner = Arc::clone(&self.scanner);
        let config = self.config_path();

        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let snapshot = scanner.lock().unwrap_or_else(PoisonError::into_inner).scan(now_ms());
                    let specs = config::services(&config);

                    Box::new(Report { snapshot, specs })
                })
                .await
                .ok()
            },
            Message::Scanned,
        )
    }

    fn probe(&mut self) -> Task<Message> {
        if self.demo || self.probing {
            return Task::none();
        }

        self.probing = true;
        let generation = self.supervisor.generation();
        let ports = self.supervisor.ports();

        Task::perform(
            async move { tokio::task::spawn_blocking(move || services::open_ports(&ports)).await.ok() },
            move |open| Message::Probed(generation, open),
        )
    }

    fn configure(&mut self, specs: Vec<ServiceSpec>) {
        if specs.iter().eq(self.supervisor.services.iter().map(|service| &service.spec)) {
            self.pending_specs = None;
            return;
        }

        let would_stop = self
            .supervisor
            .services
            .iter()
            .any(|service| service.state.is_on() && !specs.contains(&service.spec));

        if would_stop && self.pending_specs.as_ref() != Some(&specs) {
            self.pending_specs = Some(specs);
            return;
        }

        self.pending_specs = None;
        self.supervisor.configure(specs);
        self.switches.clear();
    }

    fn fetch_limits(&mut self) -> Task<Message> {
        if self.demo
            || !self.memory.live_limits
            || self.limits_cancelled.is_some()
            || self.now < self.limits_due
        {
            return Task::none();
        }

        let cancelled = Arc::new(AtomicBool::new(false));
        self.limits_cancelled = Some(Arc::clone(&cancelled));
        self.limits_due = self.now + LIMITS_EVERY;

        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    limits::fetch(&Credentials::detect(), now_ms(), &cancelled)
                })
                .await
                .ok()
            },
            Message::Limits,
        )
    }

    fn accept_limits(&mut self, outcomes: Vec<Outcome>) {
        self.online = outcomes
            .into_iter()
            .map(|outcome| {
                match (&outcome.result, self.online.iter().find(|old| old.agent == outcome.agent)) {
                    (Err(error), Some(old)) if error.starts_with("asked too often") && old.result.is_ok() => {
                        old.clone()
                    }
                    _ => outcome,
                }
            })
            .collect();
    }

    pub fn limits(&self) -> Vec<&Limit> {
        let live: Vec<&Limit> = self
            .online
            .iter()
            .filter_map(|outcome| outcome.result.as_ref().ok())
            .flatten()
            .filter(|limit| limit.resets_at == 0 || limit.resets_at > self.clock)
            .collect();
        let local =
            self.snapshot.limits.iter().filter(|limit| !live.iter().any(|other| other.agent == limit.agent));

        live.iter().copied().chain(local).collect()
    }

    pub fn limit_problems(&self) -> Vec<String> {
        self.online
            .iter()
            .filter_map(|outcome| {
                outcome.result.as_ref().err().map(|error| format!("{}: {error}", outcome.agent.name()))
            })
            .collect()
    }

    pub fn is_fetching_limits(&self) -> bool {
        self.memory.live_limits && self.limits_cancelled.is_some()
    }

    pub fn hidden(&self) -> usize {
        self.snapshot.sessions.iter().filter(|session| self.is_hidden(session)).count()
    }

    fn save_memory(&mut self) {
        if !self.demo
            && let Err(error) = self.memory.save(&self.home.join("state.json"))
        {
            self.notify(format!("Could not save: {error}"));
        }
    }

    fn receive(&mut self, report: Report) -> bool {
        match report.specs {
            Ok(specs) => {
                self.config_error = None;
                self.configure(specs);
            }
            Err(error) => self.config_error = Some(error),
        }

        self.sync_switches();
        self.apply(report.snapshot)
    }

    fn apply(&mut self, snapshot: Snapshot) -> bool {
        let first = !self.loaded;
        self.snapshot = snapshot;

        let attention: HashSet<String> = self
            .snapshot
            .sessions
            .iter()
            .filter(|session| !self.is_hidden(session) && self.group(session) == Group::Attention)
            .map(Session::key)
            .collect();
        let arrived = !first && attention.difference(&self.attention).next().is_some();
        self.attention = attention;

        if let Some(key) = &self.selected
            && let Some(session) = self.snapshot.sessions.iter().find(|session| session.key() == *key)
        {
            self.shown = Some(session.clone());
        }

        if first {
            self.loaded = true;
            self.intro.go_mut(true, self.now);

            if let Some(position) = self.open_at_start.take()
                && let Some((_, session)) = self.visible().into_iter().nth(position)
            {
                let key = session.key();
                self.select(key);
            }
        }

        arrived
    }

    fn sync_switches(&mut self) {
        let states: Vec<bool> =
            self.supervisor.services.iter().map(|service| service.state.is_on()).collect();

        if self.switches.len() != states.len() {
            self.switches = states.iter().map(|on| smooth(*on, 280)).collect();
            return;
        }

        for (switch, on) in self.switches.iter_mut().zip(states) {
            if switch.value() != on {
                switch.go_mut(on, self.now);
            }
        }
    }

    pub fn group(&self, session: &Session) -> Group {
        match session.status {
            Status::Running => Group::Working,
            Status::Waiting | Status::Failed if self.clock.saturating_sub(session.updated) < URGENT_FOR => {
                Group::Attention
            }
            _ => Group::Finished,
        }
    }

    pub fn is_hidden(&self, session: &Session) -> bool {
        self.memory.is_hidden(&session.key(), session.updated)
    }

    pub fn matches(&self, session: &Session) -> bool {
        let query = self.query.trim().to_lowercase();

        query.is_empty()
            || [&session.title, &session.project(), session.agent.name()]
                .iter()
                .any(|field| field.to_lowercase().contains(&query))
    }

    pub fn visible(&self) -> Vec<(Group, &Session)> {
        let searching = !self.query.trim().is_empty();

        Group::ALL
            .into_iter()
            .flat_map(|group| {
                let limit = if group == Group::Finished && !searching { FINISHED_SHOWN } else { usize::MAX };

                self.snapshot
                    .sessions
                    .iter()
                    .filter(move |session| !self.is_hidden(session))
                    .filter(move |session| self.group(session) == group && self.matches(session))
                    .take(limit)
                    .map(move |session| (group, session))
            })
            .collect()
    }

    pub fn total(&self, group: Group) -> usize {
        self.snapshot
            .sessions
            .iter()
            .filter(|session| !self.is_hidden(session) && self.group(session) == group)
            .count()
    }

    pub fn repo(&self, session: &Session) -> Option<&Repo> {
        self.snapshot.repos.get(&session.directory)
    }

    fn find(&self, key: &str) -> Option<&Session> {
        self.snapshot.sessions.iter().find(|session| session.key() == key)
    }

    fn select(&mut self, key: String) {
        let Some(session) = self.find(&key).cloned() else {
            return;
        };

        if self.selected.as_deref() != Some(key.as_str()) {
            self.swap = smooth(false, 360).go(true, self.now);
        }

        self.selected = Some(key);
        self.shown = Some(session);
        self.panel.go_mut(true, self.now);
    }

    fn step(&mut self, direction: isize) -> Task<Message> {
        let keys: Vec<String> = self.visible().iter().map(|(_, session)| session.key()).collect();
        let current = self.selected.as_ref().and_then(|selected| keys.iter().position(|key| key == selected));
        let last = keys.len().saturating_sub(1);
        let next = current.map_or(0, |position| position.saturating_add_signed(direction).min(last));

        let Some(key) = keys.into_iter().nth(next) else {
            return Task::none();
        };

        self.select(key);

        let offset = if last == 0 { 0.0 } else { next as f32 / last as f32 };
        widget::operation::snap_to(LIST, widget::operation::RelativeOffset { x: 0.0, y: offset })
    }

    fn enter_target(&self) -> Option<String> {
        let selected = self.selected.as_ref().filter(|_| self.view == View::Tasks)?;

        self.visible().iter().any(|(_, session)| session.key() == *selected).then(|| selected.clone())
    }

    fn just_opened(&mut self, key: &str) -> bool {
        let recent = self
            .opened
            .as_ref()
            .is_some_and(|(last, at)| last == key && self.now.duration_since(*at) < REOPEN_AFTER);

        if !recent {
            self.opened = Some((key.to_string(), self.now));
        }

        recent
    }

    fn hide(&mut self, key: String) {
        if let Some(updated) = self.find(&key).map(|session| session.updated) {
            self.attention.remove(&key);
            self.memory.hide(key.clone(), updated);

            if self.selected.as_ref() == Some(&key) {
                self.dismiss();
            }

            self.notify("Hidden until it has new activity");
            self.save_memory();
        }
    }

    fn desktop_link(&self, key: &str) -> Option<String> {
        self.find(key).filter(|_| self.claude_app).and_then(Session::desktop_link)
    }

    fn open_in_app(&mut self, key: &str) {
        if self.demo {
            self.notify("Demo sessions have no real chat");
        } else if let Some(link) = self.desktop_link(key)
            && !self.just_opened(key)
        {
            match launch::open_link(&link) {
                Ok(()) => self.notify("Opening the chat in the Claude app…"),
                Err(error) => {
                    self.notify(format!("Could not open the Claude app: {error}. Use In terminal."))
                }
            }
        }
    }

    fn open_chat(&mut self, key: &str) -> Task<Message> {
        if self.demo {
            self.notify("Demo sessions have no real chat");
            return Task::none();
        }

        let Some(session) = self.find(key).cloned() else {
            return Task::none();
        };

        if self.just_opened(key) {
            return Task::none();
        }

        let Some(arguments) = session.agent.resume_arguments(&session.id) else {
            self.notify("This session id cannot be opened safely");
            return Task::none();
        };
        let opened = launch::find_program(session.agent)
            .ok_or_else(|| format!("{} command not found", session.agent.name()))
            .and_then(|program| {
                launch::chat(&program, &arguments, &session.directory).map_err(|error| error.to_string())
            });

        match opened {
            Ok(()) => {
                self.notify(format!("Opening the chat in {}…", session.agent.name()));
                Task::none()
            }
            Err(error) => {
                self.notify(format!("{error} — resume command copied"));
                session.agent.resume_command(&session.id).map_or_else(Task::none, clipboard::write)
            }
        }
    }

    pub fn suggestions(&self) -> Vec<&ServiceSpec> {
        self.snapshot
            .suggestions
            .iter()
            .filter(|suggestion| {
                !self.supervisor.services.iter().any(|service| service.spec.directory == suggestion.directory)
            })
            .collect()
    }

    fn dismiss(&mut self) {
        self.selected = None;
        self.panel.go_mut(false, self.now);
    }

    fn notify(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), self.now));
    }

    fn report(&mut self, result: std::io::Result<()>) {
        if let Err(error) = result {
            self.notify(format!("Could not open: {error}"));
        }
    }

    fn animating(&self) -> bool {
        let now = self.now;

        self.intro.is_animating(now)
            || self.panel.is_animating(now)
            || self.swap.is_animating(now)
            || self.shine.is_animating(now)
            || self.switches.iter().any(|switch| switch.is_animating(now))
    }

    fn breathing(&self) -> bool {
        !self.loaded
            || self.snapshot.sessions.iter().any(|session| self.group(session) != Group::Finished)
            || self.supervisor.services.iter().any(|service| service.state == State::Starting)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subscriptions = vec![
            time::every(POLL).map(|_| Message::Poll),
            keyboard::listen().map(Message::Key),
            window::close_requests().map(|_| Message::Exit),
        ];

        if self.animating() {
            subscriptions.push(window::frames().map(|_| Message::Frame));
        } else if self.breathing() {
            subscriptions.push(time::every(Duration::from_millis(110)).map(|_| Message::Frame));
        }

        Subscription::batch(subscriptions)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        self.now = Instant::now();
        self.clock = now_ms();

        match message {
            Message::Show(view) => {
                if self.view != view {
                    self.view = view;
                    self.swap = smooth(false, 360).go(true, self.now);
                    self.dismiss();
                }
            }
            Message::Select(key) => self.select(key),
            Message::Dismiss => self.dismiss(),
            Message::Search(query) => self.query = query,
            Message::SearchSubmit => {
                if let Some(key) = self.visible().first().map(|(_, session)| session.key()) {
                    self.select(key);
                }
            }
            Message::Hide(key) => self.hide(key),
            Message::ShowHidden => {
                self.memory.show_all();
                self.save_memory();
            }
            Message::LiveLimits(enabled) => {
                if self.demo {
                    self.notify("Demo limits are sample values");
                } else {
                    self.memory.live_limits = enabled;
                    if !enabled && let Some(cancelled) = &self.limits_cancelled {
                        cancelled.store(true, Ordering::Release);
                    }
                    self.online.clear();
                    self.limits_due = self.now;
                    self.save_memory();

                    if enabled {
                        self.notify("Asking Claude and Codex for your limits…");
                        return self.fetch_limits();
                    }
                }
            }
            Message::Limits(outcomes) => {
                let cancelled = self.limits_cancelled.take().is_some_and(|flag| flag.load(Ordering::Acquire));
                if cancelled {
                    return self.fetch_limits();
                }

                if let Some(outcomes) = outcomes.filter(|_| self.memory.live_limits) {
                    self.accept_limits(outcomes);
                }
            }
            Message::OpenFolder(path) => {
                if self.demo {
                    self.notify("Demo data has no real folders");
                } else {
                    self.report(platform::open_folder(&path));
                }
            }
            Message::OpenTerminal(path) => {
                if self.demo {
                    self.notify("Demo data has no real folders");
                } else {
                    self.report(launch::open_terminal(&path));
                }
            }
            Message::OpenChat(key) => return self.open_chat(&key),
            Message::OpenInApp(key) => self.open_in_app(&key),
            Message::CopyBrief(key) => {
                if let Some(session) = self.find(&key) {
                    let text = model::brief(session, self.repo(session));
                    self.notify("Task brief copied — paste it into any agent");
                    return clipboard::write(text);
                }
            }
            Message::AddService(spec) => {
                if self.demo {
                    self.notify("Run without --demo to add real services");
                } else {
                    match config::append(&self.config_path(), spec) {
                        Ok(specs) => {
                            self.config_error = None;
                            self.configure(specs);
                            self.sync_switches();
                            self.notify("Added — flip its switch to start it");
                        }
                        Err(error) => self.notify(format!("Could not add: {error}")),
                    }
                }
            }
            Message::OpenPort(port) => {
                if self.demo {
                    self.notify("Demo services have no real pages");
                } else {
                    self.report(platform::open_port(port));
                }
            }
            Message::ToggleService(index) => {
                if self.demo {
                    self.notify("Run without --demo to control real services");
                } else {
                    self.supervisor.toggle(index);
                    self.sync_switches();
                }
            }
            Message::StartAll | Message::StopAll if self.demo => {
                self.notify("Run without --demo to control real services");
            }
            Message::StartAll => {
                for index in 0..self.supervisor.services.len() {
                    self.supervisor.start(index);
                }

                self.sync_switches();
            }
            Message::StopAll => {
                for index in 0..self.supervisor.services.len() {
                    self.supervisor.stop(index);
                }

                self.sync_switches();
            }
            Message::EditServices => {
                if self.demo {
                    self.notify("Run without --demo to edit your services");
                } else {
                    let path = self.config_path();
                    let result = config::ensure_template(&path).and_then(|()| platform::edit_file(&path));
                    self.report(result);
                }
            }
            Message::Shine(hovered) => {
                self.shine = if hovered { smooth(false, 760).go(true, self.now) } else { smooth(false, 760) };
            }
            Message::Key(keyboard::Event::KeyPressed { key, physical_key, modifiers, repeat, .. }) => {
                match key {
                    Key::Character(_) if modifiers.command() && is_search_key(&key, physical_key) => {
                        self.view = View::Tasks;
                        return widget::operation::focus(SEARCH);
                    }
                    Key::Named(Named::Delete) if !repeat && self.view == View::Tasks => {
                        if let Some(key) = self.enter_target() {
                            self.hide(key);
                        }
                    }
                    Key::Named(Named::Escape) if self.selected.is_some() => self.dismiss(),
                    Key::Named(Named::ArrowDown) if self.view == View::Tasks => return self.step(1),
                    Key::Named(Named::ArrowUp) if self.view == View::Tasks => return self.step(-1),
                    Key::Named(Named::Enter) if !repeat && modifiers.is_empty() => {
                        if let Some(key) = self.enter_target() {
                            return self.open_chat(&key);
                        }
                    }
                    _ => {}
                }
            }
            Message::Key(_) | Message::Frame => {}
            Message::Poll => {
                if self.notice.as_ref().is_some_and(|(_, at)| self.now.duration_since(*at) > NOTICE_FOR) {
                    self.notice = None;
                }

                if !self.demo {
                    self.supervisor.refresh();
                    self.sync_switches();
                }

                return Task::batch([self.scan(), self.probe(), self.fetch_limits()]);
            }
            Message::Probed(generation, open) => {
                self.probing = false;

                if let Some(open) = open {
                    self.supervisor.observe(generation, open);
                    self.sync_switches();
                }
            }
            Message::Scanned(report) => {
                self.scanning = false;

                let Some(report) = report else {
                    self.notify("Reading sessions failed, retrying");
                    return Task::none();
                };

                if self.receive(*report) {
                    return window::latest().and_then(|id| {
                        window::request_user_attention(id, Some(UserAttention::Informational))
                    });
                }
            }
            Message::Drag => return window::latest().and_then(window::drag),
            Message::Minimize => return window::latest().and_then(|id| window::minimize(id, true)),
            Message::Maximize => {
                self.maximized = !self.maximized;
                return window::latest().and_then(window::toggle_maximize);
            }
            Message::Exit => {
                self.supervisor.shutdown();
                return iced::exit();
            }
            Message::Resize(direction) => {
                return window::latest().and_then(move |id| window::drag_resize(id, direction));
            }
        }

        Task::none()
    }

    pub fn pulse(&self) -> f32 {
        let seconds = self.now.duration_since(self.started).as_secs_f32();
        0.5 + 0.5 * (seconds * 3.2).sin()
    }

    pub fn reveal(&self, order: usize) -> f32 {
        let progress = self.intro.interpolate(0.0, 1.0, self.now);
        let start = order.min(10) as f32 * 0.06;
        ((progress * 1.6 - start) / 0.6).clamp(0.0, 1.0)
    }

    pub fn view(&self) -> Element<'_, Message> {
        let page = match self.view {
            View::Tasks => ui::tasks::view(self),
            View::Services => ui::services::view(self),
        };

        let body = iced::widget::row![
            container(page).width(Fill).height(Fill).style(theme::glow),
            ui::detail::view(self),
        ]
        .height(Fill);

        let window = container(column![
            ui::titlebar::view(self),
            rule::horizontal(1).style(theme::divider),
            body,
            rule::horizontal(1).style(theme::divider),
            ui::footer::view(self),
        ])
        .width(Fill)
        .height(Fill)
        .clip(true)
        .style(theme::frame(!self.maximized));

        if self.maximized { window.into() } else { stack![window, ui::edges()].into() }
    }
}

fn is_search_key(key: &Key, physical: keyboard::key::Physical) -> bool {
    matches!(key.to_latin(physical), Some('f' | 'F' | 'k' | 'K'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deck() -> DevDeck {
        let nowhere = Locations { claude: "none".into(), codex: "none".into(), opencode: "none".into() };

        DevDeck::new(Options { demo: true, ..Options::default() }, "none".into(), nowhere)
    }

    fn key(deck: &DevDeck, status: Status) -> String {
        deck.snapshot.sessions.iter().find(|session| session.status == status).unwrap().key()
    }

    #[test]
    fn sessions_are_grouped_by_what_they_need() {
        let deck = deck();

        assert_eq!(deck.total(Group::Attention), 2);
        assert_eq!(deck.total(Group::Working), 2);
        assert_eq!(deck.total(Group::Finished), 2);
        assert_eq!(deck.visible()[0].0, Group::Attention);
    }

    #[test]
    fn hiding_removes_a_task_everywhere_until_it_changes() {
        let mut deck = deck();
        let failed = key(&deck, Status::Failed);
        let shown = deck.visible().len();
        let _ = deck.update(Message::Select(failed.clone()));

        let _ = deck.update(Message::Hide(failed.clone()));
        assert_eq!(deck.visible().len(), shown - 1);
        assert_eq!(deck.total(Group::Attention), 1);
        assert_eq!(deck.total(Group::Finished), 2);
        assert_eq!(deck.selected, None);
        assert_eq!(deck.hidden(), 1);

        let mut snapshot = deck.snapshot.clone();
        snapshot.sessions.iter_mut().find(|s| s.key() == failed).unwrap().updated += 1;
        assert!(deck.apply(snapshot));
        assert_eq!(deck.visible().len(), shown);
    }

    #[test]
    fn hidden_tasks_can_be_brought_back() {
        let mut deck = deck();
        let failed = key(&deck, Status::Failed);
        let _ = deck.update(Message::Hide(failed));

        let _ = deck.update(Message::ShowHidden);

        assert_eq!(deck.hidden(), 0);
    }

    #[test]
    fn the_search_shortcut_works_in_any_keyboard_layout() {
        use keyboard::key::{Code, Physical};

        assert!(is_search_key(&Key::Character("f".into()), Physical::Code(Code::KeyF)));
        assert!(is_search_key(&Key::Character("а".into()), Physical::Code(Code::KeyF)));
        assert!(is_search_key(&Key::Character("л".into()), Physical::Code(Code::KeyK)));
        assert!(!is_search_key(&Key::Character("ы".into()), Physical::Code(Code::KeyS)));
    }

    #[test]
    fn live_limits_replace_local_ones_and_survive_throttling() {
        let mut deck = deck();
        let live = Limit { agent: model::Agent::Codex, label: "5h".into(), used: 0.9, resets_at: 0 };

        deck.accept_limits(vec![Outcome { agent: model::Agent::Codex, result: Ok(vec![live.clone()]) }]);
        assert_eq!(deck.limits(), [&live]);

        let throttled = Err("asked too often, will retry".to_string());
        deck.accept_limits(vec![Outcome { agent: model::Agent::Codex, result: throttled }]);
        assert_eq!(deck.limits(), [&live]);

        deck.accept_limits(vec![Outcome { agent: model::Agent::Codex, result: Err("no connection".into()) }]);
        assert_eq!(deck.limits().len(), 2);
        assert_eq!(deck.limit_problems(), ["Codex: no connection"]);
    }

    #[test]
    fn old_failures_do_not_stay_urgent() {
        let mut deck = deck();
        let mut snapshot = deck.snapshot.clone();
        snapshot.sessions.iter_mut().for_each(|s| s.updated = s.updated.saturating_sub(URGENT_FOR * 2));
        deck.apply(snapshot);

        assert_eq!(deck.total(Group::Attention), 0);
    }

    #[test]
    fn selecting_opens_the_panel_and_keeps_it_for_the_closing_animation() {
        let mut deck = deck();
        let waiting = key(&deck, Status::Waiting);

        let _ = deck.update(Message::Select(waiting.clone()));
        assert!(deck.panel.value());
        let _ = deck.update(Message::Dismiss);

        assert_eq!(deck.selected, None);
        assert_eq!(deck.shown.as_ref().map(Session::key), Some(waiting));
    }

    #[test]
    fn unknown_selections_are_ignored() {
        let mut deck = deck();

        let _ = deck.update(Message::Select("missing".into()));
        let _ = deck.update(Message::ToggleService(99));

        assert_eq!(deck.selected, None);
    }

    #[test]
    fn search_matches_title_project_and_agent() {
        let mut deck = deck();
        let _ = deck.update(Message::Search("BILLING".into()));

        assert!(!deck.visible().is_empty());
        assert!(deck.visible().iter().all(|(_, session)| session.project() == "billing-api"));
    }

    #[test]
    fn demo_mode_never_starts_processes() {
        let mut deck = deck();
        let before: Vec<State> = deck.supervisor.services.iter().map(|s| s.state).collect();

        let _ = deck.update(Message::StartAll);
        let _ = deck.update(Message::ToggleService(0));

        let after: Vec<State> = deck.supervisor.services.iter().map(|s| s.state).collect();
        assert_eq!(before, after);
        assert!(deck.notice.is_some());
    }

    #[test]
    fn a_running_service_survives_a_config_that_vanishes_once() {
        let mut deck = deck();
        let before = deck.supervisor.services.len();

        deck.configure(Vec::new());
        assert_eq!(deck.supervisor.services.len(), before);

        deck.configure(Vec::new());
        assert!(deck.supervisor.services.is_empty());
    }

    #[test]
    fn arrow_keys_walk_the_list_and_stop_at_the_ends() {
        let mut deck = deck();
        let keys: Vec<String> = deck.visible().iter().map(|(_, session)| session.key()).collect();

        let _ = deck.step(1);
        assert_eq!(deck.selected.as_ref(), keys.first());
        let _ = deck.step(1);
        assert_eq!(deck.selected.as_ref(), keys.get(1));
        let _ = deck.step(-5);
        assert_eq!(deck.selected.as_ref(), keys.first());
        let _ = deck.step(100);
        assert_eq!(deck.selected.as_ref(), keys.last());
    }

    #[test]
    fn enter_only_targets_a_selection_that_is_on_screen() {
        let mut deck = deck();
        let waiting = key(&deck, Status::Waiting);
        let _ = deck.update(Message::Select(waiting.clone()));
        assert_eq!(deck.enter_target(), Some(waiting.clone()));

        let _ = deck.update(Message::Search("docs".into()));
        assert_eq!(deck.enter_target(), None);

        let _ = deck.update(Message::SearchSubmit);
        assert_ne!(deck.selected, Some(waiting));
        assert!(deck.enter_target().is_some());

        let _ = deck.update(Message::Show(View::Services));
        assert_eq!(deck.enter_target(), None);
    }

    #[test]
    fn a_second_open_right_away_is_ignored() {
        let mut deck = deck();

        assert!(!deck.just_opened("a"));
        assert!(deck.just_opened("a"));
        assert!(!deck.just_opened("b"));
        deck.now += REOPEN_AFTER;
        assert!(!deck.just_opened("b"));
    }

    #[test]
    fn demo_mode_never_opens_chats_or_adds_services() {
        let mut deck = deck();
        let waiting = key(&deck, Status::Waiting);
        let suggestion = deck.suggestions()[0].clone();
        let before = deck.supervisor.services.len();

        let _ = deck.update(Message::OpenChat(waiting));
        assert_eq!(
            deck.notice.as_ref().map(|(text, _)| text.as_str()),
            Some("Demo sessions have no real chat")
        );
        let _ = deck.update(Message::AddService(suggestion));
        assert_eq!(deck.supervisor.services.len(), before);
    }

    #[test]
    fn views_open_by_name() {
        assert_eq!(View::from_name("services"), Some(View::Services));
        assert_eq!(View::from_name("nowhere"), None);
    }
}
