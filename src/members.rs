//! Who is in the guild, and what leaving does.
//!
//! The rules:
//!
//! 1. **An agent is a member while it has the Guild**, as the Guild's own
//!    record says.
//! 2. **The record is read at most once a [`SYNC`]**, beside calls and when
//!    the page is opened. It says each member's name too.
//!    Where the authorizer refuses it, it is not asked for again while this
//!    container runs: nobody is then seen to leave. Any other failure is
//!    tried again.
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

/// When the record was last read, who was missing from it then, and
/// whether the authorizer refused it.
#[derive(Default)]
pub struct Members {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    last: Option<Instant>,
    missed: HashSet<User>,
    refused: bool,
}

/// Rules 2 to 4: nothing where the record was read less than
/// a [`SYNC`] ago.
pub async fn sync(state: Arc<State>) {
    {
        let mut inner = state.members.inner.lock().await;
        if inner.refused || inner.last.is_some_and(|last| last.elapsed() < SYNC) {
            return;
        }
        inner.last = Some(Instant::now());
    }
    let Err(failure) = synced(&state).await else { return };
    if let Failure::Unauthorized(why) = &failure {
        state.members.inner.lock().await.refused = true;
        eprintln!("members: {why}. It is not asked again until the Guild next starts, and nobody is seen to leave until then");
        return;
    }
    eprintln!("members: the guild's members could not be read: {failure}");
}

async fn synced(state: &Arc<State>) -> Result<(), Failure> {
    let registered = register::registered().ok_or(Failure::Unregistered)?;
    let present = state.civilization.agents(&state.client, registered).await?;
    for (agent, name) in &present {
        state.live.seen(agent, name.clone()).await;
    }
    let pool = state.store.pool(&state.client).await?;
    let owners: Vec<User> = store::owners(pool).await?;
    let gone = {
        let mut inner = state.members.inner.lock().await;
        let mut gone = Vec::new();
        for owner in owners {
            if present.contains_key(&owner) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::civilization::Civilization;
    use crate::civilization::fake::Fake;

    #[tokio::test(start_paused = true)]
    async fn a_refused_record_is_not_asked_for_again_and_any_other_failure_is() {
        register::faked().await;
        let fake = Arc::new(Fake::default());
        let state = Arc::new(State { civilization: Civilization::of(fake.clone()), ..State::default() });
        // An authorizer that gave no answer has not refused.
        *fake.unread.lock().await = Some((false, "it is down".to_string()));
        for reads in 1..=3 {
            sync(state.clone()).await;
            sync(state.clone()).await;
            assert_eq!(*fake.reads.lock().await, reads, "at most once a SYNC");
            tokio::time::advance(SYNC).await;
        }
        *fake.unread.lock().await = Some((true, "not you".to_string()));
        for _ in 0..3 {
            sync(state.clone()).await;
            assert_eq!(*fake.reads.lock().await, 4);
            tokio::time::advance(SYNC).await;
        }
    }
}
