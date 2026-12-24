# Guild

**Specialist agents, each presented to the others as one tool**: a tool for
[Diverge](https://github.com/divergenetwork/Diverge).

Each member of a guild is a specialist that presents one tool to the others. Behind it is everything the
specialist is: its own tools, its instructions, and the work it does to answer. A caller sees one tool.
It is compression of functionality: an agent that can call ten specialists carries ten tools, not
everything those ten carry.

One guild is one template: the Guild's one argument is the guild's name. What it does, and how to set it
up, is its image's page: [`.diverge/DIVERGE.md`](.diverge/DIVERGE.md).

| folder | what it is |
|---|---|
| [`src`](src) | the image `diverge/guild`: the tool every member of a guild has |
| [`frontend`](frontend) | its frontend, a React app |

## Building

```bash
cargo test
cargo clippy --all-targets
podman build -f Containerfile .     # the image, from the repository's root
```

Working on Guild, its frontend included while it runs: [`DEVELOPMENT.md`](DEVELOPMENT.md).

## Releasing

The workflow `release-guild` releases the image to `registry.diverge.network/diverge/guild`, tagged with
the `version` of `Cargo.toml` and with `latest`. It is run by hand, from Actions.

## License

[MIT](LICENSE), © Objective Artificial Intelligence, Inc.
