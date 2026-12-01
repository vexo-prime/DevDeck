use std::collections::{BTreeSet, VecDeque};
use std::io::Read;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use command_group::{CommandGroup, GroupChild};

use crate::config::ServiceSpec;
use crate::model::{clip, now_ms};
use crate::platform;

const LOG_LINES: usize = 300;
const LINE_LIMIT: usize = 8 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Stopped,
    Starting,
    Running,
    External,
    Crashed(Option<i32>),
}

impl State {
    pub fn is_on(self) -> bool {
        matches!(self, State::Starting | State::Running)
    }

    pub fn label(self) -> String {
        match self {
            State::Stopped => "Stopped".into(),
            State::Starting => "Starting".into(),
            State::Running => "Running".into(),
            State::External => "Port in use".into(),
            State::Crashed(Some(code)) => format!("Exited with {code}"),
            State::Crashed(None) => "Crashed".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone)]
pub struct LogLine {
    pub at: u64,
    pub source: String,
    pub level: Level,
    pub text: String,
}

#[derive(Debug, Clone, Default)]
pub struct Log(Arc<Mutex<VecDeque<LogLine>>>);

impl Log {
    pub fn push(&self, source: &str, text: &str) {
        let text = clip(&strip_ansi(text), 240);

        if text.is_empty() {
            return;
        }

        if let Ok(mut lines) = self.0.lock() {
            if lines.len() == LOG_LINES {
                lines.pop_front();
            }

            lines.push_back(LogLine { at: now_ms(), source: source.into(), level: level(&text), text });
        }
    }

    pub fn latest(&self, count: usize) -> Vec<LogLine> {
        self.0.lock().map_or_else(
            |_| Vec::new(),
            |lines| lines.iter().skip(lines.len().saturating_sub(count)).cloned().collect(),
        )
    }
}

#[derive(Debug)]
pub struct Service {
    pub spec: ServiceSpec,
    pub state: State,
    pub started: u64,
    process: Option<GroupChild>,
}

#[derive(Debug, Default)]
pub struct Supervisor {
    pub services: Vec<Service>,
    pub log: Log,
    generation: u64,
    open: BTreeSet<u16>,
}

impl Supervisor {
    pub fn configure(&mut self, specs: Vec<ServiceSpec>) {
        let mut previous = std::mem::take(&mut self.services);

        self.services = specs
            .into_iter()
            .map(|spec| match previous.iter().position(|service| service.spec == spec) {
                Some(index) => previous.swap_remove(index),
                None => Service { spec, state: State::Stopped, started: 0, process: None },
            })
            .collect();

        previous.iter_mut().for_each(Service::kill);
    }

    pub fn ports(&self) -> Vec<u16> {
        self.services.iter().filter_map(|service| service.spec.port).collect()
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn observe(&mut self, generation: u64, open: BTreeSet<u16>) {
        if generation == self.generation {
            self.open = open;
            self.refresh();
        }
    }

    pub fn start(&mut self, index: usize) {
        let log = self.log.clone();
        let Some(service) = self.services.get_mut(index) else {
            return;
        };

        if service.process.is_some() {
            return;
        }

        let name = service.spec.name.clone();
        self.generation += 1;

        if service.spec.port.is_some_and(|port| !open_ports(&[port]).is_empty()) {
            service.state = State::External;
            self.open.extend(service.spec.port);
            log.push(&name, "error: the port is already used by another process");
            return;
        }

        if !service.spec.directory.is_dir() {
            log.push(&name, &format!("error: no such directory: {}", service.spec.directory.display()));
            service.state = State::Crashed(None);
            return;
        }

        let mut command = platform::shell(&service.spec.command);
        command
            .current_dir(&service.spec.directory)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut group = command.group();
        #[cfg(windows)]
        group.kill_on_drop(true).creation_flags(platform::NO_WINDOW);

        match group.spawn() {
            Ok(mut child) => {
                log.push(&name, &format!("$ {}", service.spec.command));

                if let Some(output) = child.inner().stdout.take() {
                    follow(output, name.clone(), log.clone());
                }

                if let Some(output) = child.inner().stderr.take() {
                    follow(output, name, log);
                }

                service.process = Some(child);
                service.started = now_ms();
                service.state = if service.spec.port.is_some() { State::Starting } else { State::Running };
            }
            Err(error) => {
                log.push(&name, &format!("error: {error}"));
                service.state = State::Crashed(None);
            }
        }
    }

    pub fn stop(&mut self, index: usize) {
        if let Some(service) = self.services.get_mut(index)
            && service.process.is_some()
        {
            service.kill();
            self.generation += 1;

            if let Some(port) = service.spec.port {
                self.open.remove(&port);
            }

            self.log.push(&service.spec.name, "stopped");
        }
    }

    pub fn toggle(&mut self, index: usize) {
        if self.services.get(index).is_some_and(|service| service.process.is_some()) {
            self.stop(index);
        } else {
            self.start(index);
        }
    }

    pub fn refresh(&mut self) {
        for service in &mut self.services {
            let listening = service.spec.port.is_some_and(|port| self.open.contains(&port));

            let Some(process) = service.process.as_mut() else {
                service.state = match service.state {
                    state @ State::Crashed(_) => state,
                    _ if listening => State::External,
                    State::External => State::Stopped,
                    state => state,
                };
                continue;
            };

            match process.inner().try_wait() {
                Ok(Some(status)) => {
                    service.kill();
                    service.state =
                        if status.success() { State::Stopped } else { State::Crashed(status.code()) };
                    self.log.push(
                        &service.spec.name,
                        &if status.success() { "finished".into() } else { format!("error: {status}") },
                    );
                }
                _ => {
                    service.state = if service.spec.port.is_none() || listening {
                        State::Running
                    } else {
                        State::Starting
                    };
                }
            }
        }
    }

    pub fn shutdown(&mut self) {
        self.services.iter_mut().for_each(Service::kill);
    }
}

impl Service {
    fn kill(&mut self) {
        if let Some(mut process) = self.process.take() {
            let _ = process.kill();
            let _ = process.wait();
            self.state = State::Stopped;
        }
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub fn open_ports(ports: &[u16]) -> BTreeSet<u16> {
    let listening = |port: u16| {
        [SocketAddr::from((Ipv4Addr::LOCALHOST, port)), SocketAddr::from((Ipv6Addr::LOCALHOST, port))]
            .iter()
            .any(|address| TcpStream::connect_timeout(address, Duration::from_millis(120)).is_ok())
    };

    ports.iter().copied().filter(|port| listening(*port)).collect()
}

fn follow(output: impl Read + Send + 'static, source: String, log: Log) {
    thread::spawn(move || pump(output, |line| log.push(&source, line)));
}

fn pump(mut output: impl Read, mut emit: impl FnMut(&str)) {
    let mut chunk = [0_u8; 4096];
    let mut line = Vec::new();

    while let Ok(read @ 1..) = output.read(&mut chunk) {
        for byte in &chunk[..read] {
            let ends = matches!(byte, b'\n' | b'\r');

            if ends || line.len() == LINE_LIMIT {
                emit(&String::from_utf8_lossy(&line));
                line.clear();
            }

            if !ends {
                line.push(*byte);
            }
        }
    }

    emit(&String::from_utf8_lossy(&line));
}

fn level(text: &str) -> Level {
    let lower = text.to_ascii_lowercase();

    if lower.contains("error") || lower.contains("panicked") {
        Level::Error
    } else if lower.contains("warn") {
        Level::Warn
    } else {
        Level::Info
    }
}

fn strip_ansi(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut characters = text.chars();

    while let Some(character) = characters.next() {
        if character == '\u{1b}' {
            if characters.next() == Some('[') {
                characters.by_ref().find(|next| next.is_ascii_alphabetic());
            }
        } else if !character.is_control() || character == '\t' {
            clean.push(character);
        }
    }

    clean
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::time::Instant;

    use super::*;

    fn supervisor(command: &str, port: Option<u16>) -> Supervisor {
        let mut supervisor = Supervisor::default();
        supervisor.configure(vec![ServiceSpec {
            name: "test".into(),
            command: command.into(),
            directory: std::env::temp_dir(),
            port,
        }]);
        supervisor
    }

    fn wait_for(supervisor: &mut Supervisor, done: impl Fn(&Supervisor) -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(15);

        while Instant::now() < deadline {
            supervisor.refresh();

            if done(supervisor) {
                return true;
            }

            thread::sleep(Duration::from_millis(20));
        }

        false
    }

    #[test]
    fn captures_output_and_reports_the_exit_code() {
        let mut supervisor = supervisor("echo hello from the service && exit 3", None);
        supervisor.start(0);

        assert!(wait_for(&mut supervisor, |s| {
            s.services[0].state == State::Crashed(Some(3))
                && s.log.latest(10).iter().any(|line| line.text == "hello from the service")
        }));
    }

    #[test]
    fn stop_ends_a_long_running_process_tree() {
        let command = if cfg!(windows) { "ping -n 60 127.0.0.1" } else { "sleep 60" };
        let mut supervisor = supervisor(command, None);
        supervisor.start(0);
        assert_eq!(supervisor.services[0].state, State::Running);

        let began = Instant::now();
        supervisor.stop(0);

        assert_eq!(supervisor.services[0].state, State::Stopped);
        assert!(began.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_busy_port_is_not_mistaken_for_our_service() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut supervisor = supervisor("echo should not run", Some(port));

        supervisor.start(0);

        assert_eq!(supervisor.services[0].state, State::External);
        assert!(supervisor.log.latest(10).iter().all(|line| !line.text.contains("should not run")));
    }

    #[test]
    fn stopping_also_ends_grandchildren() {
        let directory = tempfile::tempdir().unwrap();
        let marker = directory.path().join("survived");
        let command = if cfg!(windows) {
            "cmd /C \"ping -n 4 127.0.0.1 >nul && echo alive > survived\""
        } else {
            "sh -c 'sleep 3 && echo alive > survived'"
        };
        let mut supervisor = Supervisor::default();
        supervisor.configure(vec![ServiceSpec {
            name: "tree".into(),
            command: command.into(),
            directory: directory.path().into(),
            port: None,
        }]);

        supervisor.start(0);
        thread::sleep(Duration::from_millis(500));
        drop(supervisor);
        thread::sleep(Duration::from_secs(5));

        assert!(!marker.exists());
    }

    #[test]
    fn a_port_report_older_than_the_latest_action_is_ignored() {
        let mut supervisor = supervisor("echo unused", Some(9));
        let stale = supervisor.generation();
        supervisor.start(0);
        supervisor.stop(0);

        supervisor.observe(stale, BTreeSet::from([9]));

        assert_ne!(supervisor.services[0].state, State::External);
    }

    #[test]
    fn output_without_newlines_is_split_into_bounded_lines() {
        let mut lengths = Vec::new();
        let endless = vec![b'x'; LINE_LIMIT * 2 + 10];

        pump(endless.as_slice(), |line| lengths.push(line.len()));

        assert_eq!(lengths, [LINE_LIMIT, LINE_LIMIT, 10]);
    }

    #[test]
    fn strips_terminal_colours() {
        assert_eq!(strip_ansi("\u{1b}[32mready\u{1b}[0m\r\n"), "ready");
    }
}
