#![cfg(unix)]

use std::{fs, path::Path, process::Command};

fn cli(root: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_agtalk"));
    cmd.env("HOME", root)
        .env("USERPROFILE", root)
        .env("AGTALK_HOME", root.join("profile"))
        .current_dir(root);
    cmd
}

#[test]
fn refuse_unmanaged_files() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let dir = root.join(".claude/skills/agtalk");
    fs::create_dir_all(&dir).unwrap();
    let skill = dir.join("SKILL.md");
    fs::write(&skill, "custom").unwrap();
    let output = cli(root).args(["install", "--direct"]).output().unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unmanaged path"));
    assert!(cli(root).arg("uninstall").status().unwrap().success());
    assert_eq!(fs::read_to_string(skill).unwrap(), "custom");
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires a macOS login session without an existing agtalk agent"]
fn launchd_lifecycle() {
    use std::time::{Duration, Instant};
    let tmp = tempfile::Builder::new()
        .prefix("agtalk Test & ")
        .tempdir()
        .unwrap();
    let root = tmp.path();
    let uid = Command::new("id").arg("-u").output().unwrap();
    let job = format!(
        "gui/{}/app.agtalk.receiver",
        String::from_utf8(uid.stdout).unwrap().trim()
    );
    let loaded = || {
        Command::new("launchctl")
            .args(["print", &job])
            .output()
            .unwrap()
            .status
            .success()
    };
    assert!(!loaded(), "existing service, refusing to run");
    struct Cleanup<'a>(&'a Path);
    impl Drop for Cleanup<'_> {
        fn drop(&mut self) {
            let _ = cli(self.0).arg("uninstall").status();
        }
    }
    let _cleanup = Cleanup(root);
    let install = || {
        assert!(
            cli(root)
                .args(["install", "--direct"])
                .status()
                .unwrap()
                .success()
        )
    };
    install();
    assert!(cli(root).arg("start").status().unwrap().success());
    let binary = root.join(".local/bin/agtalk");
    let run = |action: &str| {
        Command::new(&binary)
            .env("HOME", root)
            .env("AGTALK_HOME", root.join("profile"))
            .arg(action)
            .output()
            .unwrap()
    };
    let id = run("id");
    assert!(id.status.success());
    for dir in [".agents", ".claude", ".gemini"] {
        assert_eq!(
            fs::read(root.join(dir).join("skills/agtalk/SKILL.md")).unwrap(),
            include_bytes!("../skills/agtalk/SKILL.md")
        );
    }
    assert!(
        Command::new("launchctl")
            .args(["kickstart", "-k", &job])
            .status()
            .unwrap()
            .success()
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    while !run("status").status.success() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(200));
    }
    install();
    assert!(cli(root).arg("start").status().unwrap().success());
    assert_eq!(id.stdout, run("id").stdout);
    assert!(run("uninstall").status.success());
    assert!(!binary.exists());
    assert!(!loaded());
    assert!(root.join("profile/identity").exists());
    assert!(!root.join(".agents/skills/agtalk").exists());
}
