use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const TEMPLATE: &str = r#"# DevDeck services
#
# Each [[service]] block is a command DevDeck can start and stop for you.
# Only commands written in this file are ever run.
#
# [[service]]
# name = "web"
# command = "npm run dev"
# directory = "C:/code/my-site"
# port = 5173
"#;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceSpec {
    pub name: String,
    pub command: String,
    pub directory: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default, rename = "service")]
    services: Vec<ServiceSpec>,
}

pub fn directory() -> PathBuf {
    if let Some(custom) = std::env::var_os("DEVDECK_HOME") {
        return PathBuf::from(custom);
    }

    if cfg!(windows)
        && let Some(roaming) = std::env::var_os("APPDATA")
    {
        return PathBuf::from(roaming).join("DevDeck");
    }

    std::env::home_dir().unwrap_or_default().join(".config").join("devdeck")
}

pub fn parse(text: &str) -> Result<Vec<ServiceSpec>, String> {
    let file = toml::from_str::<File>(text).map_err(|error| error.message().to_string())?;

    match file.services.iter().find(|service| !service.directory.is_absolute()) {
        Some(service) => Err(format!("service \"{}\": directory must be an absolute path", service.name)),
        None => Ok(file.services),
    }
}

pub fn services(path: &Path) -> Result<Vec<ServiceSpec>, String> {
    match fs::read_to_string(path) {
        Ok(text) => parse(&text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.to_string()),
    }
}

pub fn ensure_template(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    match fs::OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(mut file) => file.write_all(TEMPLATE.as_bytes()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

pub fn append(path: &Path, mut spec: ServiceSpec) -> Result<Vec<ServiceSpec>, String> {
    let existing = services(path)?;

    if existing.iter().any(|other| other.directory == spec.directory && other.command == spec.command) {
        return Ok(existing);
    }

    let base = spec.name.clone();
    let mut number = 2;

    while existing.iter().any(|other| other.name == spec.name) {
        spec.name = format!("{base}-{number}");
        number += 1;
    }

    ensure_template(path).map_err(|error| error.to_string())?;
    let current = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let block = toml::to_string(&File { services: vec![spec] }).map_err(|error| error.to_string())?;
    let updated = format!("{}\n\n{block}", current.trim_end());
    let parsed = parse(&updated)?;
    let target = fs::canonicalize(path).map_err(|error| error.to_string())?;
    let temporary = target.with_extension("tmp");
    fs::write(&temporary, updated)
        .and_then(|()| fs::rename(&temporary, &target))
        .map_err(|error| error.to_string())?;

    Ok(parsed)
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Memory {
    #[serde(default, rename = "sessions")]
    hidden: BTreeMap<String, u64>,
    #[serde(default)]
    pub live_limits: bool,
}

impl Memory {
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
    }

    pub fn is_hidden(&self, key: &str, updated: u64) -> bool {
        self.hidden.get(key).is_some_and(|seen| *seen >= updated)
    }

    pub fn hide(&mut self, key: String, updated: u64) {
        self.hidden.insert(key, updated);
    }

    pub fn show_all(&mut self) {
        self.hidden.clear();
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        let temporary = path.with_extension("tmp");
        fs::write(&temporary, serde_json::to_vec(self)?)?;
        fs::rename(temporary, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_template_is_valid_and_defines_nothing() {
        assert_eq!(parse(TEMPLATE), Ok(Vec::new()));
    }

    #[test]
    fn reads_services_and_rejects_typos() {
        let directory = std::env::temp_dir();
        let text = format!(
            "[[service]]\nname='web'\ncommand='npm run dev'\ndirectory='{}'\nport=3000",
            directory.display()
        );
        let services = parse(&text).unwrap();

        assert!(parse("[[service]]\nname='web'\ncommand='x'\ndirectory='relative'").is_err());

        assert_eq!(services[0].port, Some(3000));
        assert!(parse("[[service]]\nname='web'\ncomand='x'\ndirectory='.'").is_err());
    }

    #[test]
    fn appending_keeps_the_file_and_never_duplicates() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.toml");
        let spec = ServiceSpec {
            name: "web \"quoted\"".into(),
            command: "npm run dev".into(),
            directory: directory.path().into(),
            port: None,
        };

        assert_eq!(append(&path, spec.clone()).unwrap().len(), 1);
        assert_eq!(append(&path, spec.clone()).unwrap().len(), 1);
        let second = ServiceSpec { command: "cargo run".into(), ..spec.clone() };
        let all = append(&path, second).unwrap();

        assert_eq!(all[0], spec);
        assert_eq!(all[1].name, "web \"quoted\"-2");
        assert!(fs::read_to_string(&path).unwrap().starts_with("# DevDeck services"));
    }

    #[test]
    fn a_hidden_session_comes_back_when_it_changes() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("state.json");
        let mut memory = Memory::default();
        memory.hide("a".into(), 100);
        memory.live_limits = true;
        memory.save(&path).unwrap();
        memory.save(&path).unwrap();
        let loaded = Memory::load(&path);

        assert!(loaded.live_limits);
        assert!(loaded.is_hidden("a", 100));
        assert!(!loaded.is_hidden("a", 101));
        fs::write(&path, r#"{"sessions":{"old":5}}"#).unwrap();
        assert!(Memory::load(&path).is_hidden("old", 5));
    }
}
