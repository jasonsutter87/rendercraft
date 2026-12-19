# For developers

## From a terminal

```sh
rendercraft model.skp -o picture.png --sun 250,30
rendercraft model.skp -o day.mp4 --day --move track-right --seconds 8
```

`rendercraft --help` lists the rest: your own camera, size, sun and brightness. A file that's there already is only written over with `--replace`.

A .sketchcraft model with an embedded HDRI uses that picture for its sky, lighting and reflections.
The map's rotation and strength come from the model. It replaces the procedural sky and direct sun,
so the sun angle still affects night exposure but won't add a second light. Lamps work as usual.

On a Mac, the program is inside the app: `/Applications/RenderCraft.app/Contents/MacOS/rendercraft`.

Set `RENDERCRAFT_NO_UPDATES=1` and it never asks GitHub for a newer version.

## For AI assistants

An assistant can open a model, draw pictures and make films over [MCP](https://modelcontextprotocol.io). It runs on your computer and opens no
network port. In the assistant's settings:

```json
{ "mcpServers": { "rendercraft": { "command": "/Applications/RenderCraft.app/Contents/MacOS/rendercraft", "args": ["mcp"] } } }
```

On Windows and Linux, `command` is where you put `RenderCraft.exe` or `rendercraft`.

An assistant can only write over pictures and films it made in the same session, and only when it asks to. It can't write over yours.

## Build it

You need [Rust](https://rustup.rs).

```sh
cargo run --release                                  # the window: open a model, look around, save a picture
cargo run --release -- scene/room.sketchcraft        # or straight to a picture
cargo test --release                                 # the tests
packaging/mac.sh                                     # the Mac app, in dist/
```
