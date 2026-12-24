//! The agents accounts hold with the Guild attached: members as agents are,
//! whose tools are the guild's while they are connected.
//!
//! The rules:
//!
//! 1. **Watched while the Guild runs.** The agents accounts hold with the
//!    Guild attached are listed, and the list kept open: every one, then
//!    each change, as it happens. A list that ends is opened again after
//!    [`FIRST`], and twice as long each time after, [`LAST`] at most; a
//!    list that answers is read from nothing again.
//! 2. **Each opening reads the whole list first**, and only then is it
//!    taken as the truth: each agent listed is attached, connected or
//!    not, and every one the Guild knows of that is not listed has left.
//! 3. **A member's tool is the guild's while it is connected**: listed,
//!    and called. It is hidden while it is not, and back when it is
//!    again; either way the tool list is said to have changed. Requests
//!    made of it before stay its own to answer.
//! 4. **One that is attached no more has left**, as an agent of this
//!    civilization's leaves ([`members::leave`]): its tool is taken away, and
//!    its requests answered as errors. It is attached no more when the
//!    Guild is detached from it, it is deleted, or its lease runs out.
//! 5. **A call from one proves it connected.**
//! 6. **A notice that does not reach one proves it is not**: it is
//!    hidden, and the list read again, since the list said otherwise.
//! 7. **Until the first list is whole, none is connected.**

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use diverge_sdk::civilization::endpoints::accounts::agents::list::server::response::{Agent, Frame};
use futures_util::StreamExt as _;
use tokio::sync::{Mutex, Notify};

use crate::caller::User;
use crate::members;
use crate::register;
use crate::server::State;

/// How long a list that ended waits before it is opened again: rule 1.
const FIRST: Duration = Duration::from_secs(1);

/// How long it waits at most: rule 1.
const LAST: Duration = Duration::from_secs(30);

/// The agents accounts hold with the Guild attached, each with whether it
/// is connected now; and what asks for the list to be read again.
#[derive(Default)]
pub struct Held {
    attached: Mutex<HashMap<User, bool>>,
    again: Notify,
}

impl Held {
    /// Whether `user`'s tool is the guild's now: an agent of this civilization's
    /// always, and an account's agent while it is connected (rule 3).
    pub async fn present(&self, user: &User) -> bool {
        match user {
            User::Agent { .. } => true,
            User::AccountAgent { .. } => self.attached.lock().await.get(user).copied().unwrap_or(false),
        }
    }

    /// Rules 5 and 6: `user` is connected, or is not. Whether that
    /// changed what the guild lists.
    pub async fn connected(&self, user: &User, connected: bool) -> bool {
        if !matches!(user, User::AccountAgent { .. }) {
            return false;
        }
        let mut attached = self.attached.lock().await;
        let before = attached.get(user).copied().unwrap_or(false);
        attached.insert(user.clone(), connected);
        before != connected
    }

    /// Rule 6: the list read again, from nothing.
    pub fn reread(&self) {
        self.again.notify_one();
    }
}

/// That the tool `tool` cannot be called now: its agent is not connected.
pub fn unreachable(tool: &crate::store::Registered) -> crate::failure::Failure {
    crate::failure::refused!("{} cannot be called now: its owner, {}, is not connected right now", tool.name, tool.owner)
}

/// An agent of the list, as a member: and whether it is connected to the
/// Guild of `template`.
fn member(agent: Agent, template: &str) -> (User, bool) {
    let connected = agent.tools.get(template).is_some_and(|attached| attached.connected);
    (User::account_agent(agent.identity, agent.agent), connected)
}

/// Rules 1 to 4, for as long as the Guild runs.
pub async fn watch(state: Arc<State>) {
    let registered = loop {
        if let Some(registered) = register::registered() {
            break registered;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let template = registered.template.clone();
    let mut pause = Duration::ZERO;
    loop {
        tokio::time::sleep(pause).await;
        let (mut stream, cancel) = match state.civilization.held(&state.client, &template).await {
            Ok(opened) => opened,
            Err(failure) => {
                eprintln!("held: the agents accounts hold could not be listed: {failure}");
                pause = (pause * 2).clamp(FIRST, LAST);
                continue;
            }
        };
        let mut whole: Option<HashMap<User, bool>> = Some(HashMap::new());
        let ended = loop {
            let frame = tokio::select! {
                frame = stream.next() => frame,
                () = state.held.again.notified() => break false,
            };
            match frame {
                Some(Ok(Frame::Added(agent) | Frame::Changed(agent))) => {
                    let (user, connected) = member(agent, &template);
                    match whole.as_mut() {
                        Some(listing) => {
                            listing.insert(user, connected);
                        }
                        None => seen(&state, &user, connected).await,
                    }
                }
                Some(Ok(Frame::Removed(agent))) => {
                    let (user, _) = member(agent, &template);
                    match whole.as_mut() {
                        Some(listing) => {
                            listing.remove(&user);
                        }
                        None => gone(&state, &user).await,
                    }
                }
                Some(Ok(Frame::Listed)) => {
                    if let Some(listing) = whole.take() {
                        listed(&state, listing).await;
                    }
                }
                Some(Ok(Frame::Forbidden)) => {
                    eprintln!("held: the civilization does not let the Guild list the agents accounts hold");
                    break true;
                }
                Some(Ok(Frame::Error(error))) => {
                    eprintln!("held: the list of the agents accounts hold failed: {}", error.0);
                    break true;
                }
                Some(Err(error)) => {
                    eprintln!("held: the list of the agents accounts hold broke off: {error}");
                    break true;
                }
                None => break true,
            }
        };
        let _ = cancel.cancel().await;
        pause = if ended { (pause * 2).clamp(FIRST, LAST) } else { Duration::ZERO };
    }
}

/// Rule 3: an agent listed, connected or not, said to the pages and the
/// sessions where what the guild lists changed.
async fn seen(state: &Arc<State>, user: &User, connected: bool) {
    let changed = state.held.connected(user, connected).await;
    members::seen(Arc::clone(state), user.clone()).await;
    state.live.present(user, connected).await;
    if changed && owns(state, user).await {
        state.peers.tools_changed().await;
    }
}

/// Rule 4: an agent that left.
async fn gone(state: &Arc<State>, user: &User) {
    state.held.attached.lock().await.remove(user);
    if let Err(failure) = members::leave(state, user).await {
        eprintln!("held: {user} left, and what it leaves could not be dealt with: {failure}");
    }
}

/// Rule 2: the whole list, taken as the truth.
async fn listed(state: &Arc<State>, listing: HashMap<User, bool>) {
    let before: Vec<User> = state.held.attached.lock().await.keys().cloned().collect();
    // Those the Guild kept a tool for, from before it last stopped, too.
    let owners = match state.store.pool(&state.client).await {
        Ok(pool) => crate::store::owners(pool).await.unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    for user in before.into_iter().chain(owners.into_iter().filter(|owner| matches!(owner, User::AccountAgent { .. }))) {
        if !listing.contains_key(&user) {
            gone(state, &user).await;
        }
    }
    for (user, connected) in listing {
        seen(state, &user, connected).await;
    }
}

/// Whether `user` has a tool registered.
async fn owns(state: &State, user: &User) -> bool {
    match state.store.pool(&state.client).await {
        Ok(pool) => crate::store::owners(pool).await.is_ok_and(|owners| owners.contains(user)),
        Err(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(index: i64) -> User {
        User::AccountAgent { issuer: "i".into(), subject: "ronald.civilization-b".into(), civilization_issuer: "i".into(), civilization_subject: "ronald.civilization-b".into(), template: "t".into(), index }
    }

    #[tokio::test]
    async fn an_accounts_agent_is_present_while_connected() {
        let presence = Held::default();
        let agent = User::Agent { template: "t".into(), index: 0 };
        assert!(presence.present(&agent).await, "an agent of this civilization's is always");
        assert!(!presence.present(&held(1)).await, "none is connected before the list says so");
        assert!(presence.connected(&held(1), true).await);
        assert!(presence.present(&held(1)).await);
        assert!(!presence.connected(&held(1), true).await, "no change");
        assert!(presence.connected(&held(1), false).await);
        assert!(!presence.present(&held(1)).await);
        assert!(!presence.present(&held(2)).await, "another agent of the same account is its own");
        assert!(!presence.connected(&agent, false).await, "an agent of this civilization's is not watched");
    }

    #[test]
    fn a_listed_agent_is_connected_by_its_tool_of_the_guild() {
        let listed: Agent = serde_json::from_value(serde_json::json!({
            "identity": { "issuer": "i", "subject": "ronald.civilization-b" },
            "civilization_issuer": "i", "civilization_subject": "ronald.civilization-b", "template": "t", "index": 1,
            "tools": { "guild": { "connected": true }, "other": { "connected": false } },
            "expires": "2026-12-30T00:00:00Z", "created": "2026-12-23T00:00:00Z",
            "creator": { "type": "client", "identity": { "issuer": "i", "subject": "ronald.civilization-b" } }
        }))
        .expect("an agent");
        assert_eq!(member(listed.clone(), "guild"), (held(1), true));
        assert_eq!(member(listed, "other"), (held(1), false));
    }
}
