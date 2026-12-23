//! The notices: telling a member they have requests, or a response.
//!
//! The rules:
//!
//! 1. **Their words are fixed**: [`requests`] and [`response`].
//! 2. **An agent is told by a chat message**, best effort: a message that
//!    fails is said in the Guild's own output, and what it told of is
//!    listed all the same. An account's agent is told on its own civilization,
//!    over the connect its civilization holds for it.
//! 3. **Except a request of an account's agent**, which is made only once
//!    its owner has been told of it: see
//!    [`builtins::request`](crate::builtins::request).

use crate::caller::User;
use crate::server::State;

/// The words of a notice of requests: rule 1. `count` is every request the
/// member has not handled.
pub fn requests(tag: &str, count: i64) -> String {
    format!("<{tag}>\nYou have {count} requests.\n</{tag}>")
}

/// The words of a notice of a response: rule 1.
pub fn response(tag: &str, tool: &str, index: i64) -> String {
    format!("<{tag}>\nYou have received a response to {tool} request {index}.\n</{tag}>")
}

/// Tell `user` `text`: rule 2. Never fails the call it is made beside.
pub async fn tell(state: &State, user: &User, text: String) {
    if let Err(failure) = told(state, user, &text).await {
        eprintln!("notices: {user} could not be told: {failure}");
    }
}

/// Tell `user` `text`, and say whether it was told: rule 3.
pub async fn told(state: &State, user: &User, text: &str) -> Result<(), crate::failure::Failure> {
    state.civilization.message(&state.client, user, text).await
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
