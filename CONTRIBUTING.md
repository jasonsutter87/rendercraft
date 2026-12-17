# Contributing to RenderCraft

You don't need to write code to help, and small things count.

## Without writing code

- **Show us a model that comes out wrong.** A lamp that stays dark, wood that looks like paint, a sun in a silly place.
  [Open an issue](https://github.com/jasonsutter87/rendercraft/issues/new/choose) with a picture, and the model if you can share it.
- **Try other kinds of files.** RenderCraft has been tried most on `.sketchcraft` files. If a `.skp`, `.fbx` or `.obj` opens wrong, we'd like to know.
- **Show what you made, or ask something.** That's what [Discussions](https://github.com/jasonsutter87/rendercraft/discussions) are for.
- **Fix a translation.** [The website](https://tryrendercraft.com) was translated by machine. If something sounds off in your language,
  [say so](https://tryrendercraft.com/contact/?kind=docs).

Found a security problem? Please don't open a public issue. [Report it privately](https://github.com/jasonsutter87/rendercraft/security/advisories/new) instead.

## With code

RenderCraft is one program, written in [Rust](https://rustup.rs). Fork the repository, clone your fork, and:

```sh
cargo run --release                             # the window
cargo run --release -- scene/room.sketchcraft   # or straight to a picture
cargo test --release                            # the tests
```

They draw on your graphics card. On Linux that takes Vulkan. [docs/developers.md](docs/developers.md) has more.

### Something to start with

- [Open issues](https://github.com/jasonsutter87/rendercraft/issues), above all those marked
  [`good first issue`](https://github.com/jasonsutter87/rendercraft/labels/good%20first%20issue)
- Detailed furniture and trees, in place of simple ones
- Lighting a scene with a model's own sky picture (HDRI)

For something big, open an issue first, so we can talk it through before you spend your time on it.

## Pull requests

- Branch from `develop`, and open your pull request against `develop`. From there it goes to `staging` and then to `main`, which is what's released.
- Keep it to one change, and say what it does and why.
- If it changes how pictures look, show a before and an after.
- A bug fix comes with a test that fails without it. The tests run on Mac, Windows and Linux for every pull request that changes the app.
- Use only pictures, models and fonts that may be shared, and say where they're from.
- You're welcome to use AI tools, but the commit is yours: leave out `Co-authored-by` lines for an assistant.

By contributing, you agree that your work is released under the [MIT license](LICENSE).
