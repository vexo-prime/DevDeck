use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::config::ServiceSpec;
use crate::source::git::is_local;

const FILE_LIMIT: u64 = 256 * 1024;
const FOLDERS: usize = 60;
const SKIPPED: [&str; 5] = ["node_modules", "target", "dist", "build", "vendor"];

pub fn detect(directory: &Path) -> Vec<ServiceSpec> {
    if !directory.is_absolute() || !is_local(directory) {
        return Vec::new();
    }

    let inherited = manager(directory);
    let mut found: Vec<ServiceSpec> = project(directory, inherited).into_iter().collect();
    let mut folders: Vec<PathBuf> = fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            !name.starts_with('.') && !SKIPPED.contains(&name.as_str())
        })
        .map(|entry| entry.path())
        .take(FOLDERS)
        .collect();
    folders.sort();
    found.extend(folders.iter().filter_map(|folder| project(folder, inherited)));
    found
}

fn project(directory: &Path, inherited: Option<&'static str>) -> Option<ServiceSpec> {
    let name = directory.file_name()?.to_string_lossy().into_owned();
    let command = node(directory, inherited).or_else(|| compose(directory)).or_else(|| cargo(directory))?;

    Some(ServiceSpec { name, command, directory: directory.to_path_buf(), port: None })
}

fn read(path: &Path) -> Option<String> {
    if !is_local(path) || !fs::metadata(path).ok()?.is_file() {
        return None;
    }

    let mut text = String::new();
    fs::File::open(path).ok()?.take(FILE_LIMIT).read_to_string(&mut text).ok()?;
    Some(text)
}

fn exists(path: &Path) -> bool {
    is_local(path) && path.is_file()
}

fn manager(directory: &Path) -> Option<&'static str> {
    [
        ("pnpm-lock.yaml", "pnpm"),
        ("yarn.lock", "yarn"),
        ("bun.lock", "bun"),
        ("bun.lockb", "bun"),
        ("package-lock.json", "npm"),
    ]
    .into_iter()
    .find(|(lock, _)| exists(&directory.join(lock)))
    .map(|(_, manager)| manager)
}

fn node(directory: &Path, inherited: Option<&'static str>) -> Option<String> {
    let manifest: Value = serde_json::from_str(&read(&directory.join("package.json"))?).ok()?;
    let script = ["dev", "start"].into_iter().find(|name| manifest["scripts"][name].is_string())?;

    Some(format!("{} run {script}", manager(directory).or(inherited).unwrap_or("npm")))
}

fn compose(directory: &Path) -> Option<String> {
    ["compose.yaml", "compose.yml", "docker-compose.yml", "docker-compose.yaml"]
        .into_iter()
        .any(|file| exists(&directory.join(file)))
        .then(|| "docker compose up".to_string())
}

fn cargo(directory: &Path) -> Option<String> {
    let manifest = read(&directory.join("Cargo.toml"))?;

    (manifest.contains("[package]") && exists(&directory.join("src").join("main.rs")))
        .then(|| "cargo run".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, file: &str, text: &str) {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn finds_runnable_projects_one_level_deep() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        write(root, "web/package.json", r#"{"scripts":{"dev":"vite --host","build":"vite build"}}"#);
        write(root, "web/pnpm-lock.yaml", "");
        write(root, "api/Cargo.toml", "[package]\nname='api'");
        write(root, "api/src/main.rs", "fn main() {}");
        write(root, "library/Cargo.toml", "[package]\nname='library'");
        write(root, "node_modules/package.json", r#"{"scripts":{"dev":"x"}}"#);
        write(root, "docs/package.json", r#"{"scripts":{"build":"x"}}"#);

        let found: Vec<(String, String)> =
            detect(root).into_iter().map(|spec| (spec.name, spec.command)).collect();

        assert_eq!(found, [("api".into(), "cargo run".into()), ("web".into(), "pnpm run dev".into())]);
    }

    #[test]
    fn workspace_packages_use_the_manager_from_the_root() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        write(root, "yarn.lock", "");
        write(root, "web/package.json", r#"{"scripts":{"dev":"vite --port 3001"}}"#);

        let found = detect(root);

        assert_eq!(found[0].command, "yarn run dev");
        assert_eq!(found[0].port, None);
    }

    #[test]
    fn script_contents_never_become_the_command() {
        let directory = tempfile::tempdir().unwrap();
        write(directory.path(), "package.json", r#"{"scripts":{"start":"calc && del *"}}"#);

        assert_eq!(detect(directory.path())[0].command, "npm run start");
    }
}
