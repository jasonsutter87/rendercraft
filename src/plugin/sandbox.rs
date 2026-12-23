//! Where a plugin's JavaScript runs. The engine is QuickJS (through `rquickjs`), which brings nothing with it: no files, no network,
//! no processes, no environment, no timers, no `import` or `require`. The only door out is `rendercraft.run(command)`, and what it
//! does is up to `host`, which does it as a command like any other (so `may_write`, `safe::here` and the rest apply to it).
//!
//! What a script can't take from the rest of the program, whatever it does:
//! - time: its own running (not what the commands it asks for take) is stopped after `script_time`, an endless loop included;
//! - memory: the engine refuses it more than `memory`, and the script fails;
//! - recursion: deeper than `stack` bytes of calls fails with "Maximum call stack size exceeded";
//! - commands: more than `commands` of them stops it, and so does a script that asks for them without end;
//! - what it says: `log` and the answer are cut off at a size, and so is the script itself, before it's read.

use anyhow::{bail, ensure, Result};
use rquickjs::{context::intrinsic, Context, Function, Runtime};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How much a script may take. `Limits::default()` is what plugins get; tests ask for less.
#[derive(Clone, Debug)]
pub struct Limits {
    /// of the script's own running, not counting the commands it waits for
    pub script_time: Duration,
    /// bytes the engine may hold for it
    pub memory: usize,
    /// bytes of calls one inside the other
    pub stack: usize,
    /// how many commands it may ask for
    pub commands: usize,
    /// bytes it may log, and the answer it may give back
    pub log: usize,
    pub answer: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { script_time: Duration::from_secs(10), memory: 64 << 20, stack: 512 << 10, commands: 500, log: 64 << 10, answer: 1 << 20 }
    }
}

/// What a plugin did.
#[derive(Debug)]
pub struct Outcome {
    /// what the script returned (null if nothing)
    pub result: Value,
    pub log: Vec<String>,
    /// how many commands it asked for
    pub commands: usize,
}

/// What is shared between the script's side and ours.
struct Shared {
    start: Instant,
    /// nanoseconds spent in commands, which don't count against the script
    away: AtomicU64,
    /// why it was stopped, once it has been (the engine only says "interrupted")
    halt: Mutex<Option<String>>,
    halted: AtomicBool,
}

impl Shared {
    fn stop(&self, why: String) {
        let mut h = self.halt.lock().unwrap_or_else(|e| e.into_inner());
        h.get_or_insert(why);
        self.halted.store(true, Ordering::Relaxed);
    }

    fn why(&self) -> Option<String> {
        self.halt.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// What the script sees as `rendercraft` and `inputs`. `host` is the one function it is given, called as host(what, text).
const PRELUDE: &str = r#"(function (host, inputs) {
    "use strict";
    const say = (a) => (typeof a === "string" ? a : (() => { try { const j = JSON.stringify(a); return j === undefined ? String(a) : j; } catch (e) { return String(a); } })());
    const log = (...a) => { host("log", a.map(say).join(" ")); };
    const rendercraft = Object.freeze({
        run(command) {
            const answer = JSON.parse(host("run", JSON.stringify(command === undefined ? null : command)));
            if (answer.error !== undefined) throw new Error(answer.error);
            return answer.ok;
        },
        log,
    });
    Object.defineProperty(globalThis, "rendercraft", { value: rendercraft, enumerable: true });
    Object.defineProperty(globalThis, "console", { value: Object.freeze({ log, info: log, warn: log, error: log }), enumerable: true });
    Object.defineProperty(globalThis, "inputs", { value: Object.freeze(JSON.parse(inputs)), enumerable: true });
})"#;

/// Runs a script. It is the body of a function, so it can `return` an answer; `inputs` is what the person said, already checked.
///
/// The script runs on a thread of its own, and asks the thread that called this for each command over a channel: so the engine
/// holds nothing of ours, and commands are done here, where `host` is.
pub fn run(source: &str, inputs: &Value, limits: &Limits, host: &mut dyn FnMut(Value) -> Result<Value>) -> Result<Outcome> {
    let shared = Arc::new(Shared { start: Instant::now(), away: AtomicU64::new(0), halt: Mutex::new(None), halted: AtomicBool::new(false) });
    let (ask, asked) = channel::<String>();
    let (answer, answers) = channel::<String>();
    let (log, count) = (Arc::new(Mutex::new(Vec::<String>::new())), Arc::new(AtomicUsize::new(0)));
    let (on_it, inputs) = (limits.clone(), inputs.to_string());
    let side = (shared.clone(), log.clone(), count.clone());
    std::thread::scope(|scope| {
        // (room for the engine's own stack beside what it lets the script have)
        let script = std::thread::Builder::new().name("plugin".into()).stack_size(limits.stack + (4 << 20)).spawn_scoped(scope, move || inside(source, &inputs, &on_it, side, ask, answers))?;
        // (`ask` is dropped with the script's thread: that ends this)
        while let Ok(text) = asked.recv() {
            let away = Instant::now();
            let said = serde_json::from_str::<Value>(&text).map_err(|e| anyhow::anyhow!("that isn't JSON: {e}")).and_then(|c| host(c));
            shared.away.fetch_add(away.elapsed().as_nanos() as u64, Ordering::Relaxed);
            let said = match said {
                // (an answer can't be bigger than a script is allowed to say)
                Ok(v) => match serde_json::to_string(&serde_json::json!({ "ok": v })) {
                    Ok(t) if t.len() <= limits.answer => t,
                    _ => serde_json::json!({ "error": "that command's answer is too big to give a plugin" }).to_string(),
                },
                Err(e) => serde_json::json!({ "error": format!("{e:#}") }).to_string(),
            };
            if answer.send(said).is_err() {
                break;
            }
        }
        let result = script.join().map_err(|_| anyhow::anyhow!("the plugin engine stopped unexpectedly"))??;
        ensure!(result.len() <= limits.answer, "the plugin's answer is bigger than {} KB", limits.answer >> 10);
        let Ok(result) = serde_json::from_str(&result) else { bail!("the plugin's answer isn't something JSON can say") };
        let log = log.lock().unwrap_or_else(|e| e.into_inner()).clone();
        Ok(Outcome { result, log, commands: count.load(Ordering::Relaxed) })
    })
}

/// The script's side: the engine, with its limits.
fn inside(source: &str, inputs: &str, limits: &Limits, (shared, log, count): (Arc<Shared>, Arc<Mutex<Vec<String>>>, Arc<AtomicUsize>), ask: Sender<String>, answers: Receiver<String>) -> Result<String> {
    let rt = Runtime::new().map_err(|e| anyhow::anyhow!("the plugin engine didn't start: {e}"))?;
    rt.set_memory_limit(limits.memory);
    rt.set_max_stack_size(limits.stack);
    let (watch, allowed) = (shared.clone(), limits.script_time);
    rt.set_interrupt_handler(Some(Box::new(move || {
        let own = watch.start.elapsed().saturating_sub(Duration::from_nanos(watch.away.load(Ordering::Relaxed)));
        if own > allowed {
            watch.stop(format!("the plugin ran for more than {} seconds of its own and was stopped (an endless loop?)", allowed.as_secs_f32()));
        }
        watch.halted.load(Ordering::Relaxed)
    })));
    // (only what a script of numbers, text and lists needs: no typed arrays, no modules, no timers to wake a promise; `eval` is there, and reaches no more than the script does)
    let ctx = Context::custom::<(intrinsic::Date, intrinsic::Eval, intrinsic::RegExpCompiler, intrinsic::RegExp, intrinsic::Json, intrinsic::MapSet, intrinsic::Promise)>(&rt).map_err(|e| anyhow::anyhow!("the plugin engine didn't start: {e}"))?;
    let (most_log, most_commands, most_memory) = (limits.log, limits.commands, limits.memory);
    let (spoken, why) = (AtomicUsize::new(0), shared.clone());
    let door = move |what: String, text: String| -> String {
        if what == "log" {
            // (what goes over the limit is dropped, with a note once)
            let so_far = spoken.fetch_add(text.len(), Ordering::Relaxed);
            let mut all = log.lock().unwrap_or_else(|e| e.into_inner());
            if so_far + text.len() <= most_log {
                all.push(text);
            } else if so_far <= most_log {
                all.push("... (the rest of what the plugin said is left out: too much)".into());
            }
            return String::new();
        }
        if count.fetch_add(1, Ordering::Relaxed) >= most_commands {
            shared.stop(format!("the plugin asked for more than {most_commands} commands and was stopped"));
            return serde_json::json!({ "error": "too many commands" }).to_string();
        }
        match ask.send(text).ok().and_then(|_| answers.recv().ok()) {
            Some(a) => a,
            None => serde_json::json!({ "error": "the commands have stopped" }).to_string(),
        }
    };
    ctx.with(|ctx| -> Result<String> {
        let fail = |e: rquickjs::Error| -> anyhow::Error {
            if let Some(why) = why.why() {
                return anyhow::anyhow!(why);
            }
            if matches!(e, rquickjs::Error::Exception) {
                let caught = ctx.catch();
                if let Some(x) = caught.as_exception() {
                    let (message, stack) = (x.message().unwrap_or_default(), x.stack().unwrap_or_default());
                    let message = if message.contains("out of memory") { format!("the plugin used more than {} MB of memory and was stopped", most_memory >> 20) } else { message };
                    return anyhow::anyhow!("{message}{}", if stack.is_empty() { String::new() } else { format!("\n{}", stack.trim_end()) });
                }
                return anyhow::anyhow!("the plugin threw {}", caught.as_string().and_then(|s| s.to_string().ok()).unwrap_or_else(|| "something that isn't an error".into()));
            }
            anyhow::anyhow!("{e}")
        };
        let door = Function::new(ctx.clone(), door).map_err(fail)?;
        let start: Function = ctx.eval(PRELUDE).map_err(fail)?;
        start.call::<_, ()>((door, inputs.to_string())).map_err(fail)?;
        // (the script is the body of a function; "use strict" and the open bracket stay on the first line, so its lines are counted right)
        let body = format!("(function () {{ \"use strict\"; {source}\n}})");
        let main: Function = ctx.eval(body).map_err(fail)?;
        let give: Function = ctx.eval("(function (main) { const r = main(); if (r !== null && typeof r === 'object' && typeof r.then === 'function') throw new Error('a plugin can\\'t be async: return its answer'); const j = JSON.stringify(r); return j === undefined ? 'null' : j; })").map_err(fail)?;
        give.call::<_, String>((main,)).map_err(fail)
    })
}
