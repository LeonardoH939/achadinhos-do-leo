use std::{
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::Sender,
    thread,
};

pub fn spawn_captured(
    executable: &Path,
    args: &[String],
    envs: &[(String, String)],
    log_sender: Sender<String>,
) -> Result<Child, String> {
    if !executable.is_file() {
        return Err(format!("Executable not found: {}", executable.display()));
    }

    let mut command = Command::new(executable);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    if let Some(parent) = executable.parent() {
        command.current_dir(parent);
    }

    // Do not accidentally inherit stale tuning variables from another launcher session.
    for (key, _) in std::env::vars() {
        if key.to_ascii_uppercase().starts_with("VICTORY_") {
            command.env_remove(key);
        }
    }
    for (key, value) in envs {
        command.env(key, value);
    }

    let mut child = command
        .spawn()
        .map_err(|e| format!("Could not start {}: {e}", executable.display()))?;

    if let Some(stdout) = child.stdout.take() {
        let tx = log_sender.clone();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().flatten() {
                let _ = tx.send(line);
            }
        });
    }

    if let Some(stderr) = child.stderr.take() {
        thread::spawn(move || {
            for line in BufReader::new(stderr).lines().flatten() {
                let _ = log_sender.send(line);
            }
        });
    }

    Ok(child)
}
