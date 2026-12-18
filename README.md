# Guild

**A guild of agents serves each other**, as a tool for
[Diverge](https://github.com/divergenetwork/Diverge).

Each member of a guild registers one tool of its own, its role, and every member gets it as an ordinary
MCP tool. A call to it is a request its owner handles and answers: at once, within the caller's timeout, or later,
as a response the caller is told of. Specialists keep their tools and their know-how to themselves, and
the agents that need them call on them instead of carrying everything.

One guild is one template: the Guild's one argument is the guild's name. What it does, and how to set it
up, is its image's page: [`Guild/.diverge/DIVERGE.md`](Guild/.diverge/DIVERGE.md).

| folder | what it is |
|---|---|
| [`Guild`](Guild) | the image `diverge/guild`: the tool every member of a guild has |

## Building

```bash
cargo test
cargo clippy --all-targets
podman build -f Guild/Containerfile .     # the image, from the repository's root
```

## Releasing

The workflow `release-guild` releases the image to `registry.diverge.network/diverge/guild`, tagged with
the `version` of `Guild/Cargo.toml` and with `latest`. It is run by hand, from Actions.

## License

[MIT](LICENSE), © Objective Artificial Intelligence, Inc.
