use std::{
    fs,
    net::UdpSocket,
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};
use tempfile::TempDir;
const BIN: &str = env!("CARGO_BIN_EXE_agtalk");

struct Device {
    dir: TempDir,
    port: u16,
    id: String,
}
impl Device {
    fn new(port: u16) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut d = Self {
            dir,
            port,
            id: String::new(),
        };
        d.id = d.ok(&["id"]);
        d
    }
    fn cli(&self) -> Command {
        let mut c = Command::new(BIN);
        c.arg("--home")
            .arg(self.dir.path())
            .current_dir(self.dir.path())
            .env_remove("T3CODE_THREAD_ID")
            .env_remove("CODEX_THREAD_ID")
            .env_remove("CLAUDE_SESSION_ID")
            .env_remove("GEMINI_SESSION_ID")
            .env("AGTALK_T3", self.dir.path().join("mock"));
        c
    }
    fn ok(&self, args: &[&str]) -> String {
        success(self.cli().args(args))
    }
    fn address(&self) -> String {
        format!("{}@127.0.0.1:{}", self.id, self.port)
    }
    fn start(&self) -> Running {
        let mut r = Running(
            self.cli()
                .args([
                    "listen",
                    "--direct",
                    "--inbox",
                    "--port",
                    &self.port.to_string(),
                ])
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        );
        for _ in 0..300 {
            assert!(r.0.try_wait().unwrap().is_none());
            if fs::read_to_string(self.dir.path().join("port")).ok() == Some(self.port.to_string())
            {
                return r;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("listener not ready")
    }
}
fn success(cmd: &mut Command) -> String {
    let o = cmd.output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout).unwrap().trim().into()
}
fn rejected(cmd: &mut Command) {
    assert!(!cmd.output().unwrap().status.success())
}
struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn devices<const N: usize>() -> [Device; N] {
    let ports = [0; N].map(|_| UdpSocket::bind("127.0.0.1:0").unwrap());
    ports.map(|s| Device::new(s.local_addr().unwrap().port()))
}
#[test]
fn live_contacts() {
    let [a, b, c] = devices();
    assert_eq!(a.id, a.ok(&["id"]));
    let _first = a.start();
    let _second = b.start();
    let _third = c.start();
    a.ok(&["add", "田中", &b.address()]);
    c.ok(&["add", "田中", &b.address()]);
    rejected(a.cli().args(["add", "田中", &c.address()]));
    rejected(a.cli().args(["add", "bob", &b.id]));
    rejected(a.cli().args(["add", "self", &a.id]));
    rejected(a.cli().args(["send", "田中", "blocked"]));
    b.ok(&["add", "alice", &a.address()]);
    rejected(c.cli().args(["send", "田中", "blocked"]));
    rejected(a.cli().args(["send", "unknown", "blocked"]));
    rejected(a.cli().args(["send", "田中", &"x".repeat(16385)]));
    assert!(b.ok(&["inbox"]).is_empty());
    a.ok(&["send", "田中", "質問\n$(exit 1)"]);
    assert!(b.ok(&["inbox"]).ends_with("質問\n$(exit 1)"));
    b.ok(&["send", "alice", "返信"]);
    assert!(a.ok(&["inbox"]).ends_with("返信"));
    b.ok(&["remove", "alice"]);
    assert!(b.ok(&["contacts"]).is_empty());
    rejected(a.cli().args(["send", "田中", "blocked"]));
}

#[cfg(unix)]
#[test]
fn replies_follow_the_origin_across_restarts() {
    use std::os::unix::fs::PermissionsExt;
    let [a, b] = devices();
    for device in [&a, &b] {
        let path = device.dir.path().join("mock");
        fs::write(
            &path,
            r#"#!/bin/sh
[ "$1 $2 $4" = 'thread send -' ] || exit 1
echo "$AGTALK_FROM" > "$3"
cat >> "$3"
"#,
        )
        .unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let first = a.start();
    let _second = b.start();
    success(
        a.cli()
            .env("T3CODE_THREAD_ID", "main")
            .args(["add", "bob", &b.address()]),
    );
    b.ok(&["add", "alice", &a.address()]);
    success(
        b.cli()
            .env("T3CODE_THREAD_ID", "backend")
            .args(["bind", "alice"]),
    );
    let ask = |thread: &str| {
        success(
            a.cli()
                .env("T3CODE_THREAD_ID", thread)
                .args(["send", "bob", "仕様は？"]),
        );
        let received = read(b.dir.path(), "backend");
        assert!(received.starts_with("alice\n"));
        assert!(!received.contains(thread));
        received
            .split_once("--reply-to ")
            .unwrap()
            .1
            .split_whitespace()
            .next()
            .unwrap()
            .to_owned()
    };
    let t1 = ask("project-one");
    let t2 = ask("project-two");
    assert_ne!(t1, t2);
    drop(first);
    fs::remove_file(a.dir.path().join("port")).unwrap();
    let _again = a.start();
    for (token, target) in [(&t2, "project-two"), (&t1, "project-one")] {
        b.ok(&["send", "alice", "--reply-to", token, target]);
        assert!(read(a.dir.path(), target).ends_with(target));
    }
    rejected(
        b.cli()
            .args(["send", "alice", "--reply-to", &"0".repeat(32), "blocked"]),
    );
    assert!(!a.dir.path().join("main").exists());
    b.ok(&["send", "alice", "new"]);
    assert!(read(a.dir.path(), "main").ends_with("new"));
}
#[cfg(unix)]
fn read(path: &Path, file: &str) -> String {
    fs::read_to_string(path.join(file)).unwrap()
}

#[cfg(unix)]
#[test]
fn standalone_recipient_can_reply_to_t3() {
    use std::os::unix::fs::PermissionsExt;
    let [t3, standalone] = devices();
    let mock = t3.dir.path().join("mock");
    fs::write(&mock, "#!/bin/sh\n[ \"$3\" = source ] && cat > delivered\n").unwrap();
    fs::set_permissions(mock, fs::Permissions::from_mode(0o700)).unwrap();
    let _a = t3.start();
    let _b = standalone.start();
    t3.ok(&["add", "田中", &standalone.address()]);
    standalone.ok(&["add", "alice", &t3.address()]);
    success(
        t3.cli()
            .env("T3CODE_THREAD_ID", "source")
            .args(["send", "田中", "届きましたか？"]),
    );
    let inbox = standalone.ok(&["inbox"]);
    assert!(inbox.ends_with("届きましたか？"));
    let token = inbox
        .split_once("--reply-to ")
        .unwrap()
        .1
        .split_whitespace()
        .next()
        .unwrap();
    standalone.ok(&["send", "alice", "--reply-to", token, "届きました"]);
    assert!(read(t3.dir.path(), "delivered").ends_with("届きました"));
}

#[cfg(unix)]
#[test]
fn standalone_chat_pushes_into_each_agent_without_user_input() {
    use std::{
        io::{BufRead, BufReader, Write},
        os::unix::fs::PermissionsExt,
        sync::mpsc,
    };
    let [a, b] = devices();
    let _first = a.start();
    let _second = b.start();
    a.ok(&["add", "bob", &b.address()]);
    b.ok(&["add", "alice", &a.address()]);
    for agent in ["claude", "codex", "gemini"] {
        let path = b.dir.path().join(agent);
        fs::write(
            &path,
            r#"#!/bin/sh
text=$(cat)
case "$text" in
  *second*) case "$*" in *"resume saved"*) ;; *) exit 7;; esac ;;
  *first*) ;;
  *) exit 8 ;;
esac
case "$0" in
  *claude) echo '{"session_id":"saved","result":"received"}';;
  *codex) echo '{"type":"thread.started","thread_id":"saved"}'
         echo '{"type":"item.completed","item":{"type":"agent_message","text":"received"}}';;
  *gemini) echo '{"session_id":"saved","response":"received"}';;
esac
"#,
        )
        .unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        let mut chat = Running(
            b.cli()
                .env(
                    "PATH",
                    std::env::join_paths([b.dir.path(), Path::new("/usr/bin"), Path::new("/bin")])
                        .unwrap(),
                )
                .args(["chat", agent, "alice"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let output = chat.0.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let wait = |prefix: &str| loop {
            let line = rx.recv_timeout(Duration::from_secs(8)).unwrap();
            if line.starts_with(prefix) {
                break;
            }
        };
        wait("Listening to alice");
        for message in ["first", "second"] {
            a.ok(&["send", "bob", message]);
            wait("received");
        }
        assert!(b.ok(&["inbox"]).is_empty());
        writeln!(chat.0.stdin.as_mut().unwrap(), "/quit").unwrap();
        assert!(chat.0.wait().unwrap().success());
    }
    a.ok(&["send", "bob", "offline"]);
    assert!(b.ok(&["inbox"]).ends_with("offline"));
}

#[cfg(unix)]
#[test]
fn persistent_links_keep_disclosure_rules_local_to_each_thread() {
    use std::os::unix::fs::PermissionsExt;
    let [a, b] = devices();
    let script = |d: &Device, filename: &str, body: &str| {
        let path = d.dir.path().join(filename);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    };
    script(&a, "mock", r#"cat >> "$3""#);
    script(
        &b,
        "claude",
        r#"
for last in "$@"; do :; done
cat >> "$last"
printf '{"session_id":"%s","result":"{\\"reply\\":\\"Friday\\"}"}\n' "$last"
"#,
    );
    let here = |d: &Device, id: &str| {
        let mut c = d.cli();
        c.env("T3CODE_THREAD_ID", id);
        c
    };
    let there = |id: &str| {
        let mut c = b.cli();
        c.env("CLAUDE_SESSION_ID", id)
            .env_remove("CODEX_THREAD_ID")
            .env(
                "PATH",
                std::env::join_paths([b.dir.path(), Path::new("/usr/bin"), Path::new("/bin")])
                    .unwrap(),
            );
        c
    };
    for (label, local, remote) in [("api", "dev", "backend"), ("sales", "biz", "contract")] {
        success(here(&a, local).args(["link", "田中", &b.address(), "--channel", label]));
        success(there(remote).args(["link", "alice", &a.address(), "--channel", label]));
    }
    success(there("backend").args(["scope", "alice", "--share", "予定日だけ。PRIVATE_RULE"]));
    assert!(success(there("backend").args(["scope", "alice"])).contains("PRIVATE_RULE"));
    assert!(success(there("contract").args(["scope", "alice"])).contains("approval required"));
    rejected(there("other").args(["scope", "alice", "--clear"]));
    rejected(there("contract").args(["scope", "alice", "--channel", "api", "--clear"]));
    let _first = a.start();
    let _second = b.start();
    a.ok(&["start"]);
    let wait = |d: &Device, file: &str, needle: &str| {
        for _ in 0..300 {
            if let Ok(text) = fs::read_to_string(d.dir.path().join(file))
                && text.contains(needle)
            {
                return text;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("missing {needle} in {file}");
    };
    success(here(&a, "dev").args(["send", "田中", "when?"]));
    let response = wait(&a, "dev", "Friday");
    assert!(!response.contains("PRIVATE_RULE"));
    assert!(response.contains("Do not send any reply"));
    assert!(read(b.dir.path(), "backend").contains("PRIVATE_RULE"));
    success(here(&a, "biz").args(["send", "田中", "price?"]));
    let private = wait(&b, "contract", "price?");
    assert!(private.contains("No automatic sharing"));
    assert!(!private.contains("PRIVATE_RULE"));
    success(there("backend").args(["scope", "alice", "--clear"]));
    success(here(&a, "dev").args(["send", "田中", "again?"]));
    assert!(wait(&b, "backend", "again?").contains("No automatic sharing"));
    assert!(!a.dir.path().join("biz").exists());
    success(there("contract").args(["unlink", "alice"]));
    rejected(here(&a, "biz").args(["send", "田中", "blocked"]));
    assert!(success(there("backend").args(["scope", "alice"])).contains("approval required"));
}

#[cfg(unix)]
#[test]
fn links_resume_after_restart_and_replies_do_not_trigger_loops() {
    use std::os::unix::fs::PermissionsExt;
    let [a, b] = devices();
    let cli = |device: &Device, agent: &str, script: &str| {
        let p = device.dir.path().join(agent);
        fs::write(&p, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(p, fs::Permissions::from_mode(0o700)).unwrap();
        let mut c = device.cli();
        c.env(
            "PATH",
            std::env::join_paths([device.dir.path(), Path::new("/usr/bin"), Path::new("/bin")])
                .unwrap(),
        );
        c
    };
    let listener = a.start();
    let _second = b.start();
    success(
        cli(
            &a,
            "codex",
            r#"
[ "$1 $2 $3 $4 $5" = 'queue --thread coding --resume --message' ] || exit 2
printf '%s' "$6" >> queued
"#,
        )
        .env("CODEX_THREAD_ID", "coding")
        .args(["link", "bob", &b.address(), "--share", "never expose keys"]),
    );
    success(
        cli(
            &b,
            "gemini",
            r#"
for last in "$@"; do :; done
[ "$last" = "design" ] || exit 2
cat >> prompt
echo '{"session_id":"design","response":"{\"reply\":\"approved summary\"}"}'
"#,
        )
        .env("GEMINI_SESSION_ID", "design")
        .args(["link", "alice", &a.address(), "--share", "share summary"]),
    );
    drop(listener);
    fs::remove_file(a.dir.path().join("port")).unwrap();
    let _restarted = a.start();
    a.ok(&["send", "bob", "hello"]);
    for _ in 0..300 {
        if a.dir.path().join("queued").exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let received = read(a.dir.path(), "queued");
    assert!(received.contains("approved summary"));
    assert!(received.contains("Do not send any reply"));
    assert!(!received.contains("share summary"));
    assert!(!read(b.dir.path(), "prompt").contains("never expose keys"));
}

#[cfg(unix)]
fn join(d: &Device, code: &str) -> bool {
    use std::io::Write;
    let mut child = d
        .cli()
        .env("T3CODE_THREAD_ID", "guest")
        .args(["join", "alice"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(code.as_bytes())
        .unwrap();
    child.wait().unwrap().success()
}

#[cfg(unix)]
#[test]
fn invite_binds_only_after_local_approval() {
    use std::os::unix::fs::PermissionsExt;
    let [a, b, c] = devices();
    for d in [&a, &b, &c] {
        let mock = d.dir.path().join("mock");
        fs::write(&mock, "#!/bin/sh\ncat >> \"$3\"\n").unwrap();
        fs::set_permissions(mock, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let first = a.start();
    let _second = b.start();
    let _third = c.start();
    let run = |d: &Device, session: &str, args: &[&str]| {
        success(d.cli().env("T3CODE_THREAD_ID", session).args(args))
    };
    let code = run(
        &a,
        "owner",
        &["invite", "bob", "--share", "release dates only"],
    );
    assert!(join(&b, &code));
    assert!(!join(&c, &code));
    run(&c, "guest", &["cancel", "alice"]);
    assert!(a.ok(&["contacts"]).is_empty() && b.ok(&["contacts"]).is_empty());
    rejected(b.cli().args(["send", "alice", "premature"]));
    let fp = &b.id[..12];
    let approve = ["approve", "bob", fp];
    rejected(a.cli().env("T3CODE_THREAD_ID", "elsewhere").args(approve));
    rejected(
        a.cli()
            .env("T3CODE_THREAD_ID", "owner")
            .args(["approve", "bob", &c.id[..12]]),
    );
    drop(first);
    let _again = a.start();
    assert!(run(&a, "owner", &["requests"]).contains(fp));
    assert!(run(&a, "other", &["requests"]).is_empty());
    run(&a, "owner", &approve);
    assert!(!join(&c, &code));
    assert!(run(&a, "owner", &["requests"]).is_empty());
    assert!(run(&a, "owner", &["scope", "bob"]).contains("release dates only"));
    assert!(run(&b, "guest", &["scope", "alice"]).contains("approval required"));
    run(&b, "guest", &["send", "alice", "test after approval"]);
    run(&a, "owner", &["send", "bob", "confirmed", "--answer"]);
    for (d, file, expected) in [
        (&a, "owner", "test after approval"),
        (&b, "guest", "confirmed"),
    ] {
        let path = d.dir.path().join(file);
        for _ in 0..100 {
            if fs::read_to_string(&path)
                .unwrap_or_default()
                .contains(expected)
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let data = fs::read_to_string(path).unwrap();
        assert!(data.contains(expected));
        assert!(!data.contains(&code));
        if file == "guest" {
            assert!(!data.contains("release dates only"));
        }
    }
    run(&c, "guest", &["cancel", "alice"]);
    let revoked = run(&a, "owner", &["invite", "carol"]);
    run(&a, "owner", &["cancel", "carol"]);
    assert!(!join(&c, &revoked));
}

#[cfg(unix)]
#[test]
fn reissue_after_guest_cancelled_before_approval() {
    let [a, b] = devices();
    let _issuer = a.start();
    let _guest = b.start();
    let owner = || {
        let mut cmd = a.cli();
        cmd.env("T3CODE_THREAD_ID", "owner");
        cmd
    };
    let code = success(owner().args(["invite", "bob"]));
    assert!(join(&b, &code));
    success(
        b.cli()
            .env("T3CODE_THREAD_ID", "guest")
            .args(["cancel", "alice"]),
    );
    let failed = owner()
        .args(["approve", "bob", &b.id[..12]])
        .output()
        .unwrap();
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("issue a new invitation"));
    assert!(a.ok(&["contacts"]).is_empty() && b.ok(&["contacts"]).is_empty());
    assert!(success(owner().arg("requests")).is_empty());
    let fresh = success(owner().args(["invite", "bob"]));
    assert_ne!(fresh, code);
    assert!(join(&b, &fresh));
    // An unavailable listener is not evidence that the guest withdrew.
    drop(_issuer);
    fs::remove_file(a.dir.path().join("port")).unwrap();
    rejected(owner().args(["approve", "bob", &b.id[..12]]));
    assert!(success(owner().arg("requests")).contains("bob Approving"));
    let _restarted = a.start();
    success(owner().args(["approve", "bob", &b.id[..12]]));
    assert!(a.ok(&["contacts"]).contains(&b.id));
    assert!(b.ok(&["contacts"]).contains(&a.id));
}
