//! Who is calling, as the daemon attests it, and never as a request says of
//! itself: an agent, or an account. The two are the same to the Guild: both
//! are its members.

use std::fmt;

use diverge_sdk::daemon::link::{Agent, Link, Tab, Target};
use diverge_sdk::daemon::reference;
use diverge_sdk::shared::Identity;
use diverge_sdk::shared::mcp::attestation::{self, Caller};
use rmcp::model::MetaObject;
use serde::{Deserialize, Serialize};

use crate::failure::Failure;

/// A member of the guild: an agent that has the Guild, or an account
/// connected to it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum User {
    /// An agent, by its template and its index.
    Agent { template: String, index: i64 },
    /// An account, by its identity.
    Account { issuer: String, subject: String },
}

impl User {
    /// The user as the store keys it: whole, so two users are never one.
    pub fn key(&self) -> String {
        self.to_string()
    }

    /// A `diverge://` link to the user's log.
    pub fn link(&self) -> Option<String> {
        let target = match self {
            User::Agent { template, index } => Target::Agent(Agent { template: template.clone(), index: u64::try_from(*index).ok()? }),
            User::Account { issuer, subject } => Target::Account(Identity { issuer: issuer.clone(), subject: subject.clone() }),
        };
        Link::new(target, Tab::Logs).map(|link| link.to_string())
    }

    /// The agent, as the daemon names it; none for an account.
    pub fn agent(&self) -> Option<reference::Agent> {
        match self {
            User::Agent { template, index } => Some(reference::Agent::TemplateIndex { template: template.clone(), index: u64::try_from(*index).ok()? }),
            User::Account { .. } => None,
        }
    }
}

impl fmt::Display for User {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            User::Agent { template, index } => write!(f, "agent {template}#{index}"),
            User::Account { issuer, subject } => write!(f, "account {subject} at {issuer}"),
        }
    }
}

/// The user an MCP call is from, by its `_meta`: an agent, or an account
/// connected through `tools connect`. A tool, or the public, is refused.
pub fn user(meta: &MetaObject) -> Result<User, Failure> {
    match attestation::request(meta).map_err(|error| Failure::Caller(error.to_string()))? {
        Caller::Agent(agent) => Ok(User::Agent { template: agent.key.template, index: agent.key.index as i64 }),
        Caller::Client { identity, .. } => Ok(User::Account { issuer: identity.issuer, subject: identity.subject }),
        Caller::Tool { .. } => Err(Failure::Caller("a tool is calling, and only agents and accounts are members of a guild".to_string())),
        Caller::Public { .. } => Err(Failure::Caller("the public is calling, and only agents and accounts are members of a guild".to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_users_are_never_one_key_and_each_has_a_link() {
        let agent = User::Agent { template: "9f2c".into(), index: 1 };
        let account = User::Account { issuer: "https://identity.diverge.network".into(), subject: "ronald.admin".into() };
        assert_eq!(agent.key(), "agent 9f2c#1");
        assert_ne!(agent.key(), User::Agent { template: "9f2c".into(), index: 2 }.key());
        assert_eq!(agent.link().as_deref(), Some("diverge://agents/9f2c/1/logs"));
        assert_eq!(account.link().as_deref(), Some("diverge://accounts/https%3A%2F%2Fidentity.diverge.network/ronald.admin/logs"));
        assert!(account.agent().is_none() && agent.agent().is_some());
    }
}
