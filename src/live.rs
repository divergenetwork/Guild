//! What happens in the guild, as it happens: for the frontend to show.
//!
//! The rules:
//!
//! 1. **An event is said once, to every page open**, as it happens: a tool
//!    registered or taken away, a request made, a response given, a member
//!    gone. A page that falls behind is told to read everything again.
//! 2. **The latest [`KEPT`] events are kept**, in memory, for a page that
//!    opens to show what just happened. A restart forgets them.
//! 3. **The members are kept as they are seen**: the agents that have the
//!    Guild, the agents accounts hold with it attached, and everyone who
//!    owns a tool; each by its name where the civilization gives one, and an
//!    account's agent with whether it is connected.

use std::collections::{BTreeMap, VecDeque};

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use tokio::sync::{Mutex, broadcast};

use crate::caller::User;

/// How many of the latest events are kept: rule 2.
pub const KEPT: usize = 100;

/// One thing that happened: rule 1.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    /// A member registered its tool, or replaced it.
    Registered { at: DateTime<Utc>, member: String, tool: String, description: String },
    /// A member took its tool away.
    Unregistered { at: DateTime<Utc>, member: String },
    /// A request was made of a member's tool.
    Requested { at: DateTime<Utc>, index: i64, caller: String, owner: String, tool: String },
    /// A request was answered: straight to its call, or as a response.
    Responded { at: DateTime<Utc>, index: i64, caller: String, owner: String, tool: String, is_error: bool, direct: bool },
    /// An agent left the guild.
    Left { at: DateTime<Utc>, member: String },
    /// An account's agent came to be connected, or stopped being so.
    Presence { at: DateTime<Utc>, member: String, connected: bool },
}

/// A member, as the page shows it: rule 3.
#[derive(Debug, Clone, Serialize)]
pub struct Member {
    /// The member's key, which every event names it by.
    pub key: String,
    /// `agent`, or `account_agent`.
    pub kind: &'static str,
    /// What to call it: its name, or its template and index, or its subject.
    pub label: String,
    /// Who it is, as the civilization names it.
    pub user: User,
    /// Whether its tool is the guild's now: always for an agent of this
    /// civilization's, and while it is connected for an account's.
    pub connected: bool,
}

/// The events and the members.
pub struct Live {
    sender: broadcast::Sender<Event>,
    kept: Mutex<VecDeque<Event>>,
    members: Mutex<BTreeMap<String, Member>>,
}

impl Default for Live {
    fn default() -> Live {
        Live { sender: broadcast::channel(256).0, kept: Mutex::new(VecDeque::new()), members: Mutex::new(BTreeMap::new()) }
    }
}

impl Live {
    /// An event, said and kept: rules 1 and 2.
    pub async fn say(&self, event: Event) {
        {
            let mut kept = self.kept.lock().await;
            if kept.len() == KEPT {
                kept.pop_front();
            }
            kept.push_back(event.clone());
        }
        let _ = self.sender.send(event);
    }

    /// Every event from now on.
    pub fn hear(&self) -> broadcast::Receiver<Event> {
        self.sender.subscribe()
    }

    /// The latest events, oldest first.
    pub async fn recent(&self) -> Vec<Event> {
        self.kept.lock().await.iter().cloned().collect()
    }

    /// A member seen, with its label where one is known: rule 3. A label
    /// known before is kept where none is given now.
    pub async fn seen(&self, user: &User, label: Option<String>) {
        let mut members = self.members.lock().await;
        let entry = members.entry(user.key()).or_insert_with(|| Member { key: user.key(), kind: kind(user), label: fallback(user), user: user.clone(), connected: matches!(user, User::Agent { .. }) });
        if let Some(label) = label {
            entry.label = label;
        }
    }

    /// An account's agent connected or not, said where that changed: rule 3.
    pub async fn present(&self, user: &User, connected: bool) {
        let changed = {
            let mut members = self.members.lock().await;
            let entry = members.entry(user.key()).or_insert_with(|| Member { key: user.key(), kind: kind(user), label: fallback(user), user: user.clone(), connected: !connected });
            let changed = entry.connected != connected;
            entry.connected = connected;
            changed
        };
        if changed {
            self.say(Event::Presence { at: Utc::now(), member: user.key(), connected }).await;
        }
    }

    /// A member gone: rule 3.
    pub async fn gone(&self, user: &User) {
        self.members.lock().await.remove(&user.key());
    }

    /// Every member seen, and whether a label is still owed for each agent.
    pub async fn members(&self) -> Vec<Member> {
        self.members.lock().await.values().cloned().collect()
    }
}

/// What kind of member `user` is.
fn kind(user: &User) -> &'static str {
    match user {
        User::Agent { .. } => "agent",
        User::AccountAgent { .. } => "account_agent",
    }
}

/// What to call `user` until its name is known.
pub fn fallback(user: &User) -> String {
    match user {
        User::Agent { template, index } => format!("{}#{index}", &template[..template.len().min(8)]),
        User::AccountAgent { civilization_subject, template, index, .. } => format!("{civilization_subject}:{}#{index}", &template[..template.len().min(8)]),
    }
}

/// An event as one frame of the stream: its kind as the event's name, and
/// the event as its data.
pub fn frame(event: &Event) -> String {
    let value = serde_json::to_value(event).unwrap_or(Value::Null);
    let name = value.get("kind").and_then(Value::as_str).unwrap_or("event").to_string();
    format!("event: {name}\ndata: {value}\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_event_is_heard_and_kept() {
        let live = Live::default();
        let mut heard = live.hear();
        live.say(Event::Left { at: Utc::now(), member: "agent t#1".into() }).await;
        assert!(matches!(heard.recv().await, Ok(Event::Left { .. })));
        assert_eq!(live.recent().await.len(), 1);
        for _ in 0..KEPT + 5 {
            live.say(Event::Unregistered { at: Utc::now(), member: "m".into() }).await;
        }
        assert_eq!(live.recent().await.len(), KEPT);
    }

    #[test]
    fn a_frame_is_named_for_its_kind() {
        let frame = frame(&Event::Requested { at: Utc::now(), index: 3, caller: "a".into(), owner: "b".into(), tool: "ask".into() });
        assert!(frame.starts_with("event: requested\ndata: {") && frame.contains("\"index\":3") && frame.ends_with("\n\n"), "{frame}");
    }

    #[tokio::test]
    async fn a_member_keeps_its_name_once_known() {
        let live = Live::default();
        let agent = User::Agent { template: "0123456789abcdef".into(), index: 2 };
        live.seen(&agent, None).await;
        assert_eq!(live.members().await[0].label, "01234567#2");
        live.seen(&agent, Some("Fred".into())).await;
        live.seen(&agent, None).await;
        assert_eq!(live.members().await[0].label, "Fred");
    }
}
