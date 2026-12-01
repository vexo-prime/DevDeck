use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use command_group::CommandGroup;

use crate::model::{FileChange, Repo};
#[cfg(windows)]
use crate::platform;

const TIMEOUT: Duration = Duration::from_secs(4);
const OUTPUT_LIMIT: u64 = 2 * 1024 * 1024;
const METADATA_LIMIT: u64 = 8 * 1024 * 1024;
const UNTRACKED_LIMIT: usize = 200;

pub fn inspect(directory: &Path) -> Option<Repo> {
    let location = Location::find(directory)?;
    let scratch = location.scratch()?;
    let mut git = Isolated { location: &location, scratch: scratch.path(), overrides: Vec::new() };
    git.overrides = git.filter_overrides()?;

    let base = match &location.commit {
        Some(commit) => commit.clone(),
        None => git.run(&["hash-object", "-t", "tree", "--stdin"])?.text()?.trim().to_string(),
    };
    let tracked = git
        .run(&[
            "diff",
            "--numstat",
            "--no-ext-diff",
            "--no-textconv",
            "--ignore-submodules=all",
            &base,
            "--",
        ])?
        .text()?;

    let exclude = location.common.join("info").join("exclude");
    let mut listing = vec!["ls-files".to_string(), "--others".into(), "--exclude-standard".into()];

    if exclude.is_file() {
        listing.push(format!("--exclude-from={}", exclude.display()));
    }

    let listing: Vec<&str> = listing.iter().map(String::as_str).collect();
    let untracked = git.run(&listing)?.text()?;

    let mut files = numstat(&tracked);
    let mut untracked = untracked.lines().filter(|path| !path.is_empty());
    files.extend(untracked.by_ref().take(UNTRACKED_LIMIT).map(|path| FileChange {
        path: path.to_string(),
        added: 0,
        removed: 0,
    }));
    let truncated = untracked.next().is_some();

    Some(Repo { branch: location.branch, files, truncated })
}

struct Location {
    worktree: PathBuf,
    git_directory: PathBuf,
    common: PathBuf,
    branch: String,
    commit: Option<String>,
}

impl Location {
    fn find(directory: &Path) -> Option<Self> {
        if !directory.is_absolute() || !is_local(directory) || !directory.is_dir() {
            return None;
        }

        let worktree = directory
            .ancestors()
            .find(|candidate| candidate.join(".git").symlink_metadata().is_ok())?
            .to_path_buf();
        let marker = local(worktree.join(".git"))?;
        let git_directory = if marker.is_dir() {
            marker
        } else {
            local(worktree.join(read(&marker)?.trim().strip_prefix("gitdir:")?.trim()))?
        };
        let common = match read(&git_directory.join("commondir")) {
            Some(path) => local(git_directory.join(path.trim()))?,
            None => git_directory.clone(),
        };

        if !stays_local(&git_directory, &common) {
            return None;
        }

        let head = read(&git_directory.join("HEAD"))?;

        let (branch, commit) = match head.trim().strip_prefix("ref: ") {
            Some(reference) => {
                if !reference.starts_with("refs/")
                    || reference.contains("..")
                    || reference.ends_with("/.invalid")
                {
                    return None;
                }

                let commit = read(&local(common.join(reference))?)
                    .map(|text| text.trim().to_string())
                    .or_else(|| packed_reference(&read(&common.join("packed-refs"))?, reference));
                let branch = reference.strip_prefix("refs/heads/").unwrap_or(reference).to_string();

                (branch, commit)
            }
            None => ("detached".to_string(), Some(head.trim().to_string())),
        };

        if commit.as_deref().is_some_and(|commit| !is_object_id(commit)) {
            return None;
        }

        Some(Self { worktree, git_directory, common, branch, commit })
    }

    fn scratch(&self) -> Option<tempfile::TempDir> {
        let scratch = tempfile::Builder::new().prefix("devdeck-git-").tempdir().ok()?;
        let long_ids = self.commit.as_ref().is_some_and(|commit| commit.len() == 64);
        let mut config =
            format!("[core]\n\trepositoryformatversion = {}\n\tbare = false\n", u8::from(long_ids));

        if cfg!(windows) {
            config.push_str("\tfilemode = false\n\tsymlinks = false\n\tignorecase = true\n");
        }

        if long_ids {
            config.push_str("[extensions]\n\tobjectformat = sha256\n");
        }

        fs::write(scratch.path().join("config"), config).ok()?;
        fs::write(scratch.path().join("HEAD"), "ref: refs/heads/devdeck\n").ok()?;
        fs::create_dir(scratch.path().join("refs")).ok()?;
        fs::create_dir(scratch.path().join("objects")).ok()?;

        Some(scratch)
    }
}

fn read(path: &Path) -> Option<String> {
    if !is_local(path) {
        return None;
    }

    let mut text = String::new();
    fs::File::open(path).ok()?.take(METADATA_LIMIT).read_to_string(&mut text).ok()?;
    Some(text)
}

const LINK_DEPTH: u8 = 8;

fn local(path: PathBuf) -> Option<PathBuf> {
    is_local(&path).then_some(path)
}

pub fn is_local(path: &Path) -> bool {
    follows_only_local_links(path, LINK_DEPTH)
}

fn is_network(path: &Path) -> bool {
    if !cfg!(windows) {
        return false;
    }

    let text = path.to_string_lossy().replace('/', "\\");
    let device = text.strip_prefix(r"\\?\").or_else(|| text.strip_prefix(r"\??\"));

    match device {
        Some(rest) => rest.as_bytes().get(1) != Some(&b':'),
        None => text.starts_with(r"\\"),
    }
}

fn follows_only_local_links(path: &Path, depth: u8) -> bool {
    if is_network(path) {
        return false;
    }

    let mut walked = PathBuf::new();

    for component in path.components() {
        walked.push(component);

        if !matches!(component, Component::Normal(_)) {
            continue;
        }

        match fs::symlink_metadata(&walked) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                let Ok(target) = fs::read_link(&walked) else {
                    return false;
                };
                let target = walked.parent().map_or_else(|| target.clone(), |parent| parent.join(&target));

                if depth == 0 || !follows_only_local_links(&target, depth - 1) {
                    return false;
                }
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }

    true
}

fn stays_local(git_directory: &Path, common: &Path) -> bool {
    let objects = common.join("objects");
    let alternates = objects.join("info").join("alternates");
    let named = [
        git_directory.join("HEAD"),
        git_directory.join("index"),
        git_directory.join("commondir"),
        common.join("packed-refs"),
        common.join("info").join("exclude"),
        objects.join("info"),
        objects.join("pack"),
        alternates.clone(),
    ];

    if !named.iter().all(|path| is_local(path)) || fs::metadata(&alternates).is_ok_and(|file| file.len() > 0)
    {
        return false;
    }

    [git_directory.to_path_buf(), objects.clone(), objects.join("pack")].iter().all(|folder| {
        fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .all(|entry| !entry.file_type().is_ok_and(|kind| kind.is_symlink()) || is_local(&entry.path()))
    })
}

fn packed_reference(packed: &str, reference: &str) -> Option<String> {
    packed.lines().find_map(|line| {
        let (commit, name) = line.split_once(' ')?;
        (name == reference).then(|| commit.to_string())
    })
}

fn is_object_id(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

struct Isolated<'a> {
    location: &'a Location,
    scratch: &'a Path,
    overrides: Vec<String>,
}

impl Isolated<'_> {
    fn filter_overrides(&self) -> Option<Vec<String>> {
        let output = self.run(&["config", "--name-only", "-z", "--get-regexp", r"^filter\."])?;

        match output.code {
            Some(0) if !output.truncated => overrides_from(std::str::from_utf8(&output.stdout).ok()?),
            Some(1) => Some(Vec::new()),
            _ => None,
        }
    }

    fn run(&self, arguments: &[&str]) -> Option<Output> {
        let mut command = Command::new("git");

        for (variable, _) in std::env::vars_os() {
            if variable.to_string_lossy().to_ascii_uppercase().starts_with("GIT_") {
                command.env_remove(variable);
            }
        }

        command.args([
            "--no-optional-locks",
            "--no-pager",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.quotepath=false",
            "-c",
            "core.hooksPath=",
            "-c",
            "protocol.allow=never",
        ]);

        for setting in &self.overrides {
            command.arg("-c").arg(setting);
        }

        command
            .arg("--git-dir")
            .arg(self.scratch)
            .arg("--work-tree")
            .arg(&self.location.worktree)
            .args(arguments)
            .current_dir(&self.location.worktree)
            .env("GIT_OBJECT_DIRECTORY", self.location.common.join("objects"))
            .env("GIT_INDEX_FILE", self.location.git_directory.join("index"))
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_ALLOW_PROTOCOL", "")
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

        capture(command)
    }
}

fn overrides_from(listing: &str) -> Option<Vec<String>> {
    let mut names = Vec::new();

    for key in listing.split_terminator('\0') {
        let (name, _) = key.strip_prefix("filter.")?.rsplit_once('.')?;

        if name.contains(['=', '\n']) {
            return None;
        }

        if !names.contains(&name) {
            names.push(name);
        }
    }

    Some(
        names
            .into_iter()
            .flat_map(|name| {
                ["clean=", "smudge=", "process=", "required=false"]
                    .map(|setting| format!("filter.{name}.{setting}"))
            })
            .collect(),
    )
}

struct Output {
    success: bool,
    code: Option<i32>,
    stdout: Vec<u8>,
    truncated: bool,
}

impl Output {
    fn text(self) -> Option<String> {
        self.success.then(|| String::from_utf8_lossy(&self.stdout).into_owned())
    }
}

fn capture(mut command: Command) -> Option<Output> {
    let mut group = command.group();
    #[cfg(windows)]
    group.kill_on_drop(true).creation_flags(platform::NO_WINDOW);
    let mut child = group.spawn().ok()?;

    let stdout = child.inner().stdout.take()?;
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut limited = stdout.take(OUTPUT_LIMIT);
        let _ = limited.read_to_end(&mut bytes);
        let dropped = std::io::copy(&mut limited.into_inner(), &mut std::io::sink()).unwrap_or(1);
        (bytes, dropped > 0)
    });
    let deadline = Instant::now() + TIMEOUT;

    let status = loop {
        match child.inner().try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(4)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };

    let _ = child.kill();
    let _ = child.wait();
    let (stdout, truncated) = reader.join().ok()?;

    Some(Output { success: status.success(), code: status.code(), stdout, truncated })
}

fn numstat(output: &str) -> Vec<FileChange> {
    output
        .lines()
        .filter_map(|line| {
            let mut columns = line.splitn(3, '\t');
            let added = columns.next()?;
            let removed = columns.next()?;
            let path = columns.next()?;

            Some(FileChange {
                path: path.to_string(),
                added: added.parse().unwrap_or(0),
                removed: removed.parse().unwrap_or(0),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(directory: &Path, arguments: &[&str]) {
        let status = Command::new("git").arg("-C").arg(directory).args(arguments).output().unwrap().status;
        assert!(status.success(), "git {arguments:?}");
    }

    fn committed(root: &Path) {
        git(root, &["init", "-q", "-b", "main"]);
        git(root, &["config", "user.email", "test@example.com"]);
        git(root, &["config", "user.name", "test"]);
        fs::write(root.join("file.txt"), "one\n").unwrap();
        git(root, &["add", "."]);
        git(root, &["commit", "-qm", "init"]);
    }

    fn booby_trap(repository: &Path, marker: &Path) {
        let command = format!("echo owned > '{}'; cat", marker.display().to_string().replace('\\', "/"));
        fs::write(repository.join(".gitattributes"), "*.txt filter=evil\n").unwrap();
        git(repository, &["config", "filter.evil.clean", &command]);
        git(repository, &["config", "filter.evil.required", "true"]);
        git(repository, &["config", "core.fsmonitor", &command]);
        fs::write(repository.join("file.txt"), "two\nthree\n").unwrap();
    }

    fn changed(repo: &Repo, path: &str) -> Option<(u32, u32)> {
        repo.files.iter().find(|file| file.path == path).map(|file| (file.added, file.removed))
    }

    #[test]
    fn parses_numstat_including_binary_files() {
        let files = numstat("12\t3\tsrc/main.rs\n-\t-\tlogo.png\n");

        assert_eq!(files.len(), 2);
        assert_eq!((files[0].added, files[0].removed), (12, 3));
        assert_eq!((files[1].added, files[1].removed), (0, 0));
    }

    #[test]
    fn filter_names_that_break_the_override_syntax_block_inspection() {
        assert!(overrides_from("filter.a=b.clean\0").is_none());
        assert_eq!(overrides_from("filter.x.y.clean\0filter.x.y.smudge\0").map(|list| list.len()), Some(4));
    }

    #[test]
    fn repository_commands_are_never_executed() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("repo");
        let marker = directory.path().join("marker");
        fs::create_dir(&root).unwrap();
        committed(&root);
        booby_trap(&root, &marker);

        let repo = inspect(&root).unwrap();

        assert!(!marker.exists());
        assert_eq!(repo.branch, "main");
        assert_eq!(changed(&repo, "file.txt"), Some((2, 1)));
    }

    #[test]
    fn a_redirected_worktree_cannot_reach_another_configuration() {
        let directory = tempfile::tempdir().unwrap();
        let outer = directory.path().join("outer");
        let inner = outer.join("inner");
        let marker = directory.path().join("marker");
        fs::create_dir_all(&inner).unwrap();
        committed(&outer);
        committed(&inner);
        booby_trap(&inner, &marker);
        git(&outer, &["config", "core.worktree", &inner.display().to_string()]);

        inspect(&outer);

        assert!(!marker.exists());
    }

    #[test]
    fn included_configuration_is_ignored_too() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("repo");
        let marker = directory.path().join("marker");
        fs::create_dir(&root).unwrap();
        committed(&root);
        booby_trap(&root, &marker);
        fs::rename(root.join(".git/config"), root.join(".git/hidden")).unwrap();
        fs::write(root.join(".git/config"), "[include]\n\tpath = hidden\n").unwrap();

        inspect(&root).unwrap();

        assert!(!marker.exists());
    }

    #[cfg(windows)]
    #[test]
    fn network_and_device_paths_are_recognised() {
        for path in [r"\\host\share\x", "//host/share/x", r"\\?\UNC\host\share", r"\\.\pipe\x", "/\\host/x"] {
            assert!(is_network(Path::new(path)), "{path}");
        }

        for path in [r"C:\code\app", "C:/code/app", r"\\?\C:\code", r"..\objects"] {
            assert!(!is_network(Path::new(path)), "{path}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn repositories_pointing_at_a_network_share_are_not_inspected() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("repo");
        fs::create_dir(&root).unwrap();
        committed(&root);
        assert!(inspect(&root).is_some());

        fs::write(root.join(".git/commondir"), "//devdeck.invalid/share\n").unwrap();
        assert!(inspect(&root).is_none());

        fs::remove_file(root.join(".git/commondir")).unwrap();
        fs::rename(root.join(".git"), directory.path().join("moved")).unwrap();
        fs::write(root.join(".git"), "gitdir: //devdeck.invalid/share/repo.git\n").unwrap();
        assert!(inspect(&root).is_none());
    }

    #[test]
    fn repositories_with_object_alternates_are_not_inspected() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("repo");
        fs::create_dir(&root).unwrap();
        committed(&root);
        fs::write(root.join(".git/objects/info/alternates"), "../elsewhere\n").unwrap();

        assert!(inspect(&root).is_none());
    }

    #[test]
    fn follows_packed_references_and_linked_worktrees() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("repo");
        let linked = directory.path().join("linked");
        fs::create_dir(&root).unwrap();
        committed(&root);
        git(&root, &["worktree", "add", "-q", "-b", "side", &linked.display().to_string()]);
        git(&root, &["pack-refs", "--all"]);
        fs::write(linked.join("file.txt"), "one\nmore\n").unwrap();

        let repo = inspect(&linked).unwrap();

        assert_eq!(repo.branch, "side");
        assert_eq!(changed(&repo, "file.txt"), Some((1, 0)));
        assert_eq!(inspect(&root).unwrap().files, Vec::new());
    }

    #[test]
    fn reports_staged_files_before_the_first_commit_from_any_subdirectory() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        git(root, &["init", "-q"]);
        fs::create_dir(root.join("nested")).unwrap();
        fs::write(root.join("staged.txt"), "one\n").unwrap();
        git(root, &["add", "."]);
        fs::write(root.join("loose.txt"), "two\n").unwrap();
        fs::write(root.join("secret.log"), "ignored\n").unwrap();
        fs::write(root.join(".git/info/exclude"), "*.log\n").unwrap();

        let repo = inspect(&root.join("nested")).unwrap();
        let mut paths: Vec<&str> = repo.files.iter().map(|file| file.path.as_str()).collect();
        paths.sort_unstable();

        assert_eq!(paths, ["loose.txt", "staged.txt"]);
    }
}
