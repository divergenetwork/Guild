# Developing Guild

How to work on Guild: its program, and its frontend while it runs.

## The program

```bash
cargo test
cargo clippy --all-targets
cargo clippy --all-targets --features dev   # the development build, below
```

The image a release publishes is built from `Guild/Containerfile`. Nothing on this page is in it.

## The frontend

The frontend is a React app in `Guild/frontend`, built with Vite. The browser draws it; the program only
serves its built files and two routes the page reads:

- `GET /frontend/state`: the guild now (its name, its members and their tools, the latest events).
- `GET /frontend/events`: every event as it happens, as server-sent events.

```bash
cd Guild/frontend
npm ci
npm run check    # types
npm run build    # the files a release serves, in dist/
```

## Developing the frontend while it runs

`Guild/Containerfile.dev` builds a development image of Guild:

- The program is built with its `dev` feature. It watches the page's built files, and tells every open
  page to reload when a new build lands.
- Node stays in the image. The page is rebuilt inside the container whenever a file of its source in
  `/frontend/src` changes.

You edit the frontend in your own checkout, and a script sends each file you save into the running
container. A second or two later, every open page reloads with the change. Your checkout stays the source
of truth: commit from it as usual. The container only mirrors it.

The development image differs from a release only by the `dev` feature and by `Containerfile.dev`.
Neither touches what a release builds, so there is nothing to undo before releasing.

### 1. Build the development image

On a provider that builds images, with the repository on a volume of that provider as the build's
context:

```bash
diverge run images build '{
  "provider": {"issuer": "<provider issuer>", "subject": "<provider subject>"},
  "platforms": ["linux/amd64"],
  "containerfile": "<the text of Guild/Containerfile.dev>",
  "context": {"volume": "<volume holding the repository>", "path": []}
}'
# … {"built":{"digest":"sha256:…"}}
```

Rebuild it when the program's Rust code changes, or the frontend's dependencies do. Changes to the
frontend's own source need no rebuild.

### 2. Make a template of it, and give it to an agent

Give it memory for the frontend's build beside the program:

```bash
diverge run tools templates create '{
  "image": {"digest": "<the digest built>"},
  "extra_memory": 1073741824, "extra_disk": 0,
  "arguments": {"name": "<a guild name for development>"}
}'
diverge run agents edit '{"agent":{"name":"<agent>"},"patch":[{"op":"add","path":"/tools/<template id>","value":{}}]}'
```

### 3. Open its frontend

Open the tool's frontend tab in the Diverge viewer, or `diverge://tools/<template id>/frontend`. While the
page is open, its event stream keeps the tool running.

### 4. Send your changes as you save them

```bash
cd Guild/frontend
GUILD_DEV_TOOL='{"template":"<template id>","owner":"template"}' npm run push
```

The script sends everything under `src/` once, then each file as you save it, with `diverge run tools
upload`. Set `GUILD_DEV_CIVILIZATION=<name>` to use a civilization other than the CLI's default.

If the page does not change, read the build's output in the container:

```bash
diverge run tools exec --raw '{"tool":{"template":"<template id>","owner":"template"},"argv":["cat","/tmp/vite.log"]}'
```

### When the tool restarts

Files sent into the container are the container's alone. When the tool stops and starts again, its
source is the one baked into the image. Run the push script again: it sends everything once as it starts.
