//! The notices: telling a member they have requests, or a response.
//!
//! The rules:
//!
//! 1. **Their words are fixed**: [`requests`] and [`response`].
//! 2. **An agent is told by a chat message**, best effort: a message that
//!    fails is said in the Guild's own output, and what it told of is
//!    listed all the same.

use crate::caller::User;
use crate::server::State;

/// Why a member is told of requests, for the authorizer.
pub const REQUESTED: &str = "Telling a member of this Guild that others have made requests of its tool";

/// Why a member is told of a response, for the authorizer.
pub const RESPONDED: &str = "Telling a member of this Guild that its request has a response";

/// The words of a notice of requests: rule 1. `count` is every request the
/// member has not handled.
pub fn requests(tag: &str, count: i64) -> String {
    format!("<{tag}>\nYou have {count} requests.\n</{tag}>")
}

/// The words of a notice of a response: rule 1.
pub fn response(tag: &str, tool: &str, index: i64) -> String {
    format!("<{tag}>\nYou have received a response to {tool} request {index}.\n</{tag}>")
}

/// Tell `user` `text`, for the reason `why`: rule 2. Never fails the call it is made
/// beside.
pub async fn tell(state: &State, user: &User, text: String, why: &str) {
    let Some(agent) = user.agent() else { return };
    if let Err(failure) = state.civilization.message(&state.client, agent, &text, why).await {
        eprintln!("notices: {user} could not be told: {failure}");
    }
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
