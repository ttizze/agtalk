use super::{Layout, remove, replace};
use anyhow::{Context, Result, ensure};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const LABEL: &str = "app.agtalk.receiver";
fn path(layout: &Layout) -> PathBuf {
    layout
        .root
        .join("Library/LaunchAgents")
        .join(format!("{LABEL}.plist"))
}
fn domain() -> Result<String> {
    let uid = Command::new("id").arg("-u").output()?;
    ensure!(uid.status.success(), "cannot determine login uid");
    Ok(format!(
        "gui/{}",
        std::str::from_utf8(&uid.stdout)?.trim().parse::<u32>()?
    ))
}
fn loaded() -> Result<bool> {
    Ok(Command::new("launchctl")
        .args(["print", &format!("{}/{LABEL}", domain()?)])
        .output()?
        .status
        .success())
}
pub fn definition(layout: &Layout) -> Option<String> {
    fs::read_to_string(path(layout)).ok()
}
pub fn check_available(layout: &Layout) -> Result<()> {
    ensure!(
        !path(layout).try_exists()? && !loaded()?,
        "unmanaged launch agent exists"
    );
    Ok(())
}
pub fn start(layout: &Layout, args: &[String]) -> Result<()> {
    let file = path(layout);
    let mut bytes = Vec::new();
    // launchd's own PATH lacks the runtimes that npm-installed agent CLIs start with.
    let path_env = env::var_os("PATH").unwrap_or_default();
    plist::to_writer_xml(
        &mut bytes,
        &serde_json::json!({
            "Label":LABEL,"ProgramArguments":args,
            "EnvironmentVariables":{"PATH":path_env.to_string_lossy()},
            "RunAtLoad":true,"KeepAlive":true,"ThrottleInterval":10
        }),
    )?;
    replace(&file, &bytes)?;
    ensure!(
        Command::new("launchctl")
            .args(["bootstrap", &domain()?])
            .arg(file)
            .status()?
            .success(),
        "launchctl bootstrap failed"
    );
    Ok(())
}
pub fn stop(layout: &Layout, _: &Path) -> Result<()> {
    let file = path(layout);
    if file.try_exists()? && loaded()? {
        let config: serde_json::Value = plist::from_file(&file)?;
        ensure!(
            config["ProgramArguments"][0].as_str()
                == Some(layout.exe.to_str().context("invalid binary path")?),
            "unexpected launch agent"
        );
        ensure!(
            Command::new("launchctl")
                .args(["bootout", &domain()?])
                .arg(&file)
                .status()?
                .success(),
            "launchctl bootout failed"
        );
    }
    Ok(())
}
pub fn unregister(layout: &Layout) -> Result<()> {
    remove(&path(layout))
}

pub fn wake(layout: &Layout) -> Result<()> {
    let mut cmd = Command::new("launchctl");
    if loaded()? {
        cmd.args(["kickstart", &format!("{}/{LABEL}", domain()?)]);
    } else {
        cmd.args(["bootstrap", &domain()?]).arg(path(layout));
    }
    ensure!(cmd.status()?.success(), "could not start login receiver");
    Ok(())
}
