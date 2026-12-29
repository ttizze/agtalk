use anyhow::{Context, Result, ensure};
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};
use tempfile::NamedTempFile;

#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod service;

const SKILL: [(&str, &[u8]); 2] = [
    ("SKILL.md", include_bytes!("../../skills/agtalk/SKILL.md")),
    (
        "agents/openai.yaml",
        include_bytes!("../../skills/agtalk/agents/openai.yaml"),
    ),
];

/// Network settings of the login receiver. Those not named here stay as they are installed.
#[derive(clap::Args)]
pub struct Network {
    /// Disable public relays and discovery.
    #[arg(long, conflicts_with = "public")]
    direct: bool,
    /// Use public relays and discovery again.
    #[arg(long)]
    public: bool,
    /// Set a fixed IPv4 UDP port for direct peers, or 0 for any free port.
    #[arg(long)]
    port: Option<u16>,
}

/// Read `--direct` and `--port` back from an installed service: a property list, a systemd unit
/// or a command line. In each of them they follow the `listen` command.
fn installed_network(definition: &str) -> Option<(bool, u16)> {
    let (_, options) = definition.rsplit_once("listen")?;
    let mut words = options.split(|c: char| !c.is_ascii_alphanumeric() && c != '-');
    let port = words
        .clone()
        .skip_while(|word| *word != "--port")
        .find_map(|word| word.parse().ok())?;
    Some((words.any(|word| word == "--direct"), port))
}

/// Whether a process is the receiver that `install` set up, for this profile or for the one in
/// the registered command line.
#[cfg(any(windows, test))]
fn is_receiver(args: &[std::ffi::OsString], profile: &Path, registered: &str) -> bool {
    let [_, option, home, listen, inbox, port, ..] = args else {
        return false;
    };
    let registered = registered
        .split_once(" --home ")
        .and_then(|(_, rest)| rest.rsplit_once(" listen "))
        .map(|(home, _)| Path::new(home.trim_matches('"')));
    let home = Some(Path::new(home));
    option == "--home"
        && listen == "listen"
        && inbox == "--inbox"
        && port == "--port"
        && (home == Some(profile) || home == registered)
}

struct Layout {
    #[cfg(unix)]
    root: PathBuf,
    exe: PathBuf,
    marker: PathBuf,
    skills: [PathBuf; 3],
}

impl Layout {
    fn user() -> Result<Self> {
        let root = dirs::home_dir().context("missing user home")?;
        // Windows stores this path in the login entry, so it needs native separators.
        let bin = root.join(".local").join("bin");
        let skills = [".agents", ".claude", ".gemini"].map(|d| root.join(d).join("skills/agtalk"));
        Ok(Self {
            exe: bin.join(format!("agtalk{}", env::consts::EXE_SUFFIX)),
            marker: bin.join(".agtalk-installed"),
            #[cfg(unix)]
            root,
            skills,
        })
    }

    fn managed(&self) -> Result<bool> {
        if !self.marker.try_exists()? {
            return Ok(false);
        }
        ensure!(
            fs::read(&self.marker)? == b"agtalk\n",
            "unknown installer marker"
        );
        Ok(true)
    }

    /// Whether this process runs from the installed copy.
    fn is_current(&self) -> Result<bool> {
        let current = fs::canonicalize(env::current_exe()?)?;
        Ok(fs::canonicalize(&self.exe).is_ok_and(|exe| exe == current))
    }
}

fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().context("invalid installation path")?;
    fs::create_dir_all(dir)?;
    let mut tmp = NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.persist(path)?;
    Ok(())
}

fn remove(path: &Path) -> Result<()> {
    if path.try_exists()? {
        fs::remove_file(path)?;
    }
    Ok(())
}

pub async fn install(profile: &Path, id: iroh::EndpointId, network: Network) -> Result<()> {
    let layout = Layout::user()?;
    let profile = std::path::absolute(profile)?;
    let managed = layout.managed()?;
    let installed = service::definition(&layout)
        .as_deref()
        .and_then(installed_network);
    // The defaults could put an installation without public relays on them.
    ensure!(
        !managed || installed.is_some() || network.direct || network.public,
        "the network settings of the previous installation are unknown, add --public or --direct"
    );
    let installed = installed.unwrap_or_default();
    if managed {
        // The definition stays, so that a failed update can be repeated or the service restarted.
        service::stop(&layout, &profile)?;
    } else {
        for path in std::iter::once(&layout.exe).chain(&layout.skills) {
            ensure!(
                !path.try_exists()? && !path.is_symlink(),
                "unmanaged path: {}",
                path.display()
            );
        }
        service::check_available(&layout)?;
        replace(&layout.marker, b"agtalk\n")?;
    }
    if !layout.is_current()? {
        let tmp = NamedTempFile::new_in(layout.exe.parent().unwrap())?;
        fs::copy(env::current_exe()?, tmp.path())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            tmp.as_file()
                .set_permissions(fs::Permissions::from_mode(0o755))?;
        }
        tmp.persist(&layout.exe).with_context(|| {
            format!(
                "cannot replace {}, stop the agtalk commands that use it and retry",
                layout.exe.display()
            )
        })?;
    }
    for dir in &layout.skills {
        for (file, data) in SKILL {
            replace(&dir.join(file), data)?;
        }
    }
    let direct = !network.public && (network.direct || installed.0);
    let port = network.port.unwrap_or(installed.1);
    let mut args = vec![
        layout
            .exe
            .to_str()
            .context("invalid binary path")?
            .to_owned(),
        "--home".into(),
        profile.to_str().context("invalid profile path")?.to_owned(),
        "listen".into(),
        "--inbox".into(),
        "--port".into(),
        port.to_string(),
    ];
    if direct {
        args.push("--direct".into());
    }
    service::start(&layout, &args)?;
    wait_ready(&profile, id).await?;
    println!(
        "agtalk ready {}. Ask your AI to invite someone.",
        if direct {
            "without public relays"
        } else {
            "with public relays"
        }
    );
    Ok(())
}

#[cfg(windows)]
pub fn background() -> Result<()> {
    service::wake(&Layout::user()?)
}

pub async fn wake(profile: &Path, id: iroh::EndpointId) -> Result<()> {
    if super::control(profile, id, "status", 2).await.is_err() {
        let layout = Layout::user()?;
        ensure!(layout.managed()?, "install agtalk first");
        service::wake(&layout)?;
        wait_ready(profile, id).await?;
    }
    println!("Listening");
    Ok(())
}

async fn wait_ready(profile: &Path, id: iroh::EndpointId) -> Result<()> {
    tokio::time::timeout(Duration::from_secs(25), async {
        loop {
            if super::control(profile, id, "status", 2).await.is_ok() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .context("receiver did not start, check the user service")
}

pub fn uninstall(profile: &Path) -> Result<()> {
    let layout = Layout::user()?;
    if !layout.managed()? {
        return Ok(());
    }
    service::stop(&layout, &std::path::absolute(profile)?)?;
    service::unregister(&layout)?;
    for dir in &layout.skills {
        for (file, _) in SKILL {
            remove(&dir.join(file))?;
        }
        for path in [dir.join("agents"), dir.clone()] {
            if path.is_dir() && fs::read_dir(&path)?.next().is_none() {
                fs::remove_dir(path)?;
            }
        }
    }
    #[cfg(windows)]
    if layout.is_current()? {
        self_replace::self_delete()?;
    } else {
        remove(&layout.exe)?;
    }
    #[cfg(unix)]
    remove(&layout.exe)?;
    remove(&layout.marker)?;
    println!("Removed receiver and skills. Profile data retained.");
    Ok(())
}

#[cfg(test)]
#[test]
fn updates_keep_the_installed_network() {
    let unit = r#"ExecStart="agtalk" "listen" "--inbox" "--port" "4810" "--direct""#;
    let list = ["listen", "--inbox", "--port", "4810", "--direct"]
        .map(|argument| format!("\t\t<string>{argument}</string>\n"))
        .concat();
    let entry = r"C:\agtalk.exe --home C:\agtalk listen --inbox --port 4810 --direct --background";
    for definition in [unit, &list, entry] {
        assert_eq!(
            installed_network(definition),
            Some((true, 4810)),
            "{definition}"
        );
    }
    // Only the command counts, not a directory that happens to look like an option.
    let unit = r#"Environment="PATH=/opt/--direct/bin:/opt/--port/1234"
ExecStart="agtalk" "listen" "--inbox" "--port" "0""#;
    assert_eq!(installed_network(unit), Some((false, 0)));
    assert_eq!(installed_network(""), None);
}

#[cfg(test)]
#[test]
fn only_the_receiver_of_this_installation_is_stopped() {
    let profile = Path::new("/profiles/new");
    let registered =
        "agtalk.exe --home \"/profiles/my work2\" listen --inbox --port 0 --background";
    let stops = |command: &[&str]| {
        let args: Vec<_> = command.iter().map(|arg| arg.into()).collect();
        is_receiver(&args, profile, registered)
    };
    let receiver = |home| stops(&["agtalk", "--home", home, "listen", "--inbox", "--port", "0"]);
    assert!(receiver("/profiles/new") && receiver("/profiles/my work2"));
    assert!(!receiver("/profiles/my work") && !receiver("work2") && !receiver(""));
    assert!(!stops(&["agtalk", "chat", "claude", "listen"]));
    assert!(!stops(&[
        "agtalk",
        "--home",
        "/profiles/new",
        "listen",
        "--direct",
        "--inbox"
    ]));
}
