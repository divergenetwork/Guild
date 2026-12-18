//! The notices: telling a member they have requests, or a response.
//!
//! The rules:
//!
//! 1. **Their words are fixed**: [`requests`] and [`response`].
//! 2. **An agent is told by a chat message**, best effort: a message that
//!    fails is said in the Guild's own output, and what it told of is
//!    listed all the same.
//! 3. **An account**, which no chat message reaches, **is owed the notice**:
//!    it is the first part of the result of its next call to the Guild.

use crate::caller::User;
use crate::server::State;
use crate::store;

/// The words of a notice of requests: rule 1. `count` is every request the
/// member has not handled.
pub fn requests(tag: &str, count: i64) -> String {
    format!("<{tag}>\nYou have {count} requests.\n</{tag}>")
}

/// The words of a notice of a response: rule 1.
pub fn response(tag: &str, tool: &str, index: i64) -> String {
    format!("<{tag}>\nYou have received a response to {tool} request {index}.\n</{tag}>")
}

/// Tell `user` `text`: rules 2 and 3. Never fails the call it is made
/// beside.
pub async fn tell(state: &State, user: &User, text: String) {
    match user.agent() {
        Some(agent) => {
            if let Err(failure) = state.daemon.message(&state.client, agent, &text).await {
                eprintln!("notices: {user} could not be told: {failure}");
            }
        }
        None => {
            let owed = async {
                let pool = state.store.pool(&state.client).await?;
                store::owe(pool, user, &text).await
            };
            if let Err(failure) = owed.await {
                eprintln!("notices: what is owed to {user} could not be kept: {failure}");
            }
        }
    }
}

/// The notices owed to `user`, taken: none for an agent. Rule 3.
pub async fn owed(state: &State, user: &User) -> Vec<String> {
    if user.agent().is_some() {
        return Vec::new();
    }
    let taken = async {
        let pool = state.store.pool(&state.client).await?;
        store::owed(pool, user).await
    };
    taken.await.unwrap_or_else(|failure| {
        eprintln!("notices: what is owed to {user} could not be read: {failure}");
        Vec::new()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_are_exactly_these() {
        assert_eq!(requests("Guild-legal", 3), "<Guild-legal>\nYou have 3 requests.\n</Guild-legal>");
        assert_eq!(response("Guild-legal", "ask_tax_lawyer", 12), "<Guild-legal>\nYou have received a response to ask_tax_lawyer request 12.\n</Guild-legal>");
    }
}
