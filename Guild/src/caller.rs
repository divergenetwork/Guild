//! Who is calling, as the civilization attests it, and never as a request says of
//! itself. A member is an agent: one of this civilization's, or one an account
//! holds here with the Guild attached. An account calling for no agent of
//! its own, a tool and the public are refused.

use std::fmt;

use diverge_sdk::civilization::reference;
use diverge_sdk::shared::Identity;
use diverge_sdk::shared::mcp::attestation::{self, AccountAgent, Caller};
use rmcp::model::MetaObject;
use serde::{Deserialize, Serialize};

use crate::failure::Failure;

/// A member of the guild: an agent that has the Guild, or an agent an
/// account holds with the Guild attached.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum User {
    /// An agent of this civilization's, by its template and its index.
    Agent { template: String, index: i64 },
    /// An agent an account holds: the account, by its identity, and the
    /// agent, by the identity of the civilization it is of, and its template and
    /// index there. All of it the account's word.
    AccountAgent { issuer: String, subject: String, civilization_issuer: String, civilization_subject: String, template: String, index: i64 },
}

impl User {
    /// The user as the store keys it: whole, so two users are never one.
    pub fn key(&self) -> String {
        self.to_string()
    }

    /// The agent, as the civilization names it, where it is one of this
    /// civilization's.
    pub fn agent(&self) -> Option<reference::Agent> {
        let User::Agent { template, index } = self else { return None };
        Some(reference::Agent::TemplateIndex { template: template.clone(), index: u64::try_from(*index).ok()? })
    }

    /// An account's agent, as a user.
    pub fn account_agent(account: Identity, agent: AccountAgent) -> User {
        User::AccountAgent {
            issuer: account.issuer,
            subject: account.subject,
            civilization_issuer: agent.civilization_issuer,
            civilization_subject: agent.civilization_subject,
            template: agent.template,
            index: agent.index as i64,
        }
    }

    /// The account and the agent, where the user is an account's agent.
    pub fn held(&self) -> Option<(Identity, AccountAgent)> {
        let User::AccountAgent { issuer, subject, civilization_issuer, civilization_subject, template, index } = self else { return None };
        Some((
            Identity { issuer: issuer.clone(), subject: subject.clone() },
            AccountAgent { civilization_issuer: civilization_issuer.clone(), civilization_subject: civilization_subject.clone(), template: template.clone(), index: u64::try_from(*index).unwrap_or_default() },
        ))
    }
}

impl fmt::Display for User {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            User::Agent { template, index } => write!(f, "agent {template}#{index}"),
            User::AccountAgent { issuer, subject, civilization_issuer, civilization_subject, template, index } => {
                write!(f, "agent {template}#{index} of civilization {civilization_subject} at {civilization_issuer}, held by account {subject} at {issuer}")
            }
        }
    }
}

/// The user an MCP call is from, by its `_meta`: an agent, or an account's
/// agent over a `tools connect` for it. An account calling for no agent of
/// its own, a tool, or the public is refused.
pub fn user(meta: &MetaObject) -> Result<User, Failure> {
    match attestation::request(meta).map_err(|error| Failure::Caller(error.to_string()))? {
        Caller::Agent(agent) => Ok(User::Agent { template: agent.key.template, index: agent.key.index as i64 }),
        Caller::Client { identity, agent: Some(agent), .. } => Ok(User::account_agent(identity, agent)),
        Caller::Client { agent: None, .. } => Err(Failure::Caller("an account is calling for no agent of its own, and only agents are members of a guild: connect for an agent the account holds, with the Guild attached".to_string())),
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
        let identity = serde_json::json!({ "issuer": "https://identity.diverge.network", "subject": "ronald.civilization-b" });
        assert!(stamped(serde_json::json!({ "kind": "client", "identity": identity, "scope": "s" })).expect_err("refused").to_string().contains("an account is calling for no agent"));
        // An account's agent is a member of its own.
        let held = stamped(serde_json::json!({ "kind": "client", "identity": identity, "scope": "s", "agent": { "civilization_issuer": "https://identity.diverge.network", "civilization_subject": "ronald.civilization-b", "template": "9f2c", "index": 4 } })).expect("a member");
        let (account, agent) = held.held().expect("an account's agent");
        assert_eq!((account.subject.as_str(), agent.template.as_str(), agent.index), ("ronald.civilization-b", "9f2c", 4));
        assert!(held.agent().is_none());
        assert_ne!(held.key(), User::Agent { template: "9f2c".into(), index: 4 }.key());
        assert!(stamped(serde_json::json!({ "kind": "public", "scope": "s" })).is_err());
    }
}
