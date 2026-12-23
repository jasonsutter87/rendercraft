//! Plugins: small JavaScript programs that do several commands for you, with a few questions asked first. A plugin is a folder
//! (`NAME/plugin.json` and `NAME/main.js`) or one file (`NAME.js`, which begins with its manifest in a `/*plugin { ... } */`
//! comment), in the `plugins` folder of RenderCraft's own (see `setup::place`) or named on the command line.
//!
//! A plugin is treated as a stranger's. It runs in `sandbox`, and the one thing it can do outside is ask for commands, which
//! are done as any command is: with every check that a command has.

mod sandbox;

pub use sandbox::{Limits, Outcome};

use crate::{safe, setup};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// The most of a plugin that's read: its script, and its manifest.
const MOST_SCRIPT: u64 = 256 << 10;
const MOST_MANIFEST: u64 = 64 << 10;
/// The most plugins that are listed, and the most inputs one asks for.
const MOST_PLUGINS: usize = 200;
const MOST_INPUTS: usize = 32;
/// The longest a text that's given to a plugin may be.
const MOST_TEXT: usize = 1000;

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Text,
    Number,
    YesNo,
    Choice,
}

/// One thing a plugin asks the person for.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub name: String,
    pub kind: Kind,
    /// what to call it in a form (the name if not said)
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub help: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    /// for a choice
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    /// for a number
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// it has to be given if there's no default
    #[serde(default)]
    pub required: bool,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub description: String,
    #[serde(default)]
    pub inputs: Vec<Input>,
}

fn plain_word(w: &str, most: usize, extra: &[char]) -> bool {
    !w.is_empty() && w.len() <= most && w.chars().next().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit()) && w.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || extra.contains(&c))
}

impl Input {
    /// What a person said for this input, as the right kind of value (a text from the command line is read as a number or a yes).
    fn read(&self, said: &Value) -> Result<Value> {
        let name = &self.name;
        match self.kind {
            Kind::Text => {
                let t = said.as_str().with_context(|| format!("{name} is a text"))?;
                ensure!(t.chars().count() <= MOST_TEXT && !t.contains('\0'), "{name} is too long: {MOST_TEXT} letters at most");
                Ok(json!(t))
            }
            Kind::Number => {
                let n = match said {
                    Value::Number(n) => n.as_f64(),
                    Value::String(s) => s.trim().parse::<f64>().ok(),
                    _ => None,
                };
                let n = n.filter(|n| n.is_finite()).with_context(|| format!("{name} is a number, not {said}"))?;
                ensure!(self.min.is_none_or(|m| n >= m) && self.max.is_none_or(|m| n <= m), "{name} has to be {}", match (self.min, self.max) {
                    (Some(a), Some(b)) => format!("from {a} to {b}"),
                    (Some(a), None) => format!("{a} or more"),
                    (None, b) => format!("{} or less", b.unwrap_or_default()),
                });
                Ok(json!(n))
            }
            Kind::YesNo => match said {
                Value::Bool(b) => Ok(json!(b)),
                Value::String(s) if ["yes", "true", "on", "1"].contains(&s.trim().to_lowercase().as_str()) => Ok(json!(true)),
                Value::String(s) if ["no", "false", "off", "0"].contains(&s.trim().to_lowercase().as_str()) => Ok(json!(false)),
                _ => bail!("{name} is yes or no, not {said}"),
            },
            Kind::Choice => {
                let t = said.as_str().map(str::trim).unwrap_or_default();
                let found = self.choices.iter().find(|c| c.eq_ignore_ascii_case(t));
                Ok(json!(found.with_context(|| format!("{name} is one of: {}", self.choices.join(", ")))?))
            }
        }
    }
}

impl Manifest {
    /// Is it what a plugin's manifest should be? What's wrong is said so that it can be put right.
    fn check(&self) -> Result<()> {
        ensure!(plain_word(&self.name, 48, &['-', '_']), "the plugin's name is lower-case letters, numbers, - and _ (at most 48), like \"every-view\", not \"{}\"", self.name);
        ensure!(!self.version.is_empty() && self.version.len() <= 32, "the plugin needs a version, like \"1.0\" (32 letters at most)");
        ensure!(!self.description.is_empty() && self.description.chars().count() <= 300, "the plugin needs a description of what it does, up to 300 letters");
        ensure!(self.inputs.len() <= MOST_INPUTS, "a plugin asks for {MOST_INPUTS} things at most");
        for (i, input) in self.inputs.iter().enumerate() {
            let n = &input.name;
            ensure!(plain_word(n, 40, &['_']), "the input \"{n}\" needs a name of lower-case letters, numbers and _, like \"size\"");
            ensure!(self.inputs[..i].iter().all(|o| o.name != *n), "two inputs are called \"{n}\"");
            ensure!(input.label.chars().count() <= 80 && input.help.chars().count() <= 300, "the label or help of \"{n}\" is too long");
            ensure!(input.kind == Kind::Choice || input.choices.is_empty(), "\"{n}\" has choices but isn't a choice");
            ensure!(input.kind != Kind::Choice || ((1..=50).contains(&input.choices.len()) && input.choices.iter().all(|c| !c.is_empty() && c.chars().count() <= 80)), "\"{n}\" is a choice, so it needs from 1 to 50 choices");
            ensure!(input.kind == Kind::Number || (input.min.is_none() && input.max.is_none()), "\"{n}\" has a smallest or biggest but isn't a number");
            ensure!(input.min.iter().chain(&input.max).all(|v| v.is_finite()), "the smallest and biggest of \"{n}\" are numbers");
            if let Some(d) = &input.default {
                input.read(d).with_context(|| format!("the default of \"{n}\" doesn't fit it"))?;
            }
        }
        Ok(())
    }
}

/// A plugin that's been found and read.
#[derive(Clone, Debug)]
pub struct Plugin {
    pub manifest: Manifest,
    pub source: String,
    pub at: PathBuf,
}

/// The manifest at the head of a single-file plugin: `/*plugin { ... } */`.
fn head(source: &str) -> Result<Manifest> {
    let text = source.trim_start_matches('\u{feff}').trim_start();
    let Some(rest) = text.strip_prefix("/*plugin") else { bail!("a plugin that's a single file begins with its manifest: /*plugin {{ \"name\": ..., \"version\": ..., \"description\": ... }} */") };
    let end = rest.find("*/").context("the manifest at the top of the plugin isn't closed with */")?;
    serde_json::from_str(&rest[..end]).map_err(|e| anyhow::anyhow!("the manifest at the top of the plugin isn't right: {e}"))
}

impl Plugin {
    /// A plugin from a folder (`plugin.json`, `main.js`) or a single `.js` file.
    pub fn load(at: &Path) -> Result<Plugin> {
        safe::here(at)?;
        let meta = std::fs::metadata(at).with_context(|| format!("there is no plugin at {}", at.display()))?;
        let (manifest, source, stem) = if meta.is_dir() {
            let manifest = safe::read_text(&at.join("plugin.json"), MOST_MANIFEST).with_context(|| format!("a plugin's folder has a plugin.json and a main.js: {} hasn't a plugin.json that can be read", at.display()))?;
            let manifest = serde_json::from_str(&manifest).map_err(|e| anyhow::anyhow!("{}: plugin.json isn't right: {e}", at.display()))?;
            (manifest, safe::read_text(&at.join("main.js"), MOST_SCRIPT).with_context(|| format!("{} has no main.js that can be read", at.display()))?, at.file_name())
        } else {
            let source = safe::read_text(at, MOST_SCRIPT)?;
            (head(&source).with_context(|| at.display().to_string())?, source, at.file_stem())
        };
        let plugin = Plugin { manifest, source, at: at.to_path_buf() };
        plugin.manifest.check().with_context(|| at.display().to_string())?;
        // (so that it's found by the name it shows)
        ensure!(stem.is_some_and(|s| s.to_string_lossy() == plugin.manifest.name), "{} should be called {} like the name inside it", at.display(), plugin.manifest.name);
        Ok(plugin)
    }

    /// One from the plugins folder, by its name.
    pub fn installed(name: &str) -> Result<Plugin> {
        ensure!(plain_word(name, 48, &['-', '_']), "\"{name}\" isn't the name of a plugin: they are lower-case letters, numbers, - and _ (or give the path of a plugin's folder or file)");
        let home = folder().context("there is no place here to keep plugins")?;
        for at in [home.join(name), home.join(format!("{name}.js"))] {
            if at.exists() {
                return Plugin::load(&at);
            }
        }
        let have = read_folder(&home).0.into_iter().map(|p| p.manifest.name).collect::<Vec<_>>();
        bail!("there is no plugin called \"{name}\" in {}; {}", home.display(), if have.is_empty() { "there are none (put a folder or a .js file there)".to_string() } else { format!("there is: {}", have.join(", ")) })
    }

    /// What was said for each input, checked, with the defaults filled in. Anything that isn't asked for is refused.
    pub fn inputs(&self, said: &Map<String, Value>) -> Result<Value> {
        for k in said.keys() {
            ensure!(self.manifest.inputs.iter().any(|i| i.name == *k), "{} doesn't ask for \"{k}\"{}", self.manifest.name, if self.manifest.inputs.is_empty() { " (it asks for nothing)".to_string() } else { format!("; it asks for: {}", self.manifest.inputs.iter().map(|i| i.name.as_str()).collect::<Vec<_>>().join(", ")) });
        }
        let mut all = Map::new();
        for i in &self.manifest.inputs {
            match said.get(&i.name).or(i.default.as_ref()) {
                Some(v) => _ = all.insert(i.name.clone(), i.read(v)?),
                None if i.required => bail!("{} needs {}{}", self.manifest.name, i.name, if i.help.is_empty() { String::new() } else { format!(" ({})", i.help) }),
                None => {}
            }
        }
        Ok(Value::Object(all))
    }

    /// Runs it. `host` does each command it asks for.
    pub fn run(&self, said: &Map<String, Value>, host: &mut dyn FnMut(Value) -> Result<Value>) -> Result<Outcome> {
        self.run_within(said, &Limits::default(), host)
    }

    pub fn run_within(&self, said: &Map<String, Value>, limits: &Limits, host: &mut dyn FnMut(Value) -> Result<Value>) -> Result<Outcome> {
        let inputs = self.inputs(said)?;
        sandbox::run(&self.source, &inputs, limits, host).with_context(|| format!("the plugin {} went wrong", self.manifest.name))
    }

    /// What `plugins` lists it as.
    pub fn about(&self) -> Value {
        json!({ "name": self.manifest.name, "version": self.manifest.version, "description": self.manifest.description, "inputs": self.manifest.inputs, "at": self.at })
    }
}

/// Where plugins are kept.
pub fn folder() -> Option<PathBuf> {
    Some(setup::place()?.join("plugins"))
}

/// The plugins in a folder (each folder in it, and each .js file), and what is wrong with those that can't be used.
fn read_folder(from: &Path) -> (Vec<Plugin>, Vec<String>) {
    let (mut found, mut trouble) = (vec![], vec![]);
    let mut entries: Vec<PathBuf> = std::fs::read_dir(from).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect();
    entries.sort();
    for p in entries.into_iter().filter(|p| p.is_dir() || p.extension().is_some_and(|e| e == "js")).take(MOST_PLUGINS) {
        match Plugin::load(&p) {
            Ok(plugin) => found.push(plugin),
            Err(e) => trouble.push(format!("{e:#}")),
        }
    }
    (found, trouble)
}

/// The plugins that are installed, and those that are named (a folder or a file each), and what is wrong with any that can't be used.
pub fn all(named: &[PathBuf]) -> (Vec<Plugin>, Vec<String>) {
    let (mut found, mut trouble) = folder().map(|f| read_folder(&f)).unwrap_or_default();
    for p in named {
        match Plugin::load(p) {
            Ok(plugin) => found.push(plugin),
            Err(e) => trouble.push(format!("{e:#}")),
        }
    }
    (found, trouble)
}

/// A plugin by its name (from the plugins folder) or by a path to its folder or file.
pub fn find(what: &str) -> Result<Plugin> {
    if what.contains(['/', '\\']) || what.ends_with(".js") {
        return Plugin::load(Path::new(what));
    }
    Plugin::installed(what)
}

/// `--input key=value` words as what a plugin is given.
pub fn said(words: &[String]) -> Result<Map<String, Value>> {
    let mut m = Map::new();
    for w in words {
        let (k, v) = w.split_once('=').with_context(|| format!("--input takes key=value, not \"{w}\""))?;
        ensure!(m.insert(k.trim().to_string(), json!(v)).is_none(), "{k} is given twice");
    }
    Ok(m)
}

#[cfg(test)]
mod tests;
