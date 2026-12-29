use anyhow::{Context, Result, ensure};
use iroh::{EndpointAddr, EndpointId};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    net::SocketAddr,
    path::Path,
};
use tempfile::NamedTempFile;

#[derive(Default, Serialize, Deserialize)]
pub struct State {
    #[serde(
        default,
        rename = "#invites",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub pending: BTreeMap<String, crate::invite::Pending>,
    #[serde(flatten)]
    pub contacts: Book,
}

impl State {
    /// An open invitation registers its contact once it is approved. Registering the same one by
    /// hand meanwhile would leave two competing destinations.
    pub fn ensure_not_invited(&self, name: &str, id: EndpointId) -> Result<()> {
        ensure!(
            !self
                .pending
                .iter()
                .any(|(key, p)| p.open() && (key == name || p.peer == Some(id))),
            "an invitation for this contact is open, complete or cancel it first"
        );
        Ok(())
    }
}

pub type Book = BTreeMap<String, Contact>;

#[derive(Serialize, Deserialize)]
pub struct Contact {
    pub id: EndpointId,
    #[serde(default)]
    pub links: BTreeMap<String, crate::link::Link>,
    pub address: Option<SocketAddr>,
    pub default_thread: Option<String>,
    threads: BTreeMap<String, String>,
}

pub fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && s.len() <= 128
        && s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
}

impl Contact {
    pub fn clear_legacy_routes(&mut self) {
        self.default_thread = None;
        self.threads.clear();
    }
    pub fn select(
        &self,
        channel: Option<&str>,
        current: Option<crate::link::Session>,
    ) -> Result<String> {
        let matched = current.as_ref().and_then(|session| {
            self.links
                .iter()
                .find_map(|(key, l)| (l.conversation() == *session).then_some(key.as_str()))
        });
        let route: i32 = crate::core::decide(
            "route",
            (
                current.is_some() as i32,
                matched.is_some() as i32,
                channel.is_some() as i32,
                (channel == matched) as i32,
                self.links.len() as i32,
            ),
        )?;
        let key = match route {
            1 => matched,
            2 => channel.filter(|k| self.links.contains_key(*k)),
            3 => self.links.keys().next().map(String::as_str),
            _ => None,
        };
        Ok(key
            .context("unknown or ambiguous link for this conversation")?
            .to_owned())
    }

    pub fn addr(&self, direct: bool) -> Result<EndpointAddr> {
        let addr = EndpointAddr::new(self.id);
        if let Some(ip) = self.address {
            return Ok(addr.with_ip_addr(ip));
        }
        ensure!(!direct, "direct mode needs a contact address");
        Ok(addr)
    }
    /// The token that brings an answer back to this thread.
    pub fn route(&mut self, thread: String) -> String {
        self.threads
            .entry(thread)
            .or_insert_with(|| format!("{:032x}", rand::random::<u128>()))
            .clone()
    }

    pub fn destination(&self, token: Option<&str>) -> Result<Option<&str>> {
        let Some(token) = token else {
            return Ok(self.default_thread.as_deref());
        };
        let thread = self
            .threads
            .iter()
            .find_map(|(thread, value)| (value == token).then_some(thread.as_str()))
            .context("unknown reply route")?;
        Ok(Some(thread))
    }
}

/// Parse `PUBLIC_ID` or `PUBLIC_ID@IP:PORT`.
pub fn parse(target: &str) -> Result<(EndpointId, Option<SocketAddr>)> {
    Ok(match target.split_once('@') {
        Some((id, address)) => (id.parse()?, Some(address.parse()?)),
        None => (target.parse()?, None),
    })
}

pub fn add(
    book: &mut Book,
    name: String,
    (id, address): (EndpointId, Option<SocketAddr>),
    own: EndpointId,
    thread: Option<String>,
) -> Result<()> {
    ensure!(
        valid_name(&name) && id != own,
        "invalid name or self contact"
    );
    ensure!(
        !book.contains_key(&name) && !book.values().any(|p| p.id == id),
        "name or ID already registered"
    );
    book.insert(
        name,
        Contact {
            id,
            links: BTreeMap::new(),
            address,
            default_thread: thread,
            threads: BTreeMap::new(),
        },
    );
    Ok(())
}

pub fn load(home: &Path) -> Result<State> {
    match fs::read(home.join("contacts.json")) {
        Ok(data) => Ok(serde_json::from_slice(&data)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(State::default()),
        Err(e) => Err(e.into()),
    }
}

pub fn update<T>(home: &Path, change: impl FnOnce(&mut State) -> Result<T>) -> Result<T> {
    let lock = fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(home.join("contacts.lock"))?;
    lock.lock()?;
    let mut book = load(home)?;
    let before = serde_json::to_vec_pretty(&book)?;
    let result = change(&mut book)?;
    let after = serde_json::to_vec_pretty(&book)?;
    if after != before {
        let mut tmp = NamedTempFile::new_in(home)?;
        tmp.write_all(&after)?;
        tmp.as_file().sync_all()?;
        tmp.persist(home.join("contacts.json"))?;
    }
    Ok(result)
}
