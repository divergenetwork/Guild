//! What a registered tool is: its name, its description and its schema,
//! each checked, and the MCP tool it is served as.
//!
//! The rules:
//!
//! 1. **A name is 1 to [`NAME_MOST`] letters, digits, `_` and `-`**, and
//!    none of the Guild's own tools' ([`builtins::NAMES`]).
//! 2. **A description is 1 to [`DESCRIPTION_MOST`] characters.**
//! 3. **A schema is a valid JSON Schema of an object**: a JSON object,
//!    whose `type` is `"object"`, as MCP has a tool's `inputSchema`; valid
//!    against its own `$schema`'s meta-schema (2020-12 where it names
//!    none); one that compiles, referring to nothing outside itself; and
//!    at most [`SCHEMA_MOST`] bytes written. Nothing else is asked of it.
//! 4. **A call's `arguments` are valid against the schema**, or the call is
//!    refused, saying why, and nothing is made of it.
//! 5. **It is served wrapped**: `{"arguments": <its schema>,
//!    "timeout_seconds": 1 to 3600}`, `arguments` required. The
//!    description is the registrant's, then who serves it and how the
//!    timeout works.
//!
//! [`builtins::NAMES`]: crate::builtins::NAMES

use std::sync::Arc;

use rmcp::model::{JsonObject, Tool};
use serde_json::{Value, json};

use crate::builtins;
use crate::caller::User;
use crate::failure::{Failure, refused};

/// The longest a registered tool's name is: rule 1. Short enough that
/// `<client prefix>__guild-<guild>_<name>` stays within what model APIs
/// take as a function's name, for a usual guild's name.
pub const NAME_MOST: usize = 48;

/// The longest a registered tool's description is: rule 2.
pub const DESCRIPTION_MOST: usize = 2048;

/// The most bytes a registered schema is, written: rule 3.
pub const SCHEMA_MOST: usize = 64 * 1024;

/// The longest a call waits for its reply, and a wait for a request or a
/// response, in seconds.
pub const WAIT_MOST: u64 = 3600;

/// A name, checked: rule 1.
pub fn name(name: &str) -> Result<(), Failure> {
    let fits = (1..=NAME_MOST).contains(&name.len()) && name.chars().all(|character| character.is_ascii_alphanumeric() || character == '_' || character == '-');
    if !fits {
        return Err(refused!("a tool's name is 1 to {NAME_MOST} letters, digits, `_` and `-`, and {name:?} is not"));
    }
    if builtins::NAMES.contains(&name) {
        return Err(refused!("{name:?} is the name of one of the Guild's own tools"));
    }
    Ok(())
}

/// A description, checked: rule 2.
pub fn description(description: &str) -> Result<(), Failure> {
    let length = description.chars().count();
    if !(1..=DESCRIPTION_MOST).contains(&length) {
        return Err(refused!("a tool's description is 1 to {DESCRIPTION_MOST} characters, and this one is {length}"));
    }
    Ok(())
}

/// A schema, checked: rule 3. Its validator, for the calls (rule 4).
pub fn schema(schema: &Value) -> Result<jsonschema::Validator, Failure> {
    let Some(object) = schema.as_object() else {
        return Err(refused!("a tool's input schema is a JSON object"));
    };
    if object.get("type") != Some(&json!("object")) {
        return Err(refused!("a tool's input schema has `\"type\": \"object\"` at its top, as MCP has every tool's `inputSchema`"));
    }
    let written = serde_json::to_string(schema).map(|text| text.len()).unwrap_or(usize::MAX);
    if written > SCHEMA_MOST {
        return Err(refused!("a tool's input schema is at most {SCHEMA_MOST} bytes written, and this one is {written}"));
    }
    jsonschema::meta::validate(schema).map_err(|error| refused!("the input schema is not a valid JSON Schema: {error}"))?;
    jsonschema::validator_for(schema).map_err(|error| refused!("the input schema could not be used: {error}"))
}

/// A call's arguments, checked against its tool's schema: rule 4.
pub fn arguments(validator: &jsonschema::Validator, tool: &str, arguments: &Value) -> Result<(), Failure> {
    let errors: Vec<String> = validator.iter_errors(arguments).take(5).map(|error| format!("{} (at `{}`)", error, error.instance_path())).collect();
    if errors.is_empty() {
        return Ok(());
    }
    Err(Failure::Parameters(format!("the `arguments` are not what {tool} takes: {}", errors.join("; "))))
}

/// The MCP tool a registered tool is served as: rule 5.
pub fn served(name: &str, description: &str, schema: &Value, owner: &User) -> Tool {
    let wrapped = json!({
        "type": "object",
        "properties": {
            "arguments": schema,
            "timeout_seconds": {
                "type": "integer",
                "minimum": 1,
                "maximum": WAIT_MOST,
                "description": "How long to wait for the reply, in seconds: given, a reply within it is this call's result. Absent, the call answers with the request's index once they are told of it, and the response comes later."
            }
        },
        "required": ["arguments"],
        "additionalProperties": false
    });
    let object: JsonObject = wrapped.as_object().cloned().unwrap_or_default();
    let said = format!(
        "{description}\n\nServed in this guild by {owner}: a call is a request they handle and reply to. Put this tool's own parameters in `arguments`. \
         With `timeout_seconds`, the call waits that long for the reply and answers with it; without, or past it, the call answers with the request's index, \
         and the response comes later: `wait_response`, `list_responses`."
    );
    Tool::new(name.to_string(), said, Arc::new(object))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object() -> Value {
        json!({ "type": "object", "properties": { "question": { "type": "string" } }, "required": ["question"] })
    }

    #[test]
    fn a_name_is_plain_and_none_of_the_guilds_own() {
        assert!(name("ask_tax-lawyer2").is_ok());
        for wrong in ["", "has space", "dot.ted", &"a".repeat(49), "create_response", "register_tool"] {
            assert!(name(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn a_description_is_one_to_two_thousand_characters() {
        assert!(description("x").is_ok() && description(&"é".repeat(2048)).is_ok());
        assert!(description("").is_err() && description(&"x".repeat(2049)).is_err());
    }

    #[test]
    fn a_schema_is_a_valid_schema_of_an_object() {
        assert!(schema(&object()).is_ok());
        assert!(schema(&json!({ "type": "object" })).is_ok(), "nothing more is asked");
        assert!(schema(&json!("object")).is_err(), "not an object");
        assert!(schema(&json!({ "type": "string" })).is_err(), "not of an object");
        assert!(schema(&json!({ "type": "object", "properties": { "x": { "type": 7 } } })).is_err(), "not a valid schema");
        assert!(schema(&json!({ "type": "object", "properties": { "x": { "$ref": "https://example.com/elsewhere.json" } } })).is_err(), "refers outside itself");
        let big = json!({ "type": "object", "description": "x".repeat(SCHEMA_MOST) });
        assert!(schema(&big).is_err(), "too big");
    }

    #[test]
    fn a_calls_arguments_are_checked_against_the_schema() {
        let validator = schema(&object()).expect("a schema");
        assert!(arguments(&validator, "ask", &json!({ "question": "why?" })).is_ok());
        let refused = arguments(&validator, "ask", &json!({ "question": 7 })).expect_err("wrong").to_string();
        assert!(refused.contains("ask") && refused.contains("/question"), "{refused}");
        assert!(arguments(&validator, "ask", &json!({})).is_err());
    }

    #[test]
    fn a_tool_is_served_wrapped() {
        let owner = User::Agent { template: "t".into(), index: 1 };
        let tool = served("ask", "Answers questions.", &object(), &owner);
        assert_eq!(tool.name, "ask");
        let input = Value::Object((*tool.input_schema).clone());
        assert_eq!(input["properties"]["arguments"], object());
        assert_eq!(input["required"], json!(["arguments"]));
        assert_eq!(input["properties"]["timeout_seconds"]["maximum"], json!(3600));
        let said = tool.description.as_deref().unwrap_or_default();
        assert!(said.starts_with("Answers questions.\n\n") && said.contains("agent t#1"), "{said}");
    }
}
