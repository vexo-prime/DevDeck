use std::path::Path;
use std::process::Command;

#[cfg(windows)]
pub const NO_WINDOW: u32 = 0x0800_0000;

pub fn hide_window(command: &mut Command) {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(command, NO_WINDOW);
    #[cfg(not(windows))]
    let _ = command;
}

pub fn shell(line: &str) -> Command {
    #[cfg(windows)]
    {
        let mut command = Command::new("cmd");
        command.args(["/D", "/S", "/C"]);
        std::os::windows::process::CommandExt::raw_arg(&mut command, format!("\"{line}\""));
        command
    }
    #[cfg(not(windows))]
    {
        let mut command = Command::new("sh");
        command.args(["-c", line]);
        command
    }
}

pub fn open_folder(path: &Path) -> std::io::Result<()> {
    if !path.is_dir() {
        return Err(std::io::ErrorKind::NotFound.into());
    }

    if cfg!(windows) {
        open_path(Path::new(&path.to_string_lossy().replace('/', "\\")))
    } else {
        open_path(path)
    }
}

fn open_path(path: &Path) -> std::io::Result<()> {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };

    Command::new(program).arg(path).spawn().map(drop)
}

pub fn edit_file(path: &Path) -> std::io::Result<()> {
    if cfg!(windows) { Command::new("notepad").arg(path).spawn().map(drop) } else { open_path(path) }
}

pub fn open_terminal(directory: &Path) -> std::io::Result<()> {
    if !directory.is_dir() {
        return Err(std::io::ErrorKind::NotFound.into());
    }

    #[cfg(windows)]
    {
        let mut command = Command::new("cmd");
        hide_window(&mut command);
        command.args(["/D", "/C", "start", "", "cmd", "/K"]).current_dir(directory).spawn().map(drop)
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open").args(["-a", "Terminal"]).arg(directory).spawn().map(drop)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("x-terminal-emulator").current_dir(directory).spawn().map(drop)
    }
}
