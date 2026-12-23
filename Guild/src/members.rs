//! Who is in the guild, and what leaving does.
//!
//! The rules:
//!
//! 1. **An agent is a member while it has the Guild**, as the Guild's own
//!    record says. An account's agent is one while the Guild is attached
//!    to it, which [`held`](crate::held) watches, and leaves by the same
//!    rule 4.
//! 2. **The record is read at most once a [`SYNC`]**, beside calls.
//! 3. **An agent that owns tools and is missing from two reads in a row has
//!    left**: once is a read that may have caught a change half done.
//! 4. **Leaving takes its tools away**, with the tool list said to have
//!    changed, and **answers its unhandled requests as errors**, each to its
//!    caller as any reply is.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio::sync::Mutex;
use tokio::time::Instant;

use chrono::Utc;

use crate::builtins;
use crate::live::Event;
use crate::caller::User;
use crate::failure::Failure;
use crate::register;
use crate::server::State;
use crate::store::{self, Reply};

/// How often the record is read at most: rule 2.
pub const SYNC: Duration = Duration::from_secs(60);

/// When the record was last read, and who was missing from it then.
#[derive(Default)]
pub struct Members {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    last: Option<Instant>,
    missed: HashSet<User>,
}

/// Rules 2 to 4, beside a call: nothing where the record was read less than
/// a [`SYNC`] ago.
pub async fn sync(state: Arc<State>) {
    {
        let mut inner = state.members.inner.lock().await;
        if inner.last.is_some_and(|last| last.elapsed() < SYNC) {
            return;
        }
        inner.last = Some(Instant::now());
    }
    if let Err(failure) = synced(&state).await {
        eprintln!("members: the guild's members could not be read: {failure}");
    }
}

async fn synced(state: &Arc<State>) -> Result<(), Failure> {
    let registered = register::registered().ok_or(Failure::Unregistered)?;
    let present = state.civilization.agents(&state.client, registered).await?;
    for agent in &present {
        seen(Arc::clone(state), agent.clone()).await;
    }
    let pool = state.store.pool(&state.client).await?;
    // An account's agent is not on the Guild's record: `held` watches it.
    let owners: Vec<User> = store::owners(pool).await?.into_iter().filter(|owner| matches!(owner, User::Agent { .. })).collect();
    let gone = {
        let mut inner = state.members.inner.lock().await;
        let mut gone = Vec::new();
        for owner in owners {
            if present.contains(&owner) {
                inner.missed.remove(&owner);
            } else if inner.missed.remove(&owner) {
                gone.push(owner);
            } else {
                inner.missed.insert(owner);
            }
        }
        gone
    };
    for owner in gone {
        leave(state, &owner).await?;
    }
    Ok(())
}

/// `user` seen in the guild, for the frontend: by its name, where the
/// civilization names it and its name is not known yet.
pub async fn seen(state: Arc<State>, user: User) {
    let known = state.live.members().await.into_iter().any(|member| member.key == user.key() && member.label != crate::live::fallback(&user));
    let name = match (known, user.agent()) {
        (false, Some(agent)) => state.civilization.name(&state.client, agent).await.ok().flatten(),
        _ => None,
    };
    state.live.seen(&user, name).await;
}

/// `owner` left: rule 4.
pub async fn leave(state: &Arc<State>, owner: &User) -> Result<(), Failure> {
    let pool = state.store.pool(&state.client).await?;
    if !store::unregister_all(pool, owner).await?.is_empty() {
        state.peers.tools_changed().await;
    }
    state.live.gone(owner).await;
    state.live.say(Event::Left { at: Utc::now(), member: owner.key() }).await;
    for (index, _, tool) in store::orphaned(pool, owner).await? {
        let reply = Reply { content: vec![json!({ "type": "text", "text": format!("{owner} left the guild, so request {index} of {tool} will not be answered.") })], is_error: true };
        builtins::answer(state, owner, index, reply).await?;
    }
    Ok(())
}
