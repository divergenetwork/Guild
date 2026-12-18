//! The Guild's arguments: the guild's name. Each name is a template of
//! its own, and so a guild of its own.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The longest a guild's name is.
pub const NAME_MOST: usize = 32;

/// Which guild this is.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(title = "Arguments", example = example())]
pub struct Arguments {
    /// The guild's name: 1 to 32 lowercase letters, digits and dashes,
    /// beginning with a letter. Every agent given a Guild of the same
    /// name is in the same guild, and its tools are named
    /// `guild-<name>_…` to it.
    pub name: String,
}

fn example() -> Value {
    json!({ "name": "legal" })
}

impl Arguments {
    /// The arguments, with the name checked.
    pub fn checked(self) -> Result<Arguments, String> {
        let name = &self.name;
        let fits = (1..=NAME_MOST).contains(&name.len())
            && name.starts_with(|first: char| first.is_ascii_lowercase())
            && name.chars().all(|character| character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-');
        if !fits {
            return Err(format!("a guild's name is 1 to {NAME_MOST} lowercase letters, digits and dashes, beginning with a letter, and {name:?} is not"));
        }
        Ok(self)
    }

    /// The MCP server's name: `guild-<name>`.
    pub fn server(&self) -> String {
        format!("guild-{}", self.name)
    }

    /// The tag a notice is wrapped in: `Guild-<name>`.
    pub fn tag(&self) -> String {
        format!("Guild-{}", self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> Result<Arguments, String> {
        Arguments { name: name.to_string() }.checked()
    }

    #[test]
    fn a_name_is_lowercase_letters_digits_and_dashes() {
        assert!(named("legal").is_ok() && named("r-and-d2").is_ok() && named(&"a".repeat(32)).is_ok());
        for wrong in ["", "Legal", "2legal", "-legal", "le gal", "le_gal", &"a".repeat(33)] {
            assert!(named(wrong).is_err(), "{wrong:?}");
        }
        let legal = named("legal").expect("a name");
        assert_eq!((legal.server(), legal.tag()), ("guild-legal".to_string(), "Guild-legal".to_string()));
    }

    #[test]
    fn the_name_is_required() {
        assert!(serde_json::from_value::<Arguments>(json!({})).is_err());
        assert!(serde_json::from_value::<Arguments>(json!({ "name": "x", "other": 1 })).is_err());
        assert!(serde_json::from_value::<Arguments>(example()).expect("the example").checked().is_ok());
    }
}
