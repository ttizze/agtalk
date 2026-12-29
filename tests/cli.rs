use std::{
    fs,
    net::UdpSocket,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use tempfile::TempDir;
const BIN: &str = env!("CARGO_BIN_EXE_agtalk");
/// T3 gives imported threads an ID of this form.
#[cfg(unix)]
const GUEST: &str = "thread:import:0f1e%3A2d";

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
    /// Scripts in the device directory stand in for agent CLIs.
    fn cli(&self) -> Command {
        let mut c = Command::new(BIN);
        for name in [
            "T3CODE_THREAD_ID",
            "CLAUDE_SESSION_ID",
            "CLAUDE_CODE_SESSION_ID",
            "GEMINI_SESSION_ID",
            "CODEX_THREAD_ID",
        ] {
            c.env_remove(name);
        }
        let path = [self.dir.path(), Path::new("/usr/bin"), Path::new("/bin")];
        c.arg("--home")
            .arg(self.dir.path())
            .current_dir(self.dir.path())
            .env("PATH", std::env::join_paths(path).unwrap())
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
#[cfg(unix)]
impl Device {
    fn thread(&self, id: &str) -> Command {
        let mut c = self.cli();
        c.env("T3CODE_THREAD_ID", id);
        c
    }
    fn script(&self, file: &str, body: &str) {
        use std::os::unix::fs::PermissionsExt;
        let path = self.dir.path().join(file);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.dir.path().join(file)).unwrap()
    }
    fn wait(&self, file: &str, needle: &str) -> String {
        for _ in 0..300 {
            if let Ok(text) = fs::read_to_string(self.dir.path().join(file))
                && text.contains(needle)
            {
                return text;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("missing {needle} in {file}");
    }
    fn join(&self, code: &str) -> bool {
        use std::io::Write;
        let mut child = self
            .thread(GUEST)
            .args(["join", "alice"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(code.as_bytes()).unwrap();
        drop(stdin);
        child.wait().unwrap().success()
    }
}
fn success(cmd: &mut Command) -> String {
    let o = cmd.output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout).unwrap().trim().into()
}
fn rejected(cmd: &mut Command) -> String {
    let o = cmd.output().unwrap();
    assert!(!o.status.success());
    String::from_utf8(o.stderr).unwrap()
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

#[test]
fn a_killed_listener_is_reported_quickly() {
    let [a, b] = devices();
    a.ok(&["add", "bob", &b.address()]);
    drop(a.start());
    assert!(a.dir.path().join("port").exists());
    let started = Instant::now();
    let error = rejected(a.cli().args(["send", "bob", "hello"]));
    assert!(error.contains("listener is not running"), "{error}");
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[cfg(unix)]
#[test]
fn replies_follow_the_origin_across_restarts() {
    use std::os::unix::fs::MetadataExt;
    let [a, b] = devices();
    for device in [&a, &b] {
        device.script(
            "mock",
            r#"
[ "$1 $2 $4" = 'thread send -' ] || exit 1
echo "$AGTALK_FROM" > "$3"
cat >> "$3"
"#,
        );
    }
    let first = a.start();
    let _second = b.start();
    success(a.thread("main").args(["add", "bob", &b.address()]));
    b.ok(&["add", "alice", &a.address()]);
    success(b.thread("backend").args(["bind", "alice"]));
    let ask = |thread: &str| {
        success(a.thread(thread).args(["send", "bob", "仕様は？"]));
        let received = b.read("backend");
        assert!(received.starts_with("alice\n"));
        assert!(!received.contains(thread));
        reply_token(&received)
    };
    let t1 = ask("project-one");
    let t2 = ask("project-two");
    assert_ne!(t1, t2);
    // Repeating a known route must not cost a synced rewrite of the contact list.
    let contacts = a.dir.path().join("contacts.json");
    let saved = fs::metadata(&contacts).unwrap().ino();
    assert_eq!(ask("project-one"), t1);
    assert_eq!(fs::metadata(contacts).unwrap().ino(), saved);
    drop(first);
    fs::remove_file(a.dir.path().join("port")).unwrap();
    let _again = a.start();
    for (token, target) in [(&t2, "project-two"), (&t1, "project-one")] {
        b.ok(&["send", "alice", "--reply-to", token, target]);
        assert!(a.read(target).ends_with(target));
    }
    rejected(
        b.cli()
            .args(["send", "alice", "--reply-to", &"0".repeat(32), "blocked"]),
    );
    assert!(!a.dir.path().join("main").exists());
    b.ok(&["send", "alice", "new"]);
    assert!(a.read("main").ends_with("new"));
}
#[cfg(unix)]
fn reply_token(received: &str) -> String {
    let (_, rest) = received.split_once("--reply-to ").unwrap();
    rest.split_whitespace().next().unwrap().to_owned()
}

#[cfg(unix)]
#[test]
fn standalone_recipient_can_reply_to_t3() {
    let [t3, standalone] = devices();
    t3.script("mock", r#"[ "$3" = source ] && cat > delivered"#);
    let _b = standalone.start();
    t3.ok(&["add", "田中", &standalone.address()]);
    standalone.ok(&["add", "alice", &t3.address()]);
    // Only a delivered message decides where the contact's own messages arrive.
    let elsewhere = |text: &str| rejected(t3.thread("elsewhere").args(["send", "田中", text]));
    elsewhere("while the listener is stopped");
    let _a = t3.start();
    elsewhere(" ");
    assert!(t3.ok(&["contacts"]).ends_with("unbound"));
    success(t3.thread("source").args(["send", "田中", "届きましたか？"]));
    let inbox = standalone.ok(&["inbox"]);
    assert!(inbox.ends_with("届きましたか？"));
    let token = reply_token(&inbox);
    standalone.ok(&["send", "alice", "--reply-to", &token, "届きました"]);
    assert!(t3.read("delivered").ends_with("届きました"));
}

#[cfg(unix)]
#[test]
fn standalone_chat_pushes_into_each_agent_without_user_input() {
    use std::{
        io::{BufRead, BufReader, Write},
        sync::mpsc,
    };
    let [a, b] = devices();
    let _first = a.start();
    let _second = b.start();
    a.ok(&["add", "bob", &b.address()]);
    b.ok(&["add", "alice", &a.address()]);
    for agent in ["claude", "codex", "gemini"] {
        b.script(
            agent,
            r#"
[ -z "$T3CODE_THREAD_ID$CLAUDE_CODE_SESSION_ID$GEMINI_SESSION_ID$CODEX_THREAD_ID" ] || exit 6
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
        );
        let mut chat = Running(
            b.thread("outer")
                .env("CLAUDE_CODE_SESSION_ID", "outer")
                .env("GEMINI_SESSION_ID", "outer")
                .env("CODEX_THREAD_ID", "outer")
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
fn a_busy_chat_keeps_what_it_accepted_and_only_its_own_contact() {
    use std::io::{BufRead, BufReader};
    let [a, b] = devices();
    b.script("mock", r#"cat >> "$3""#);
    b.script(
        "claude",
        r#"
while [ -e "$0" ] && [ ! -e release ]; do sleep 0.02; done
cat >> heard
echo '{"session_id":"saved","result":"done"}'
"#,
    );
    let _first = a.start();
    let _second = b.start();
    a.ok(&["add", "bob", &b.address()]);
    b.ok(&["add", "alice", &a.address()]);
    let mut chat = Running(
        b.cli()
            .args(["chat", "claude", "alice"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let output = BufReader::new(chat.0.stdout.take().unwrap());
    let mut lines = output.lines().map_while(Result::ok);
    assert!(lines.next().unwrap().starts_with("Listening to alice"));
    let mut accepted = 0;
    let mut send = || {
        let text = format!("message {accepted}.");
        let sent = a.cli().args(["send", "bob", &text]).output().unwrap();
        accepted += sent.status.success() as usize;
        sent.status.success() && accepted < 64
    };
    while send() {}
    assert!((2..64).contains(&accepted), "{accepted}");
    fs::write(b.dir.path().join("release"), "").unwrap();
    let answers = lines.filter(|line| line == "done").take(accepted);
    assert_eq!(answers.count(), accepted);
    let heard = b.read("heard");
    assert!((0..accepted).all(|i| heard.contains(&format!("message {i}."))));
    // The same person, registered again for another conversation, is not this chat's contact.
    b.ok(&["remove", "alice"]);
    success(b.thread("fresh").args(["add", "again", &a.address()]));
    a.ok(&["send", "bob", "for the new thread"]);
    assert!(b.read("fresh").contains("for the new thread"));
}

#[cfg(unix)]
#[test]
fn persistent_links_keep_disclosure_rules_local_to_each_thread() {
    let [a, b] = devices();
    a.script("mock", r#"cat >> "$3""#);
    b.script(
        "claude",
        r#"
for last in "$@"; do :; done
text=$(cat)
echo "$text" >> "$last"
case "$text" in *broken*) echo '{"is_error":true,"result":"login expired"}'; exit 1 ;; esac
printf '{"session_id":"%s","result":"{\\"reply\\":\\"Friday\\"}"}\n' "$last"
"#,
    );
    let there = |id: &str| {
        let mut c = b.cli();
        c.env("CLAUDE_SESSION_ID", id);
        c
    };
    for (label, local, remote) in [("api", "dev", "backend"), ("sales", "biz", "contract")] {
        success(
            a.thread(local)
                .args(["link", "田中", &b.address(), "--channel", label]),
        );
        success(there(remote).args(["link", "alice", &a.address(), "--channel", label]));
    }
    success(there("backend").args(["scope", "alice", "--share", "予定日だけ。PRIVATE_RULE"]));
    assert!(success(there("backend").args(["scope", "alice"])).contains("PRIVATE_RULE"));
    assert!(success(there("contract").args(["scope", "alice"])).contains("approval required"));
    rejected(there("other").args(["scope", "alice", "--clear"]));
    rejected(there("contract").args(["scope", "alice", "--channel", "api", "--clear"]));
    rejected(b.cli().args(["chat", "claude", "alice"]));
    let _first = a.start();
    let _second = b.start();
    a.ok(&["start"]);
    success(a.thread("dev").args(["send", "田中", "when?"]));
    let response = a.wait("dev", "Friday");
    assert!(!response.contains("PRIVATE_RULE"));
    assert!(response.contains("Do not send any reply"));
    assert!(b.read("backend").contains("PRIVATE_RULE"));
    success(a.thread("biz").args(["send", "田中", "price?"]));
    let private = b.wait("contract", "price?");
    assert!(private.contains("No automatic sharing"));
    assert!(!private.contains("PRIVATE_RULE"));
    success(there("backend").args(["scope", "alice", "--clear"]));
    success(a.thread("dev").args(["send", "田中", "again?"]));
    assert!(b.wait("backend", "again?").contains("No automatic sharing"));
    assert!(!a.dir.path().join("biz").exists());
    success(a.thread("dev").args(["send", "田中", "broken"]));
    assert!(b.wait("inbox", "broken").contains("login expired"));
    success(there("contract").args(["unlink", "alice"]));
    rejected(a.thread("biz").args(["send", "田中", "blocked"]));
    assert!(success(there("backend").args(["scope", "alice"])).contains("approval required"));
}

#[cfg(unix)]
#[test]
fn a_long_turn_holds_up_only_its_own_conversation() {
    let [a, b, c] = devices();
    b.script("mock", r#"cat >> "$3""#);
    b.script(
        "claude",
        r#"
for last in "$@"; do :; done
cat >> turns
while [ -e "$0" ] && [ ! -e release ]; do sleep 0.02; done
printf '{"session_id":"%s","result":"done"}\n' "$last"
"#,
    );
    a.ok(&["add", "bob", &b.id]);
    for (label, local) in [("slow", "one"), ("quick", "two")] {
        success(
            a.thread(local)
                .args(["link", "bob", &b.address(), "--channel", label]),
        );
    }
    // Claude Code exports this variable to the commands it runs.
    let busy = |args: &[&str]| success(b.cli().env("CLAUDE_CODE_SESSION_ID", "busy").args(args));
    busy(&["link", "alice", &a.address(), "--channel", "slow"]);
    success(
        b.thread("idle")
            .args(["link", "alice", &a.address(), "--channel", "quick"]),
    );
    let _first = a.start();
    let _second = b.start();
    let _third = c.start();
    success(a.thread("one").args(["send", "bob", "first"]));
    b.wait("turns", "first");
    success(a.thread("one").args(["send", "bob", "second"]));
    success(a.thread("two").args(["send", "bob", "hello"]));
    b.wait("idle", "hello");
    assert!(!b.read("turns").contains("second"));
    // A request that is cancelled before its turn comes is not announced any more.
    assert!(c.join(&busy(&["invite", "carol"])));
    busy(&["cancel", "carol"]);
    success(c.thread(GUEST).args(["cancel", "alice"]));
    // While the queue is full, announcements wait in the inbox.
    let third = || a.thread("one").args(["send", "bob", "third"]).output();
    while third().unwrap().status.success() {}
    assert!(c.join(&busy(&["invite", "dave"])));
    b.wait("inbox", "invitation dave");
    fs::write(b.dir.path().join("release"), "").unwrap();
    let turns = b.wait("turns", "third");
    assert!(turns.contains("second") && !turns.contains("Connection request"));
}

#[cfg(unix)]
#[test]
fn links_resume_after_restart_and_replies_do_not_trigger_loops() {
    let [a, b] = devices();
    a.script(
        "codex",
        r#"
[ "$1 $2 $3 $4 $5" = 'queue --thread coding --resume --message' ] || exit 2
printf '%s' "$6" >> queued
"#,
    );
    b.script(
        "gemini",
        r#"
for last in "$@"; do :; done
[ "$last" = "design" ] || exit 2
cat >> prompt
echo '{"session_id":"design","response":"{\"reply\":\"approved summary\"}"}'
"#,
    );
    let listener = a.start();
    let _second = b.start();
    // Claude Code started both agents, so they inherited its session.
    let nested = |d: &Device, name: &str, session: &str| {
        let mut c = d.cli();
        c.env("CLAUDE_CODE_SESSION_ID", "outer").env(name, session);
        c
    };
    success(nested(&a, "CODEX_THREAD_ID", "coding").args([
        "link",
        "bob",
        &b.address(),
        "--share",
        "never expose keys",
    ]));
    success(nested(&b, "GEMINI_SESSION_ID", "design").args([
        "link",
        "alice",
        &a.address(),
        "--share",
        "share summary",
    ]));
    drop(listener);
    fs::remove_file(a.dir.path().join("port")).unwrap();
    let _restarted = a.start();
    a.ok(&["send", "bob", "hello"]);
    let received = a.wait("queued", "approved summary");
    assert!(received.contains("Do not send any reply"));
    assert!(!received.contains("share summary"));
    assert!(!b.read("prompt").contains("never expose keys"));
}

#[cfg(unix)]
#[test]
fn invite_binds_only_after_local_approval() {
    let [a, b, c] = devices();
    for d in [&a, &b, &c] {
        d.script(
            "mock",
            r#"
text=$(cat)
case "$text" in *"now connected"*) sleep 0.3 ;; esac
echo "$text" >> "$3"
"#,
        );
    }
    let first = a.start();
    let _second = b.start();
    let _third = c.start();
    let run = |d: &Device, session: &str, args: &[&str]| success(d.thread(session).args(args));
    let code = run(
        &a,
        "owner",
        &["invite", "bob", "--share", "release dates only"],
    );
    assert!(b.join(&code));
    assert!(!c.join(&code));
    run(&c, GUEST, &["cancel", "alice"]);
    rejected(b.cli().args(["add", "someone", &a.address()]));
    assert!(a.ok(&["contacts"]).is_empty() && b.ok(&["contacts"]).is_empty());
    rejected(b.cli().args(["send", "alice", "premature"]));
    let fp = &b.id[..12];
    let approve = ["approve", "bob", fp];
    rejected(a.thread("elsewhere").args(approve));
    rejected(a.thread("owner").args(["approve", "bob", &c.id[..12]]));
    drop(first);
    let _again = a.start();
    assert!(run(&a, "owner", &["requests"]).contains(fp));
    assert!(run(&a, "other", &["requests"]).is_empty());
    run(&a, "owner", &approve);
    assert!(!c.join(&code));
    assert!(run(&a, "owner", &["requests"]).is_empty());
    assert!(run(&a, "owner", &["scope", "bob"]).contains("release dates only"));
    assert!(run(&b, GUEST, &["scope", "alice"]).contains("approval required"));
    run(&b, GUEST, &["send", "alice", "test after approval"]);
    run(&a, "owner", &["send", "bob", "confirmed", "--answer"]);
    let owner = a.wait("owner", "test after approval");
    let guest = b.wait(GUEST, "confirmed");
    assert!(!owner.contains(&code) && !guest.contains(&code));
    assert!(!guest.contains("release dates only"));
    let (before, _) = guest.split_once("confirmed").unwrap();
    assert!(before.contains("now connected"));
    run(&c, GUEST, &["cancel", "alice"]);
    let revoked = run(&a, "owner", &["invite", "carol"]);
    run(&a, "owner", &["cancel", "carol"]);
    assert!(!c.join(&revoked));
}

#[cfg(unix)]
#[test]
fn reissue_after_guest_cancelled_before_approval() {
    let [a, b] = devices();
    let issuer = a.start();
    let _guest = b.start();
    let owner = || a.thread("owner");
    let approve = ["approve", "bob", &b.id[..12]];
    let code = success(owner().args(["invite", "bob"]));
    assert!(b.join(&code));
    success(b.thread(GUEST).args(["cancel", "alice"]));
    assert!(rejected(owner().args(approve)).contains("issue a new invitation"));
    assert!(a.ok(&["contacts"]).is_empty() && b.ok(&["contacts"]).is_empty());
    assert!(success(owner().arg("requests")).is_empty());
    let fresh = success(owner().args(["invite", "bob"]));
    assert_ne!(fresh, code);
    assert!(b.join(&fresh));
    // An unavailable listener is not evidence that the guest withdrew.
    drop(issuer);
    fs::remove_file(a.dir.path().join("port")).unwrap();
    rejected(owner().args(approve));
    assert!(success(owner().arg("requests")).contains("bob Approving"));
    let _restarted = a.start();
    success(owner().args(approve));
    assert!(a.ok(&["contacts"]).contains(&b.id));
    assert!(b.ok(&["contacts"]).contains(&a.id));
}
