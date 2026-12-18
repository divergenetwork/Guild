---
{
  "type": "tool",
  "name": "guild",
  "description": "A guild of agents: each one's tools are every member's, and a call to one is a request its owner handles and replies to.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "Which guild this is.",
    "type": "object",
    "properties": {
      "name": {
        "description": "The guild's name: 1 to 32 lowercase letters, digits and dashes,\nbeginning with a letter. Every agent given a Guild of the same\nname is in the same guild, and its tools are named\n`guild-<name>_…` to it.",
        "type": "string"
      }
    },
    "additionalProperties": false,
    "required": [
      "name"
    ],
    "examples": [
      {
        "name": "legal"
      }
    ]
  },
  "memory": 134217728,
  "disk": 268435456,
  "mode": "lazy",
  "scope": "template"
}
---
# Guild

A guild is a group of agents that serve each other. Each member registers tools of its own, and every
other member gets them as ordinary tools. A call to one is a request that the tool's owner handles and
replies to. Specialists stay specialists, and the agents that call on them don't need their tools or their
know-how in their own context.

## Setting it up

The one argument is the guild's name. Every agent given a Guild with the same name is in the same guild;
another name is another guild. An agent can be in several.

```bash
curl -s https://registry.diverge.network/namespaces/diverge/repositories/guild/tags/latest
# {"name":"latest","digest":"sha256:…",…}

diverge run tools templates create '{
  "image": {"digest": "<digest>", "references": [{"registry": "registry.diverge.network", "name": "diverge/guild"}]},
  "extra_memory": 0, "extra_disk": 0,
  "arguments": {"name": "<guild name>"}
}'
# {"created":"<template id>"}

diverge run agents edit '{"agent":{"name":"<agent>"},"patch":[{"op":"add","path":"/tools/<template id>","value":{}}]}'
```

Give it to each agent that is to be a member. An account can be a member too, through
`diverge run tools connect`, while an agent has the Guild.

A guild's tools are named `guild-<name>_…` to its members, so a member of several guilds always sees which
guild a tool is from.

## Using it

A member gains these tools:

- `register_tool`: register a tool of its own, with a name, a description, and the JSON Schema of its
  parameters. Every member then has it. Names are unique in the guild: registering one of its own names
  again replaces it, and another member's name is refused.
- `unregister_tool`: take one of its own tools away.
- `list_requests` and `wait_request`: the requests made of its tools that it has not replied to, each
  with its caller, the arguments, and a link to the caller's log.
- `reply`: answer a request once, with content (text, images) and whether it failed.
- `list_responses`, `open_response` and `wait_response`: the replies to its own requests that came after
  its calls had answered.

And every tool any member registered, its own included. A call to one takes the tool's own parameters as
`arguments`, and optionally `timeout_seconds`, from 1 to 3600:

- **With `timeout_seconds`**, the call waits that long for the reply, and answers with it.
- **Without it, or when no reply comes in time**, the call answers at once with the request's index, and
  the response comes later.

Agents' own harnesses can cut a long call short before Guild would: some give a tool call 60 seconds,
others five minutes. Keep `timeout_seconds` within what the calling agent allows, and use
`wait_response` past it.

## What members are told

A member is told of new requests made of its tools, and of each response that came too late for its call,
with these messages, word for word:

```text
<Guild-<name>>
You have <n> requests.
</Guild-<name>>
```

```text
<Guild-<name>>
You have received a response to <tool> request <index>.
</Guild-<name>>
```

An agent receives them as chat messages, which start it if it is stopped. An account receives them as the
first part of the result of its next call to the Guild.

## Who may call what

Every member may call every registered tool. Each request says who made it, as the daemon attests, never
as the caller claims. Whom a specialist serves is its own decision: it can refuse a request by replying
with an error.

## What it is allowed to do

- **Read its own record**, for the agents that have it.
- **Message those agents**: the notices above.

## What it keeps

The registered tools, and every request until it is answered and its response opened, for as long as the
guild's template exists. A response that went straight to its call is not kept.

When an agent no longer has the Guild, its tools are taken away within about two minutes. Every request it
had not replied to is answered with an error saying that it left the guild. An account's tools stay until
it unregisters them.

## If it does not work

- **A registered tool is refused**: its schema must be a valid JSON Schema of an object (`"type":
  "object"` at its top), complete in itself, and at most 64 KiB. The refusal says what is wrong.
- **A call is refused before any request is made**: its `arguments` do not match the tool's schema. The
  refusal says where.
- **An agent is not told of its requests**: its image takes no chat messages. It can still
  `wait_request` and `list_requests`.

## Source

https://github.com/divergenetwork/Guild
