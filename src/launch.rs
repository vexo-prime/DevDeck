use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};

use crate::model::Agent;
use crate::source::git::is_local;

pub fn find_program(agent: Agent) -> Option<PathBuf> {
    match agent {
        Agent::OpenCode => bundled_opencode().or_else(|| on_path("opencode")),
        Agent::Claude => on_path("claude").or_else(|| {
            let name = if cfg!(windows) { "claude.exe" } else { "claude" };
            Some(std::env::home_dir()?.join(".local").join("bin").join(name)).filter(|path| path.is_file())
        }),
        Agent::Codex => on_path("codex"),
    }
}

fn bundled_opencode() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }

    let versions = PathBuf::from(std::env::var_os("APPDATA")?).join("ai.opencode.desktop").join("cli");

    std::fs::read_dir(versions)
        .ok()?
        .flatten()
        .map(|entry| entry.path().join("opencode-cli.exe"))
        .filter(|path| path.is_file())
        .max_by_key(|path| path.metadata().and_then(|metadata| metadata.modified()).ok())
}

fn on_path(name: &str) -> Option<PathBuf> {
    search(&std::env::var_os("PATH")?, name)
}

fn search(paths: &std::ffi::OsStr, name: &str) -> Option<PathBuf> {
    let extensions: &[&str] = if cfg!(windows) { &["exe", "cmd", "bat"] } else { &[""] };

    std::env::split_paths(paths).filter(|folder| folder.is_absolute()).find_map(|folder| {
        extensions
            .iter()
            .map(|extension| folder.join(name).with_extension(extension))
            .find(|path| path.is_file())
    })
}

#[cfg(windows)]
pub fn claude_app_installed() -> bool {
    use windows_sys::Win32::UI::Shell::{ASSOCF_IS_PROTOCOL, ASSOCSTR_PROGID, AssocQueryStringW};

    let scheme: Vec<u16> = "claude\0".encode_utf16().collect();
    let mut length = 0;
    let status = unsafe {
        AssocQueryStringW(
            ASSOCF_IS_PROTOCOL,
            ASSOCSTR_PROGID,
            scheme.as_ptr(),
            std::ptr::null(),
            std::ptr::null_mut(),
            &mut length,
        )
    };
    status == 1 && length > 1
}

#[cfg(not(windows))]
pub fn claude_app_installed() -> bool {
    false
}

#[cfg(windows)]
pub fn open_link(link: &str) -> Result<()> {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    let link: Vec<u16> = link.encode_utf16().chain([0]).collect();
    let status = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            std::ptr::null(),
            link.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if status > 32 { Ok(()) } else { Err(Error::other(format!("Windows shell error {status}"))) }
}

#[cfg(not(windows))]
pub fn open_link(_: &str) -> Result<()> {
    Err(ErrorKind::Unsupported.into())
}

pub fn chat(program: &Path, arguments: &[String], directory: &Path) -> Result<()> {
    if !arguments.iter().all(|argument| is_session_argument(argument)) {
        return Err(Error::new(ErrorKind::InvalidInput, "unexpected characters in the session id"));
    }

    terminal(directory, Some((program, arguments)))
}

pub fn open_terminal(directory: &Path) -> Result<()> {
    terminal(directory, None)
}

fn is_plain(argument: &str) -> bool {
    !argument.is_empty() && argument.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn is_session_argument(argument: &str) -> bool {
    argument == "--resume" || argument == "--session" || (is_plain(argument) && !argument.starts_with('-'))
}

fn working_directory(directory: &Path) -> Result<PathBuf> {
    let text = directory.to_string_lossy();
    let plain = match text.strip_prefix(r"\\?\") {
        Some(rest) if cfg!(windows) && rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        Some(_) if cfg!(windows) => return Err(ErrorKind::NotFound.into()),
        _ => directory.to_path_buf(),
    };

    if plain.is_absolute() && is_local(&plain) && plain.is_dir() {
        Ok(plain)
    } else {
        Err(ErrorKind::NotFound.into())
    }
}

#[cfg(windows)]
fn terminal(directory: &Path, run: Option<(&Path, &[String])>) -> Result<()> {
    use std::os::windows::process::CommandExt;

    let directory = working_directory(directory)?;
    let system = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let shell = system.join("System32").join("cmd.exe");
    let mut line = format!("/D /C start \"DevDeck\" \"{}\" /D /K", shell.display());

    if let Some((program, arguments)) = run {
        let program = program.display().to_string();

        if program.contains(['"', '%', '^']) {
            return Err(Error::new(ErrorKind::InvalidInput, "unsupported characters in the program path"));
        }

        line.push_str(&format!(" call \"{program}\" {}", arguments.join(" ")));
    }

    let mut command = std::process::Command::new(&shell);
    command.raw_arg(line).current_dir(directory);

    if run.is_some() {
        command.env("NoDefaultCurrentDirectoryInExePath", "1");
    }

    crate::platform::hide_window(&mut command);
    command.spawn().map(drop)
}

#[cfg(not(windows))]
fn terminal(directory: &Path, run: Option<(&Path, &[String])>) -> Result<()> {
    let directory = working_directory(directory)?;
    let mut command = std::process::Command::new("x-terminal-emulator");

    if let Some((program, arguments)) = run {
        command.arg("-e").arg(program).args(arguments);
    }

    command.current_dir(directory).spawn().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_path_entries_are_never_searched() {
        let directory = tempfile::tempdir().unwrap();
        let name = if cfg!(windows) { "agent.exe" } else { "agent" };
        std::fs::write(directory.path().join(name), "").unwrap();
        let paths = std::env::join_paths([Path::new("."), directory.path()]).unwrap();

        assert_eq!(search(&paths, "agent"), Some(directory.path().join(name)));
        assert_eq!(search(std::ffi::OsStr::new("."), "agent"), None);
    }

    #[test]
    fn arguments_with_shell_syntax_are_refused() {
        let error = chat(Path::new("agent"), &["a & calc".into()], &std::env::temp_dir()).unwrap_err();

        assert_eq!(error.kind(), ErrorKind::InvalidInput);
    }

    #[test]
    fn relative_directories_and_flag_like_ids_are_refused() {
        assert!(working_directory(Path::new(".")).is_err());
        assert!(!is_session_argument("--dangerously-skip-permissions"));
        assert!(is_session_argument("--resume") && is_session_argument("ses_1"));
    }

    #[cfg(windows)]
    #[test]
    fn the_chat_opens_in_a_real_console_with_the_session_arguments() {
        let directory = tempfile::tempdir().unwrap();
        let tools = directory.path().join("tools & more (x86)");
        let project = directory.path().join("my project");
        std::fs::create_dir_all(&tools).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        let program = tools.join("agent.cmd");
        let shim = "@echo off\r\ncall helper >nul 2>&1\r\n>result.tmp echo %*\r\nren result.tmp result.txt\r\nexit\r\n";
        std::fs::write(&program, shim).unwrap();
        std::fs::write(project.join("helper.bat"), "@echo hijacked>hijacked.txt\r\n").unwrap();
        let verbatim = PathBuf::from(format!(r"\\?\{}", project.display()));

        chat(&program, &["--session".into(), "ses_abc-1".into()], &verbatim).unwrap();

        let result = project.join("result.txt");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);

        while !result.is_file() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }

        assert_eq!(std::fs::read_to_string(result).unwrap().trim(), "--session ses_abc-1");
        assert!(!project.join("hijacked.txt").exists());
    }
}
