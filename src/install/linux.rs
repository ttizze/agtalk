use super::{Layout, remove, replace};
use anyhow::{Result, ensure};
use std::{env, path::PathBuf, process::Command};
const UNIT: &str = "agtalk.service";
fn path(layout: &Layout) -> PathBuf {
    layout.root.join(".config/systemd/user").join(UNIT)
}
fn systemctl(args: &[&str]) -> Result<()> {
    ensure!(
        Command::new("systemctl")
            .arg("--user")
            .args(args)
            .status()?
            .success(),
        "systemctl {args:?} failed"
    );
    Ok(())
}
pub fn check_available(layout: &Layout) -> Result<()> {
    ensure!(!path(layout).try_exists()?, "unmanaged systemd unit exists");
    Ok(())
}
fn quote(s: &str) -> String {
    format!(
        "\"{}\"",
        s.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
    )
}
pub fn start(layout: &Layout, args: &[String]) -> Result<()> {
    // Only command lines expand `$`.
    let command = args
        .iter()
        .map(|s| quote(&s.replace('$', "$$")))
        .collect::<Vec<_>>()
        .join(" ");
    // systemd's own PATH lacks the runtimes that npm-installed agent CLIs start with.
    let path_env = env::var_os("PATH").unwrap_or_default();
    let path_env = quote(&format!("PATH={}", path_env.to_string_lossy()));
    let unit = format!(
        "[Unit]\nDescription=agtalk receiver\n[Service]\nEnvironment={path_env}\nExecStart={command}\nRestart=on-failure\nRestartSec=5\n[Install]\nWantedBy=default.target\n"
    );
    replace(&path(layout), unit.as_bytes())?;
    systemctl(&["daemon-reload"])?;
    systemctl(&["enable", "--now", UNIT])
}
pub fn stop(layout: &Layout) -> Result<()> {
    let file = path(layout);
    if file.try_exists()? {
        systemctl(&["disable", "--now", UNIT])?;
        remove(&file)?;
        systemctl(&["daemon-reload"])?;
    }
    Ok(())
}

pub fn wake(_: &Layout) -> Result<()> {
    systemctl(&["start", UNIT])
}
