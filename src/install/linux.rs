use super::{Layout, remove, replace};
use anyhow::{Result, ensure};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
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
pub fn definition(layout: &Layout) -> Option<String> {
    fs::read_to_string(path(layout)).ok()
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
    systemctl(&["enable", UNIT])?;
    // Unlike `start`, this also applies the new unit to a receiver that is still running.
    systemctl(&["restart", UNIT])
}
pub fn stop(layout: &Layout, _: &Path) -> Result<()> {
    // The receiver keeps running when its unit file is lost.
    if path(layout).try_exists()? || systemctl(&["is-active", "--quiet", UNIT]).is_ok() {
        systemctl(&["stop", UNIT])?;
    }
    Ok(())
}
pub fn unregister(layout: &Layout) -> Result<()> {
    let file = path(layout);
    if file.try_exists()? {
        systemctl(&["disable", UNIT])?;
        remove(&file)?;
        systemctl(&["daemon-reload"])?;
    }
    Ok(())
}

pub fn wake(_: &Layout) -> Result<()> {
    systemctl(&["start", UNIT])
}
