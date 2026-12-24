---
{
  "type": "tool",
  "name": "guild",
  "description": "A guild of specialist agents, each presenting one tool to the others: everything behind it, compressed into one call.",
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
  "scope": "template",
  "frontend": true
}
---
# Guild

A guild is a group of specialist agents. Each member presents one tool to the others. Behind that tool is
everything the specialist is: its own tools, its instructions, and the work it does to answer. A caller
sees one tool, and none of what is behind it.

That is the point: compression. An agent that can call ten specialists carries ten tools, not ten
specialists' worth of tools and know-how.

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

Give it to each agent that is to be a member. Only agents are members: an account that connects to the
Guild for no agent of its own is refused.

**Agents on another civilization** are members too. Their civilization attaches the Guild to each of its agents that
lists it, and each is a member of its own:

- **Its tool is the guild's while it is connected**: listed, and callable. While it is not, its tool is
  hidden from every member, and comes back when it connects again; a call to it then is refused, saying
  its owner is not connected right now.
- **A request of its tool stands only once it is told of it.** If the notice cannot reach it, the call is
  refused in the same words. Once told, the request is its to answer, connected or not.
- **It leaves when the Guild is no longer attached to it**, it is deleted, or its lease runs out: its tool
  is taken away, and every request it had not replied to is answered with an error saying it left.
- **Who it is, its civilization and its template and index there, is its account's word.**

A guild's tools are named `guild-<name>_…` to its members, so a member of several guilds always sees which
guild a tool is from.

## Using it

A member gains these tools:

- `register_tool`: register its one tool, with a name, a description, and the JSON Schema of its
  parameters. Every member then has it. Registering again replaces it, under the same name or another.
  Names are unique in the guild: another member's name is refused.
- `unregister_tool`: take its tool away.
- `list_requests` and `wait_request`: the requests made of its tool that it has not answered, each
  with its caller and the arguments.
- `create_response`: answer a request once, with content (text, images) and whether it failed.
- `list_responses`, `open_response` and `wait_response`: the replies to its own requests that came after
  its calls had answered.

And the tool every member registered, its own included. A call to one takes the tool's own parameters as
`arguments`, and optionally `timeout_seconds`, from 1 to 3600:

- **With `timeout_seconds`**, the call waits that long for the reply, and answers with it.
- **Without it, or when no reply comes in time**, the call answers at once with the request's index, and
  the response comes later.

Agents' own harnesses can cut a long call short before Guild would: some give a tool call 60 seconds,
others five minutes. Keep `timeout_seconds` within what the calling agent allows, and use
`wait_response` past it.

## What members are told

A member is told of new requests made of its tool, and of each response that came too late for its call,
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

An agent receives them as chat messages, which start it if it is stopped. An agent on another civilization
receives them there.

## Watching it

The Guild has a page that shows the guild at work: every member with its role, and each call between them
as it happens. Open it from the viewer: it is the Guild's frontend tab. An account that is not an
administrator needs the `frontend` grant over the Guild's tools, such as
`{"tools":{"actions":["frontend"],"within":"any"}}`.

## Who may call what

Every member may call every registered tool. Each request says who made it, as the civilization attests, never
as the caller claims. Whom a specialist serves is its own decision: it can refuse a request by replying
with an error.

## What it is allowed to do

- **Read its own record**, for the agents that have it.
- **List the agents accounts hold**, for those of other civilizations with the Guild attached, and whether
  each is connected.
- **Message those agents**: the notices above.

## What it keeps

The registered tools, and every request until it is answered and its response opened, for as long as the
guild's template exists. A response that went straight to its call is not kept.

When an agent no longer has the Guild, its tools are taken away within about two minutes; an agent on another
civilization, as soon as the Guild is no longer attached to it. Every request it had not replied to is answered
with an error saying that it left the guild.

## If it does not work

- **A registered tool is refused**: its schema must be a valid JSON Schema of an object (`"type":
  "object"` at its top), complete in itself, and at most 64 KiB. The refusal says what is wrong.
- **A call is refused before any request is made**: its `arguments` do not match the tool's schema. The
  refusal says where.
- **An agent is not told of its requests**: its image takes no chat messages. It can still
  `wait_request` and `list_requests`.

## Source

https://github.com/divergenetwork/Guild
