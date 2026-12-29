use super::{Layout, remove, replace};
use anyhow::{Result, ensure};
use std::{path::PathBuf, process::Command};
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
pub fn start(layout: &Layout, args: &[String]) -> Result<()> {
    let command = args
        .iter()
        .map(|s| {
            format!(
                "\"{}\"",
                s.replace('\\', "\\\\")
                    .replace('"', "\\\"")
                    .replace('%', "%%")
                    .replace('$', "$$")
                    .replace('\n', "\\n")
                    .replace('\r', "\\r")
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    let unit = format!(
        "[Unit]\nDescription=agtalk receiver\n[Service]\nExecStart={command}\nRestart=on-failure\nRestartSec=5\n[Install]\nWantedBy=default.target\n"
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
