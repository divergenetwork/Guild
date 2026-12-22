//! Who is calling, as the daemon attests it, and never as a request says of
//! itself. Only an agent of this daemon's is a member: an account, a tool and
//! the public are refused.

use std::fmt;

use diverge_sdk::daemon::reference;
use diverge_sdk::shared::mcp::attestation::{self, Caller};
use rmcp::model::MetaObject;
use serde::{Deserialize, Serialize};

use crate::failure::Failure;

/// A member of the guild: an agent that has the Guild.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum User {
    /// An agent, by its template and its index.
    Agent { template: String, index: i64 },
}

impl User {
    /// The user as the store keys it: whole, so two users are never one.
    pub fn key(&self) -> String {
        self.to_string()
    }

    /// The agent, as the daemon names it.
    pub fn agent(&self) -> Option<reference::Agent> {
        let User::Agent { template, index } = self;
        Some(reference::Agent::TemplateIndex { template: template.clone(), index: u64::try_from(*index).ok()? })
    }
}

impl fmt::Display for User {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            User::Agent { template, index } => write!(f, "agent {template}#{index}"),
        }
    }
}

/// The user an MCP call is from, by its `_meta`: an agent. An account, a
/// tool, or the public is refused.
pub fn user(meta: &MetaObject) -> Result<User, Failure> {
    match attestation::request(meta).map_err(|error| Failure::Caller(error.to_string()))? {
        Caller::Agent(agent) => Ok(User::Agent { template: agent.key.template, index: agent.key.index as i64 }),
        Caller::Client { .. } => Err(Failure::Caller("an account is calling, and only agents are members of a guild: give the Guild to an agent".to_string())),
        Caller::Tool { .. } => Err(Failure::Caller("a tool is calling, and only agents are members of a guild".to_string())),
        Caller::Public { .. } => Err(Failure::Caller("the public is calling, and only agents are members of a guild".to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_users_are_never_one_key() {
        let agent = User::Agent { template: "9f2c".into(), index: 1 };
        assert_eq!(agent.key(), "agent 9f2c#1");
        assert_ne!(agent.key(), User::Agent { template: "9f2c".into(), index: 2 }.key());
        assert!(agent.agent().is_some());
    }

    #[test]
    fn only_an_agent_is_a_member() {
        let stamped = |caller: serde_json::Value| {
            let mut meta = MetaObject::default();
            meta.0.insert(diverge_sdk::shared::mcp::KEY.to_string(), caller);
            user(&meta)
        };
        let image = serde_json::json!({ "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000000", "references": [] });
        let agent = stamped(serde_json::json!({ "kind": "agent", "image": image, "template": "9f2c", "index": 1 })).expect("an agent");
        assert_eq!(agent, User::Agent { template: "9f2c".into(), index: 1 });
        let identity = serde_json::json!({ "issuer": "https://identity.diverge.network", "subject": "ronald.daemon-b" });
        for account in [serde_json::json!({ "kind": "client", "identity": identity, "scope": "s" }), serde_json::json!({ "kind": "client", "identity": identity, "scope": "s", "agent": { "template": "9f2c", "index": 4 } })] {
            assert!(stamped(account).expect_err("refused").to_string().contains("an account is calling"));
        }
        assert!(stamped(serde_json::json!({ "kind": "public", "scope": "s" })).is_err());
    }
}
