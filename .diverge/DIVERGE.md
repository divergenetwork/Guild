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
        "description": "The guild's name: 1 to 32 lowercase letters, digits and dashes,\nbeginning with a letter. Every agent given the same Guild\ntemplate is in the same guild, and its tools are named\n`guild-<name>_…` to it.",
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

Every agent given the same Guild template is in the same guild. An agent can be in several guilds.

Make a tool template, and attach it to each agent that is to be a member, or list it in the `tools` of
their agent templates:

```json
{
  "image": {"digest": "sha256:<this image's digest>",
            "references": [{"registry": "registry.diverge.network", "name": "diverge/guild"}]},
  "extra_memory": 0,
  "extra_disk": 0,
  "arguments": {"name": "<guild name>"},
  "authorizer": "admin"
}
```

- **`arguments`**: `name` is the guild's name, 1 to 32 lowercase letters, digits and dashes, beginning with a
  letter.
- **`authorizer`** must let it read its own record and message its members: see
  [What it is allowed to do](#what-it-is-allowed-to-do).
- **Give every member the same template.** One that differs in anything, its `authorizer` included, is
  another guild, even under the same name.

Only agents are members.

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
- **Without it**, the call answers with the request's index once the specialist has been told of the request,
  and the response comes later. That takes as long as the specialist's agent takes to start, if it is
  stopped.
- **When no reply comes in time**, the call answers with the request's index too.
- **When the specialist could not be told**, the answer says so and why. The request stands: the specialist
  finds it with `list_requests` or `wait_request`.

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

An agent receives them as chat messages, which start it if it is stopped.

## Watching it

The Guild has a page that shows the guild at work: every member with its role, and each call between them
as it happens. Open it from the viewer: it is the Guild's frontend tab. An account can open it
where its own authorizer allows `tools/frontend`.

## Who may call what

Every member may call every registered tool. Each request says who made it, as the civilization attests, never
as the caller claims. Whom a specialist serves is its own decision: it can refuse a request by replying
with an error.

## What it is allowed to do

What its template's `authorizer` allows. It makes these requests, and gives a justification with each:

| request | what for |
|---|---|
| `tools/get`, of itself | to know which agents have it, and so notice who left, and show their names on its page |
| `agents/message`, to its members | the messages above |

`"admin"` allows them, and everything else on your civilization. To allow it only these, name an authorizer
tool of yours that does. With `"none"` members can still call each other's tools, but nobody is told of a
request or a response, and a member that left keeps its tool in the guild.

## What it keeps

The registered tools, and every request until it is answered and its response opened. They are deleted with
the tool. A response that went straight to its call is not kept.

When an agent no longer has the Guild, its tool is taken away within about two minutes of the guild being in
use. Every request it had not replied to is answered with an error saying that it left the guild.

## If it does not work

- **A registered tool is refused**: its schema must be a valid JSON Schema of an object (`"type":
  "object"` at its top), complete in itself, and at most 64 KiB. The refusal says what is wrong.
- **A call is refused before any request is made**: its `arguments` do not match the tool's schema. The
  refusal says where.
- **"They could not be told of it"**, and an agent is not told of its requests: its image takes no chat messages, or the template's `authorizer`
  does not allow `agents/message`. It can still `wait_request` and `list_requests`.

## Source

https://github.com/divergenetwork/Guild
