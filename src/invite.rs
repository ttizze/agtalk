use crate::{
    book::{self, State, valid_name},
    control,
    core::decide,
    link::{self, Link},
    port, send,
};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as CODE};
use iroh::{Endpoint, EndpointAddr, EndpointId};
use serde::{Deserialize, Serialize};
use std::{
    io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::time::timeout;

const PREFIX: &str = "agtalk://invite/";
const PAIR_TIMEOUT: u64 = 35;

#[derive(Debug)]
pub struct RequestGone;

impl std::fmt::Display for RequestGone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("peer no longer has this request; issue a new invitation")
    }
}

impl std::error::Error for RequestGone {}

#[derive(clap::Subcommand)]
pub enum Action {
    /// Issue a single-use invitation for this conversation.
    Invite {
        name: String,
        #[arg(long)]
        share: Option<String>,
    },
    /// Request access with an invitation read from stdin.
    Join {
        name: String,
        #[arg(long)]
        share: Option<String>,
    },
    /// List this conversation's live invitations.
    Requests,
    /// Accept the specific request after confirming its fingerprint.
    Approve { name: String, fingerprint: String },
    /// Revoke an unused invitation or decline a pending request.
    Cancel { name: String },
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[repr(i32)]
enum Stage {
    Issued = 1,
    Claimed,
    Joining,
    Approving,
}
#[derive(Serialize, Deserialize)]
pub struct Pending {
    token: [u8; 16],
    until: u64,
    link: Link,
    stage: Stage,
    pub peer: Option<EndpointId>,
    port: u16,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Packet {
    token: [u8; 16],
    accept: bool,
    port: u16,
}

fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}
fn channel(token: &[u8; 16]) -> String {
    format!("i{}", CODE.encode(&token[..8]))
}
fn fingerprint(id: EndpointId) -> String {
    id.to_string()[..12].to_owned()
}
impl Pending {
    /// Whether it can still complete. An approval that is waiting on the listener may be
    /// acknowledged shortly after its expiry.
    pub fn open(&self) -> bool {
        now().is_ok_and(|time| {
            self.until > time
                || (self.stage == Stage::Approving
                    && time.saturating_sub(self.until) < PAIR_TIMEOUT)
        })
    }
    fn check(&self, event: i32, peer: EndpointId, next: i32) -> Result<()> {
        let step: i32 = decide(
            "transition",
            (
                self.stage as i32,
                event,
                (self.peer == Some(peer)) as i32,
                now()?,
                self.until,
            ),
        )?;
        ensure!(step == next, "invalid or expired request");
        Ok(())
    }
    fn local(&self) -> Result<bool> {
        Ok(link::current()? == Some(self.link.conversation()))
    }
    fn connect(self, state: &mut State, own: EndpointId, name: String) -> Result<()> {
        let peer = self.peer.context("missing peer")?;
        let address = (self.port != 0).then(|| ([127, 0, 0, 1], self.port).into());
        self.link.connect(
            &mut state.contacts,
            own,
            name,
            channel(&self.token),
            Some((peer, address)),
        )
    }
}
impl Action {
    pub async fn run(self, home: &Path, own: EndpointId) -> Result<()> {
        let joining = matches!(self, Self::Join { .. });
        let time = now()?;

        match self {
            Self::Invite { name, share } | Self::Join { name, share } => {
                let expiry: u64 = decide("expiry", time)?;
                ensure!(valid_name(&name), "invalid contact");
                control(home, own, "status", 3).await?;
                let link = Link::capture(None, None, share)?;
                let pending = if joining {
                    let input = io::read_to_string(io::stdin())?;
                    let encoded = input
                        .trim()
                        .strip_prefix(PREFIX)
                        .context("invalid invitation")?;
                    ensure!(encoded.len() <= 80, "invalid invitation length");
                    let bytes: [u8; 58] = CODE
                        .decode(encoded)?
                        .try_into()
                        .map_err(|_| anyhow::anyhow!("invalid invitation length"))?;
                    let peer = EndpointId::from_bytes(bytes[..32].try_into()?)?;
                    let until = u64::from_be_bytes(bytes[48..56].try_into()?);
                    ensure!(peer != own && time < until, "invalid or expired invitation");
                    Pending {
                        token: bytes[32..48].try_into()?,
                        until: until.min(expiry),
                        link,
                        stage: Stage::Joining,
                        peer: Some(peer),
                        port: u16::from_be_bytes(bytes[56..].try_into()?),
                    }
                } else {
                    Pending {
                        token: rand::random(),
                        until: expiry,
                        link,
                        stage: Stage::Issued,
                        peer: None,
                        port: 0,
                    }
                };
                let token = pending.token;
                book::update(home, |s| {
                    s.pending.retain(|_, p| p.open());
                    ensure!(
                        !s.pending.contains_key(&name)
                            && !s.pending.values().any(|p| p.token == pending.token),
                        "request already pending"
                    );
                    ensure!(
                        !s.contacts.contains_key(&name),
                        "already connected, use link"
                    );
                    if let Some(id) = pending.peer {
                        ensure!(
                            !s.contacts.values().any(|c| c.id == id),
                            "already connected"
                        );
                    }
                    s.pending.insert(name.clone(), pending);
                    Ok(())
                })?;
                if joining {
                    control(home, own, &format!("pair {name}"), PAIR_TIMEOUT)
                        .await
                        .context("request not confirmed; check requests or cancel")?;
                    println!("Waiting for approval. Fingerprint {}", fingerprint(own));
                } else {
                    let mut bytes = own.as_bytes().to_vec();
                    bytes.extend(token);
                    bytes.extend(expiry.to_be_bytes());
                    bytes.extend(port(home)?.to_be_bytes());
                    println!("{PREFIX}{}", CODE.encode(bytes));
                }
            }
            Self::Requests => {
                for (name, p) in book::load(home)?.pending {
                    if p.until > time && p.local()? {
                        println!(
                            "{name} {:?} {} expires {}",
                            p.stage,
                            p.peer.map(fingerprint).unwrap_or_default(),
                            p.until
                        );
                    }
                }
            }
            Self::Cancel { name } => book::update(home, |s| {
                let p = s.pending.remove(&name).context("unknown request")?;
                ensure!(
                    p.local()? && p.stage != Stage::Approving,
                    "wrong session or approval already sent"
                );
                Ok(())
            })?,
            Self::Approve {
                name,
                fingerprint: expected,
            } => {
                let (token, peer) = book::update(home, |s| {
                    let p = s.pending.get_mut(&name).context("unknown request")?;
                    let id = p.peer.context("no claim yet")?;
                    ensure!(
                        !s.contacts.contains_key(&name) && !s.contacts.values().any(|c| c.id == id),
                        "contact already exists"
                    );
                    ensure!(
                        p.local()? && fingerprint(id) == expected,
                        "wrong session or fingerprint"
                    );
                    p.check(2, id, Stage::Approving as i32)?;
                    p.stage = Stage::Approving;
                    Ok((p.token, id))
                })?;
                let receipt = control(home, own, &format!("pair {name}"), PAIR_TIMEOUT).await;
                if receipt.as_ref().is_err_and(|e| !e.is::<RequestGone>()) {
                    return receipt
                        .context("approval not confirmed; retry approve when peer is online");
                }
                book::update(home, |s| {
                    let p = s.pending.remove(&name).context("unknown request")?;
                    ensure!(p.token == token, "request changed");
                    if receipt.is_err() {
                        return p.check(5, peer, 6);
                    }
                    p.check(4, peer, 5)?;
                    p.connect(s, own, name)
                })?;
                // Commit removal before reporting the negative receipt to the caller.
                receipt?;
                println!("Connected");
            }
        }
        Ok(())
    }
}

pub async fn forward(home: &Path, ep: &Endpoint, direct: bool, name: &str) -> Result<()> {
    let state = book::load(home)?;
    let p = state.pending.get(name).context("unknown request")?;
    ensure!(
        p.until > now()? && matches!(p.stage, Stage::Joining | Stage::Approving),
        "invalid request"
    );
    let mut addr = EndpointAddr::new(p.peer.context("missing peer")?);
    if direct {
        addr = addr.with_ip_addr(([127, 0, 0, 1], p.port).into());
    }
    let msg = Packet {
        token: p.token,
        accept: p.stage == Stage::Approving,
        port: if direct { port(home)? } else { 0 },
    };
    send(ep, addr, &format!("pair {}", serde_json::to_string(&msg)?)).await
}

/// Tells the conversation that owns an invitation what happened to it.
#[derive(Clone)]
pub struct Notice {
    name: String,
    pub link: Link,
    text: String,
    token: [u8; 16],
    connected: bool,
}

impl Notice {
    /// The request may have ended while other work was running.
    fn outdated(&self, home: &Path) -> Result<bool> {
        let state = book::load(home)?;
        Ok(if self.connected {
            let contact = state.contacts.get(&self.name);
            !contact.is_some_and(|c| c.links.contains_key(&channel(&self.token)))
        } else {
            let request = state.pending.get(&self.name);
            !request.is_some_and(|p| p.token == self.token && p.stage == Stage::Claimed && p.open())
        })
    }
    pub async fn run(self, home: PathBuf) {
        if self.outdated(&home).unwrap_or_default() {
            return;
        }
        let turn = self.link.dispatch(&self.name, &self.text, false);
        if !matches!(timeout(Duration::from_secs(90), turn).await, Ok(Ok(_))) {
            self.save(&home).await;
        }
    }
    pub async fn save(&self, home: &Path) {
        let inbox = crate::Target::Inbox(home.join("inbox"));
        if let Err(e) = inbox.deliver(&self.name, &self.text).await {
            eprintln!("Could not save a notice: {e}");
        }
    }
}

pub fn receive(
    home: &Path,
    own: EndpointId,
    peer: EndpointId,
    direct: bool,
    body: &str,
) -> Result<Option<Notice>> {
    let packet: Packet =
        serde_json::from_str(body).map_err(|_| anyhow::anyhow!("invalid invitation"))?;
    ensure!(peer != own, "invalid request");
    book::update(home, |s| {
        let Some((name, p)) = s.pending.iter_mut().find(|(_, p)| p.token == packet.token) else {
            // A lost acknowledgement may cause the same authenticated approval to arrive twice.
            ensure!(packet.accept, "unknown invitation");
            if !s
                .contacts
                .values()
                .any(|c| c.id == peer && c.links.contains_key(&channel(&packet.token)))
            {
                return Err(RequestGone.into());
            }
            return Ok(None);
        };
        let name = name.clone();
        let link = p.link.clone();
        let text = if packet.accept {
            p.check(3, peer, 5)?;
            let mut p = s.pending.remove(&name).unwrap();
            if !direct {
                p.port = 0;
            }
            p.connect(s, own, name.clone())?;
            format!("[agtalk] {name} is now connected. Inform the local user. No reply needed.")
        } else {
            p.check(1, peer, Stage::Claimed as i32)?;
            if p.stage == Stage::Claimed {
                return Ok(None);
            }
            ensure!(
                !s.contacts.values().any(|c| c.id == peer),
                "already connected"
            );
            p.stage = Stage::Claimed;
            p.peer = Some(peer);
            p.port = if direct { packet.port } else { 0 };
            format!(
                "[agtalk] Connection request for invitation {name}. Fingerprint {}. Identity is unverified. Ask the local user to confirm before approving. Never approve automatically.",
                fingerprint(peer)
            )
        };
        Ok(Some(Notice {
            name,
            link,
            text,
            token: packet.token,
            connected: packet.accept,
        }))
    })
}
