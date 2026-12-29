use super::Layout;
use anyhow::{Result, ensure};
use std::{os::windows::process::CommandExt, process::Command};
use sysinfo::{ProcessRefreshKind, RefreshKind, System, UpdateKind};
use windows_registry::{CURRENT_USER, Key};

const LABEL: &str = "app.agtalk.receiver";
fn run_key() -> Result<Key> {
    Ok(CURRENT_USER.create(r"Software\Microsoft\Windows\CurrentVersion\Run")?)
}

pub fn check_available(_: &Layout) -> Result<()> {
    ensure!(
        run_key()?.get_string(LABEL).is_err(),
        "unmanaged login entry exists"
    );
    Ok(())
}

// All arguments are either fixed options or Windows paths (no embedded quotes).
fn command(args: &[String]) -> String {
    args.iter()
        .map(|s| {
            if s.contains([' ', '\t']) {
                format!(
                    "\"{s}{}\"",
                    "\\".repeat(s.len() - s.trim_end_matches('\\').len())
                )
            } else {
                s.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn start(layout: &Layout, args: &[String]) -> Result<()> {
    run_key()?.set_string(LABEL, command(args))?;
    Command::new(&layout.exe)
        .args(&args[1..])
        .creation_flags(0x08000000)
        .spawn()?;
    Ok(())
}

pub fn stop(layout: &Layout) -> Result<()> {
    let key = run_key()?;
    let Ok(saved) = key.get_string(LABEL) else {
        return Ok(());
    };
    let fields = ProcessRefreshKind::nothing()
        .with_exe(UpdateKind::Always)
        .with_cmd(UpdateKind::Always);
    let system = System::new_with_specifics(RefreshKind::nothing().with_processes(fields));
    for p in system
        .processes()
        .values()
        .filter(|p| p.exe() == Some(layout.exe.as_path()))
    {
        let args: Vec<_> = p
            .cmd()
            .iter()
            .map(|v| v.to_string_lossy().into_owned())
            .collect();
        if args.iter().any(|s| s == "listen") && command(&args) == saved {
            p.kill_and_wait()
                .map_err(|e| anyhow::anyhow!("cannot stop receiver: {e:?}"))?;
        }
    }
    key.remove_value(LABEL)?;
    Ok(())
}

pub fn wake(layout: &Layout) -> Result<()> {
    let saved = run_key()?.get_string(LABEL)?;
    let prefix = command(&[layout.exe.to_string_lossy().into_owned()]) + " ";
    let args = saved
        .strip_prefix(&prefix)
        .ok_or_else(|| anyhow::anyhow!("unexpected startup command"))?;
    Command::new(&layout.exe)
        .raw_arg(args)
        .creation_flags(0x08000000)
        .spawn()?;
    Ok(())
}
