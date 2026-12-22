# Plugins

A plugin is a small JavaScript program that does [commands](COMMANDS.md) for you, so that something you do over and over (a picture of every view by day, dusk and night; trying five floors in one view) is one line. It can only do commands; it can't edit your model, which RenderCraft never does.

```
rendercraft plugins                                              # which there are, and what each asks for
rendercraft plugin every-view --input model=scene/room.sketchcraft --input folder=views
rendercraft plugin plugins/every-view --input model=...           # or by the path of its folder or file
```

An assistant has `plugins` and `run_plugin` (`{"cmd": "run_plugin", "name": "every-view", "inputs": {...}}`).

## Where they go

In the `plugins` folder of RenderCraft's own (`rendercraft plugins` says where: on a Mac `~/Library/Application Support/RenderCraft/plugins`, on Windows `%APPDATA%\RenderCraft\plugins`, on Linux `~/.local/share/RenderCraft/plugins`), or anywhere, if you give the path. Two come with RenderCraft in the `plugins` folder of its source, to copy or to try from there: `every-view` (a folder) and `try-finishes` (one file).

A plugin is either

- a **folder** called its name, with `plugin.json` (the manifest) and `main.js` (the script), or
- a **file** `NAME.js`, which begins with the manifest in a comment: `/*plugin { ... } */`, then the script.

## The manifest

```json
{
  "name": "every-view",
  "version": "1.0",
  "description": "A picture of every view a model has, by day, at dusk and at night.",
  "inputs": [
    { "name": "model", "kind": "text", "label": "Model", "help": "the model's file", "required": true },
    { "name": "size", "kind": "number", "min": 160, "max": 4096, "default": 1280 },
    { "name": "quality", "kind": "choice", "choices": ["draft", "good", "better", "best"], "default": "draft" },
    { "name": "replace", "kind": "yes_no", "default": "no" }
  ]
}
```

The name is lower-case letters, numbers, `-` and `_`, and is the name of the folder or file. `inputs` is what the plugin asks the person for: each has a `name`, a `kind` (`text`, `number`, `yes_no` or `choice`) and may have `label`, `help`, `default`, `required`, `min` and `max` (numbers) and `choices`. Inputs are checked before the script starts (a number has to be a number in range, a choice one of its choices, a missing required one is asked for), and what isn't asked for is refused. There is no form for them in the window yet: they are `--input key=value` on the command line, `inputs` in `run_plugin`.

## The script

It is the body of a function: it can `return` an answer (anything JSON can say). It has:

- `inputs`: what was asked for, checked, with defaults filled in;
- `rendercraft.run(command)`: does a command (an object, like `{cmd: "render_picture", view: "Sofa", save_to: "a.png"}`) and gives back its answer as an object. A command that goes wrong throws an `Error` with what to put right, which the script can catch;
- `rendercraft.log(...)` (or `console.log`): says something, shown when it's done.

and the language itself (modern JavaScript: `let`, arrow functions, `JSON`, `RegExp`, `Map`, `Set`, `Date`, ...). Nothing else: no `require` or `import`, no `fetch`, `process`, `setTimeout`, no way to read a file or reach the network. An `async` plugin isn't possible; ask for commands one after another.

## Safe to run

A plugin is treated as a stranger's. It runs in an engine ([QuickJS](https://bellard.org/quickjs/), through the `rquickjs` crate) inside RenderCraft, with these limits:

| it can't | how far | what happens |
|---|---|---|
| run for long | 10 seconds of its own running (the time its commands take isn't counted) | stopped, "the plugin ran for more than 10 seconds of its own"; an endless loop is this |
| use memory | 64 MB | stopped, "used more than 64 MB of memory" |
| call itself deeper | 512 KB of calls | the script gets "Maximum call stack size exceeded" |
| do many commands | 500 | stopped |
| say a lot | 64 KB of log, 1 MB for an answer or one command's answer | cut off, or refused |
| be big | 256 KB of script, 64 KB of manifest | not read |

Its commands are done exactly as if you had typed them: a file is only written where `save_to` may write it (a kind it makes, in a folder that's there, not over a file that wasn't made in the same run unless the run says so), a file it names to read has to be an ordinary file here of a sensible size, never a place on another computer, and it never sends a picture back to the script. A plugin can't run plugins. What a plugin can't do is the same as what a script of commands can't.

This is one program holding another's code, not two programs: a flaw in the engine itself could in principle let a script out. Read a plugin you didn't write before you run it, as you would any program, and keep RenderCraft up to date.

## Writing one

Start from `plugins/every-view/main.js`. `rendercraft plugin PATH` runs it from where it is, so there is nothing to install while you write; `rendercraft plugins PATH` says what is wrong with a manifest. Open the model first with `open_model` (or `scene_info`, which lists the materials `materials` takes), as a script of commands would.
