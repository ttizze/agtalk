use crate::{FRAME_LIMIT, book, connect_local, link, send_frame};
use anyhow::{Context, Result, bail, ensure};
use iroh::{EndpointId, endpoint::Connection};
use serde_json::Value;
use std::{
    collections::HashMap,
    io::BufRead,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Mutex,
    time::Duration,
};
use tokio::{io::AsyncWriteExt, process::Command, sync::mpsc, time::timeout};

/// A contact by name and ID. One that was removed and registered again under another name does
/// not return to the chat that was opened for the old one.
type Contact = (String, EndpointId);

#[derive(Default)]
pub struct Chats(Mutex<HashMap<Contact, Connection>>);

impl Chats {
    pub fn attach(&self, contact: Contact, conn: Connection) -> Result<()> {
        let mut sessions = self.0.lock().unwrap();
        sessions.retain(|_, c| c.close_reason().is_none());
        ensure!(
            !sessions.contains_key(&contact),
            "a chat is already receiving this contact"
        );
        sessions.insert(contact, conn);
        Ok(())
    }
    pub fn active(&self, contact: &Contact) -> Option<Connection> {
        self.0
            .lock()
            .unwrap()
            .get(contact)
            .filter(|c| c.close_reason().is_none())
            .cloned()
    }
}

#[derive(
    Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, Clone, Copy, clap::ValueEnum,
)]
pub enum Agent {
    Claude,
    Codex,
    Gemini,
}

impl Agent {
    pub fn executable(self) -> Result<PathBuf> {
        let name = match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Gemini => "gemini",
        };
        let extensions: &[&str] = if cfg!(windows) {
            &[".exe", ".cmd"]
        } else {
            &[""]
        };
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .filter(|p| p.is_absolute())
            .flat_map(|p| {
                extensions
                    .iter()
                    .map(move |suffix| p.join(format!("{name}{suffix}")))
            })
            .find(|p| p.is_file())
            .with_context(|| format!("install {name} and make it available on PATH"))
    }
    fn command(self, executable: &Path, session: Option<&str>) -> Command {
        let mut c = Command::new(executable);
        match self {
            Self::Claude => {
                c.args(["-p", "--output-format", "json", "--permission-mode", "plan"]);
                if let Some(id) = session {
                    c.args(["--resume", id]);
                }
            }
            Self::Codex => {
                c.args([
                    "exec",
                    "--sandbox",
                    "read-only",
                    "--skip-git-repo-check",
                    "--json",
                ]);
                if let Some(id) = session {
                    c.args(["resume", id]);
                }
                c.arg("-");
            }
            Self::Gemini => {
                c.args([
                    "--output-format",
                    "json",
                    "--approval-mode",
                    "plan",
                    "--prompt",
                    "Respond to the message on stdin.",
                ]);
                if let Some(id) = session {
                    c.args(["--resume", id]);
                }
            }
        }
        // The agent must identify itself, not the conversation that started this process.
        for name in link::SESSIONS.iter().chain([&link::CLAUDE_CODE]) {
            c.env_remove(name);
        }
        c.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true);
        c
    }
    fn response(self, bytes: &[u8]) -> Result<(Option<String>, String)> {
        let mut session = None;
        let mut messages = Vec::new();
        for value in serde_json::Deserializer::from_slice(bytes).into_iter::<Value>() {
            let event = value?;
            let (id, text) = match self {
                Self::Claude => (event.get("session_id"), event.get("result")),
                Self::Gemini => (event.get("session_id"), event.get("response")),
                Self::Codex => (
                    event.get("thread_id"),
                    if event["type"] == "item.completed" && event["item"]["type"] == "agent_message"
                    {
                        event["item"].get("text")
                    } else {
                        None
                    },
                ),
            };
            if let Some(id) = id.and_then(Value::as_str) {
                ensure!(link::valid_session(id), "invalid session ID");
                session = Some(id.to_owned());
            }
            if let Some(text) = text.and_then(Value::as_str) {
                messages.push(text.to_owned());
            }
        }
        ensure!(!messages.is_empty(), "no assistant response");
        Ok((session, messages.join("\n")))
    }
    pub async fn turn(
        self,
        executable: &Path,
        session: Option<&str>,
        text: &str,
        project: &Path,
    ) -> Result<(Option<String>, String)> {
        let mut child = self
            .command(executable, session)
            .current_dir(project)
            .spawn()
            .context("cannot launch agent CLI")?;
        child
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .await?;
        let output = child.wait_with_output().await?;
        let response = self.response(&output.stdout);
        if !output.status.success() {
            // The agent explains itself in its answer, for example that its login has expired.
            let answer = response.map(|(_, text)| text).unwrap_or_default();
            bail!(
                "agent exited with {}. {}",
                output.status,
                answer.lines().next().unwrap_or_default()
            );
        }
        response
    }
}

async fn pump(conn: Connection, queue: mpsc::Sender<String>) -> Result<()> {
    loop {
        let (mut tx, mut rx) = conn.accept_bi().await?;
        let text = String::from_utf8(rx.read_to_end(FRAME_LIMIT).await?)?;
        // A full queue rejects this message only. The accepted ones still wait for their turn.
        let accepted = queue.try_send(text).is_ok();
        tx.write_all(if accepted { b"ok" } else { b"full" }).await?;
        tx.finish()?;
    }
}

pub async fn run(
    home: &Path,
    id: EndpointId,
    agent: Agent,
    name: String,
    mut session: Option<String>,
) -> Result<()> {
    if let Some(s) = &session {
        ensure!(link::valid_session(s), "invalid session ID");
    }
    let contacts = book::load(home)?.contacts;
    let contact = contacts.get(&name).context("unknown contact")?;
    ensure!(
        contact.links.is_empty(),
        "messages from this contact go to the linked conversation"
    );
    let executable = agent.executable()?;
    let (ep, conn) = connect_local(home, id).await?;
    let attach = format!("chat {}", contact.id);
    timeout(Duration::from_secs(5), send_frame(&conn, &attach))
        .await
        .context("no acknowledgement from listener")??;
    let (queue, mut inbox) = mpsc::channel(16);
    let local = queue.clone();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if !line.trim().is_empty() && local.blocking_send(line).is_err() {
                break;
            }
        }
    });
    println!("Listening to {name}. Type a message or /quit.");
    let turns = async {
        while let Some(text) = inbox.recv().await {
            if text == "/quit" {
                break;
            }
            println!("> {text}");
            let (next, answer) = match agent
                .turn(&executable, session.as_deref(), &text, Path::new("."))
                .await
            {
                Ok(response) => response,
                Err(e) => {
                    eprintln!("Agent failed: {e:#}");
                    continue;
                }
            };
            if let Some(next) = next {
                if session.as_ref() != Some(&next) {
                    println!("Session: {next}");
                }
                session = Some(next);
            }
            println!("{answer}");
            ensure!(
                session.is_some(),
                "no session ID, cannot continue this chat"
            );
        }
        Ok(())
    };
    let result = tokio::select! {
        result=pump(conn,queue)=>result.context("listener disconnected"),
        result=turns=>result,
        stop=tokio::signal::ctrl_c()=>stop.map_err(Into::into),
    };
    ep.close().await;
    result
}
