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
        let bin = root.join(".local/bin");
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

pub async fn install(profile: &Path, id: iroh::EndpointId, direct: bool, port: u16) -> Result<()> {
    let layout = Layout::user()?;
    if layout.managed()? {
        service::stop(&layout)?;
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
    let source = env::current_exe()?;
    if fs::canonicalize(&layout.exe).ok().as_ref() != Some(&source) {
        let tmp = NamedTempFile::new_in(layout.exe.parent().unwrap())?;
        fs::copy(source, tmp.path())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            tmp.as_file()
                .set_permissions(fs::Permissions::from_mode(0o755))?;
        }
        tmp.persist(&layout.exe)?;
    }
    for dir in &layout.skills {
        for (file, data) in SKILL {
            replace(&dir.join(file), data)?;
        }
    }
    let profile = std::path::absolute(profile)?;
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
    println!("agtalk ready. Ask your AI to invite someone.");
    Ok(())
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

pub fn uninstall() -> Result<()> {
    let layout = Layout::user()?;
    if !layout.managed()? {
        return Ok(());
    }
    service::stop(&layout)?;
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
    if layout.exe.try_exists()? && fs::canonicalize(&layout.exe)? == env::current_exe()? {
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
