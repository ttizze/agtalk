use super::{Layout, is_receiver};
use anyhow::{Result, ensure};
use std::{
    io,
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::Path,
    process::{Command, Stdio},
};
use sysinfo::{ProcessRefreshKind, RefreshKind, System, UpdateKind};
use windows_registry::{CURRENT_USER, Key};
use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};

const LABEL: &str = "app.agtalk.receiver";
/// Windows opens a console for a login program and keeps it as long as the program runs.
/// This makes the login start hand over to a receiver without one.
const BACKGROUND: &str = " --background";

fn run_key() -> Result<Key> {
    Ok(CURRENT_USER.create(r"Software\Microsoft\Windows\CurrentVersion\Run")?)
}

pub fn definition(_: &Layout) -> Option<String> {
    run_key().ok()?.get_string(LABEL).ok()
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
    run_key()?.set_string(LABEL, command(args) + BACKGROUND)?;
    wake(layout)
}

pub fn stop(layout: &Layout, profile: &Path) -> Result<()> {
    let entry = definition(layout).unwrap_or_default();
    let fields = ProcessRefreshKind::nothing()
        .with_exe(UpdateKind::Always)
        .with_cmd(UpdateKind::Always);
    let system = System::new_with_specifics(RefreshKind::nothing().with_processes(fields));
    // The login entry may be missing, or spell the path of the program differently.
    for p in system
        .processes()
        .values()
        .filter(|p| p.exe() == Some(layout.exe.as_path()) && is_receiver(p.cmd(), profile, &entry))
    {
        p.kill_and_wait()
            .map_err(|e| anyhow::anyhow!("cannot stop receiver: {e:?}"))?;
    }
    Ok(())
}

pub fn unregister(_: &Layout) -> Result<()> {
    let key = run_key()?;
    if key.get_string(LABEL).is_ok() {
        key.remove_value(LABEL)?;
    }
    Ok(())
}

pub fn wake(layout: &Layout) -> Result<()> {
    let entry = run_key()?.get_string(LABEL)?;
    let prefix = command(&[layout.exe.to_string_lossy().into_owned()]) + " ";
    let args = entry
        .strip_prefix(&prefix)
        .and_then(|args| args.strip_suffix(BACKGROUND))
        .ok_or_else(|| anyhow::anyhow!("unexpected startup command"))?;
    // A child inherits every inheritable handle, even with its own output redirected.
    // A receiver holding the caller's pipe would keep its reader waiting forever.
    for handle in [
        io::stdin().as_raw_handle(),
        io::stdout().as_raw_handle(),
        io::stderr().as_raw_handle(),
    ] {
        // SAFETY: this only clears a flag on a handle that belongs to this process.
        unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) };
    }
    Command::new(&layout.exe)
        .raw_arg(args)
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(())
}
