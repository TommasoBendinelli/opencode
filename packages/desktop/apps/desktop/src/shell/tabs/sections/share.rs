//! Shares the sections with the servers their sessions live on, so OpenCode's other clients (the
//! phone) list those sessions under the same names. A server keeps them in its `sidebar.sections`
//! space (`POST /api/experimental/space/write`), key `desktop`, as JSON, top to bottom:
//! `{"v":1,"sections":[{"id":"…","name":"…","sessions":["ses_…"]}]}`. Each server gets its own
//! sessions only, by their plain ids. One way: this app's sections are the original, and nothing
//! is read back.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

use opencode_kit::client::Server;
use opencode_kit::servers::ServerKey;
use serde_json::{Value, json};

use super::{Doc, GLOBAL, ROW, model};
use crate::App;

const PATH: &str = "/api/experimental/space/write";
const SPACE: &str = "sidebar.sections";
const KEY: &str = "desktop";

/// One server's writes: one at a time and in order, the newest sections replacing any that wait.
#[derive(Default)]
enum Writer {
    #[default]
    Idle,
    Sending,
    Queued(String),
}

enum Event {
    Write(String),
    Done,
}

impl Writer {
    /// The text to send now.
    fn step(&mut self, event: Event) -> Option<String> {
        match (std::mem::take(self), event) {
            (Writer::Idle, Event::Write(text)) | (Writer::Queued(text), Event::Done) => {
                *self = Writer::Sending;
                Some(text)
            }
            (Writer::Sending | Writer::Queued(_), Event::Write(text)) => {
                *self = Writer::Queued(text);
                None
            }
            (Writer::Idle | Writer::Sending, Event::Done) => None,
        }
    }
}

static WRITERS: LazyLock<Mutex<HashMap<ServerKey, Writer>>> = LazyLock::new(Mutex::default);

fn step(key: &ServerKey, event: Event) -> Option<String> {
    WRITERS.lock().unwrap_or_else(PoisonError::into_inner).entry(key.clone()).or_default().step(event)
}

/// The sections changed: every connected server gets its own.
pub(super) fn changed(s: &App, doc: &Doc) {
    if !s.persists() {
        return;
    }
    for listed in crate::servers::runtime::listed() {
        if let Some(server) = crate::servers::runtime::live_server_for_key(s, &listed.key) {
            write(&listed.key, server, text(doc, &listed.key));
        }
    }
}

/// The server checked out now answers (again): it gets the saved sections, which it may have
/// missed. Read from the store, as a launching window hasn't loaded them yet; with none ever
/// saved, the server keeps what it has.
pub fn connected(s: &App) {
    if !s.persists() {
        return;
    }
    let key = crate::servers::runtime::active(s).clone();
    let Some(saved) = crate::storage::json(GLOBAL, ROW) else { return };
    if let Some(server) = crate::servers::runtime::live_server_for_key(s, &key) {
        write(&key, server, text(&Doc::from_json(&saved), &key));
    }
}

fn write(key: &ServerKey, server: Server, text: String) {
    let Some(mut text) = step(key, Event::Write(text)) else { return };
    let writing = key.clone();
    let spawned = opencode_kit::async_task::spawn_async_background("sections-share", async move {
        loop {
            let body = json!({ "changes": [{ "space": SPACE, "key": KEY, "value": text }] });
            // Nothing to tell the person: the next change or connection sends them again, and a
            // server from before spaces (404) has no client that reads them.
            let _ = server.write("POST", PATH, Some(body)).await;
            match step(&writing, Event::Done) {
                Some(next) => text = next,
                None => break,
            }
        }
    });
    if spawned.is_err() {
        while step(key, Event::Done).is_some() {}
    }
}

/// `doc`'s sections that hold sessions of server `key`, as the space's value.
fn text(doc: &Doc, key: &ServerKey) -> String {
    let sections: Vec<Value> = doc
        .sections
        .iter()
        .filter_map(|sec| {
            let sessions: Vec<&str> = sec.members.iter().filter_map(|uid| session_on(key, uid)).collect();
            (!sessions.is_empty()).then(|| json!({ "id": sec.id, "name": sec.name, "sessions": sessions }))
        })
        .collect();
    json!({ "v": 1, "sections": sections }).to_string()
}

/// Member `uid`'s session id when it's a session of server `key` (`tabs::session_uid`).
fn session_on<'a>(key: &ServerKey, uid: &'a str) -> Option<&'a str> {
    let id = match uid.rsplit_once('~') {
        _ if !model::lasting(uid) => return None,
        Some((id, _)) if !key.is_sidecar() => id,
        None if key.is_sidecar() => uid,
        _ => return None,
    };
    crate::tabs::session_uid_eq(key, id, uid).then_some(id)
}
