# For developers

## From a terminal

```sh
rendercraft model.skp -o picture.png --sun 250,30
rendercraft model.skp -o day.mp4 --day --move track-right --seconds 8
```

`rendercraft --help` lists the rest: your own camera, size, sun and brightness. A file that's there already is only written over with `--replace`.

A .sketchcraft model with an embedded HDRI uses that picture for its sky, lighting and reflections. `--sky` uses another: a ready-made one by name (`--sky golden`; fetched from polyhaven.com the first time) or a `.hdr` file, up to 8192 x 4096. `--sky-turn 90` turns it.
The map's rotation and strength come from the model. It replaces the procedural sky and direct sun,
so the sun angle still affects night exposure but won't add a second light. Lamps work as usual.

On a Mac, the program is inside the app: `/Applications/RenderCraft.app/Contents/MacOS/rendercraft`. The Windows installer puts it at
`%LOCALAPPDATA%\Programs\RenderCraft\RenderCraft.exe`, and a `.deb` or `.rpm` at `/usr/bin/rendercraft`.

Set `RENDERCRAFT_NO_UPDATES=1` and it never asks GitHub for a newer version.

## For AI assistants

An assistant can open a model, draw pictures and make films over [MCP](https://modelcontextprotocol.io). It runs on your computer and opens no
network port. In the assistant's settings:

```json
{ "mcpServers": { "rendercraft": { "command": "/Applications/RenderCraft.app/Contents/MacOS/rendercraft", "args": ["mcp"] } } }
```

On Windows and Linux, `command` is where `RenderCraft.exe` or `rendercraft` is.

An assistant can only write over pictures and films it made in the same session, and only when it asks to. It can't write over yours.

## Commands, serving and plugins

Everything that can be done without the window is a [command](COMMANDS.md), reached four ways, all through the same `Session::run` in `src/commands.rs` (so they all get the same checks):

```sh
rendercraft run script.jsonl      # a file of commands, one a line; stops at the first that goes wrong
rendercraft serve                 # commands as they come, on standard input; answers each, goes on after a failure
rendercraft mcp                   # for an assistant
rendercraft plugin every-view --input model=scene/room.sketchcraft
```

`serve` and `mcp` talk over standard input and output and open no network port. The window opens one, on 127.0.0.1 only, while **Edit › Work with an assistant** is on (`src/link.rs`). [Plugins](PLUGINS.md) are JavaScript that runs sandboxed (QuickJS, from the `rquickjs` crate; `src/plugin/`) and can only ask for commands: no files, network, processes or environment, and limits on its time, memory, recursion and the commands it asks for. The two that come with RenderCraft are in `plugins/`.

## Build it

You need [Rust](https://rustup.rs).

```sh
cargo run --release                                  # the window: open a model, look around, save a picture
cargo run --release -- scene/room.sketchcraft        # or straight to a picture
cargo test --release                                 # the tests
packaging/mac.sh                                     # the Mac app, in dist/
```

## The downloads

`.github/workflows/apps.yml` makes them all, for a tag or by hand ("Run workflow"), and tries the ones that install on computers that
didn't build them.

| File | Made by | How a copy is updated |
|---|---|---|
| `-mac.dmg` | `packaging/mac.sh` | by itself |
| `-windows.zip` | `apps.yml` | by itself |
| `-windows-setup.exe` | `packaging/windows.nsi` | by itself, from the `.zip`. For one person, no administrator |
| `-linux-x86_64.tar.gz` | `apps.yml` | by itself |
| `-linux-x86_64.deb`, `.rpm` | `packaging/linux.sh`, `linux.yaml` | with the next package: the app says when, and how |
| `-x86_64.AppImage` | `apps.yml` | by an AppImage manager |

Versions that are out, SketchCraft and the website all pick a file by how its name ends, so those names can't change.
