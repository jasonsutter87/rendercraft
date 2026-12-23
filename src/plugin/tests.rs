use super::*;
use std::time::{Duration, Instant};

fn manifest(inputs: Value) -> String {
    json!({ "name": "t", "version": "1", "description": "a test", "inputs": inputs }).to_string()
}

/// A single-file plugin called "t".
fn plugin(inputs: Value, script: &str) -> Plugin {
    let dir = std::env::temp_dir().join(format!("rendercraft-plugin-{}", safe::fresh()));
    std::fs::create_dir_all(&dir).unwrap();
    let at = dir.join("t.js");
    std::fs::write(&at, format!("/*plugin {} */\n{script}", manifest(inputs))).unwrap();
    let p = Plugin::load(&at).unwrap();
    let _ = std::fs::remove_dir_all(dir);
    p
}

fn said(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}

/// Commands that are all answered with what they were asked.
fn echo(c: Value) -> Result<Value> {
    Ok(json!({ "you_said": c }))
}

fn quick() -> Limits {
    Limits { script_time: Duration::from_millis(300), memory: 16 << 20, ..Default::default() }
}

fn fails(script: &str, limits: &Limits) -> String {
    format!("{:#}", plugin(json!([]), script).run_within(&Map::new(), limits, &mut echo).unwrap_err())
}

#[test]
fn a_plugin_asks_commands_and_gives_an_answer() {
    let p = plugin(json!([{ "name": "n", "kind": "number", "default": 2 }]), "const a = rendercraft.run({ cmd: 'film_status', n: inputs.n });\nrendercraft.log('hello', { x: 1 });\nconsole.log('there');\nreturn { got: a.you_said.n, list: [1, 2] };");
    let done = p.run(&Map::new(), &mut echo).unwrap();
    assert_eq!(done.result, json!({ "got": 2, "list": [1, 2] }));
    assert_eq!((done.log, done.commands), (vec!["hello {\"x\":1}".to_string(), "there".to_string()], 1));
    // nothing returned is null; a command that goes wrong is an error the script can read, and carry on from
    let p = plugin(json!([]), "try { rendercraft.run({ cmd: 'x' }); } catch (e) { rendercraft.log('it said: ' + e.message); }");
    let done = p.run(&Map::new(), &mut |_| bail!("no, because")).unwrap();
    assert_eq!((done.result, done.log), (Value::Null, vec!["it said: no, because".to_string()]));
}

#[test]
fn an_endless_loop_is_stopped() {
    let t = Instant::now();
    let says = fails("while (true) {}", &quick());
    assert!(says.contains("ran for more than 0.3 seconds") && says.contains("endless loop"), "{says}");
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
    // (one that tries to get out of it, and one in a function that goes on calling itself with a loop in it)
    assert!(fails("for (;;) { try { while (true) {} } catch (e) {} }", &quick()).contains("ran for more than"));
    assert!(fails("/(a+)+$/.test('a'.repeat(5000) + 'b'); return 1", &quick()).contains("ran for more than"));
}

#[test]
fn what_commands_take_doesnt_count_against_the_plugin() {
    let p = plugin(json!([]), "for (let i = 0; i < 3; i++) rendercraft.run({ cmd: 'x' }); return 'done';");
    let slow = |c: Value| {
        std::thread::sleep(Duration::from_millis(250));
        echo(c)
    };
    assert_eq!(p.run_within(&Map::new(), &quick(), &mut { slow }).unwrap().result, json!("done"));
}

#[test]
fn a_plugin_that_eats_memory_is_stopped() {
    let t = Instant::now();
    let says = fails("const a = []; for (let i = 0; ; i++) a.push('x'.repeat(100000) + i);", &Limits { script_time: Duration::from_secs(30), ..quick() });
    assert!(says.contains("used more than 16 MB of memory"), "{says}");
    assert!(t.elapsed() < Duration::from_secs(20), "{:?}", t.elapsed());
    // one big thing at once is refused too
    assert!(fails("return 'x'.repeat(1 << 29).length", &quick()).contains("memory"));
    assert!(fails("return new Array(1 << 28).fill(1).length", &quick()).contains("memory"));
}

#[test]
fn a_plugin_that_calls_itself_without_end_is_stopped() {
    let says = fails("function f(n) { return f(n + 1) + 1; } return f(0);", &Limits { script_time: Duration::from_secs(30), ..quick() });
    assert!(says.contains("call stack"), "{says}");
}

#[test]
fn a_plugin_that_asks_for_too_many_commands_is_stopped() {
    let limits = Limits { commands: 5, ..quick() };
    let (mut n, mut asked) = (0, 0);
    let mut count = |c: Value| {
        n += 1;
        echo(c)
    };
    let p = plugin(json!([]), "for (;;) { try { rendercraft.run({ cmd: 'x' }); } catch (e) {} }");
    let says = format!("{:#}", p.run_within(&Map::new(), &limits, &mut count).unwrap_err());
    asked += n;
    assert!(says.contains("more than 5 commands") && asked == 5, "{says} {asked}");
}

#[test]
fn a_plugin_has_no_way_out_of_the_sandbox() {
    // none of what a program usually reaches for is there
    let p = plugin(json!([]), "return ['require', 'process', 'fetch', 'XMLHttpRequest', 'WebSocket', 'std', 'os', 'Deno', 'Bun', 'setTimeout', 'setInterval', 'readFile', 'scriptArgs', 'print', 'loadScript', 'WebAssembly', 'Worker', 'SharedArrayBuffer', 'Atomics'].filter((n) => typeof globalThis[n] !== 'undefined');");
    assert_eq!(p.run(&Map::new(), &mut echo).unwrap().result, json!([]));
    for script in ["return import('fs');", "return import('std');", "const m = await import('os'); return m;", "return new Function('return process')();"] {
        assert!(plugin(json!([]), script).run(&Map::new(), &mut echo).is_err() || script.contains("Function"), "{script}");
    }
    // (a function made from text has nothing more to reach than any other)
    assert_eq!(plugin(json!([]), "return new Function('return typeof process')();").run(&Map::new(), &mut echo).unwrap().result, json!("undefined"));
    // what's given can't be taken apart
    let p = plugin(json!([]), "'use strict'; try { rendercraft.run = null; } catch (e) {} try { globalThis.rendercraft = 1; } catch (e) {} return typeof rendercraft.run;");
    assert_eq!(p.run(&Map::new(), &mut echo).unwrap().result, json!("function"));
}

#[test]
fn what_a_plugin_says_and_gives_is_bounded() {
    let limits = Limits { log: 100, answer: 1000, ..quick() };
    let done = plugin(json!([]), "for (let i = 0; i < 50; i++) rendercraft.log('0123456789'); return 1;").run_within(&Map::new(), &limits, &mut echo).unwrap();
    assert!(done.log.len() <= 11 && done.log.last().unwrap().contains("left out"), "{:?}", done.log);
    assert!(fails("return 'x'.repeat(5000);", &limits).contains("bigger than"));
    // an answer that's not JSON, and one that comes later
    assert_eq!(plugin(json!([]), "return undefined;").run(&Map::new(), &mut echo).unwrap().result, Value::Null);
    assert!(fails("return (async () => 1)();", &quick()).contains("can't be async"));
    assert!(plugin(json!([]), "return 1n;").run(&Map::new(), &mut echo).is_err());
    // a command's answer that's too big is refused, and said
    let big = |_: Value| Ok(json!("x".repeat(5000)));
    let says = format!("{:#}", plugin(json!([]), "return rendercraft.run({ cmd: 'x' });").run_within(&Map::new(), &limits, &mut { big }).unwrap_err());
    assert!(says.contains("too big"), "{says}");
    // a script that is wrong says where
    let says = fails("\n\nthrow new Error('here');", &quick());
    assert!(says.contains("here") && says.contains(":4"), "{says}");
    assert!(fails("var = ;", &quick()).starts_with("the plugin t went wrong: "));
}

#[test]
fn inputs_are_checked_and_filled_in() {
    let p = plugin(json!([
        { "name": "model", "kind": "text", "required": true, "help": "the file" },
        { "name": "n", "kind": "number", "min": 1, "max": 10, "default": 3 },
        { "name": "yes", "kind": "yes_no", "default": "no" },
        { "name": "how", "kind": "choice", "choices": ["Day", "Night"], "default": "Day" }
    ]), "return inputs;");
    let given = |v: Value| p.inputs(&said(v)).map_err(|e| format!("{e:#}"));
    assert_eq!(given(json!({ "model": "a.skp" })).unwrap(), json!({ "model": "a.skp", "n": 3.0, "yes": false, "how": "Day" }));
    // (typed on a command line, they are all words)
    assert_eq!(given(json!({ "model": "a.skp", "n": "7.5", "yes": "Yes", "how": "night" })).unwrap(), json!({ "model": "a.skp", "n": 7.5, "yes": true, "how": "Night" }));
    assert!(given(json!({})).unwrap_err().contains("needs model (the file)"));
    assert!(given(json!({ "model": "a", "n": 11 })).unwrap_err().contains("from 1 to 10"));
    assert!(given(json!({ "model": "a", "n": "NaN" })).unwrap_err().contains("a number"));
    assert!(given(json!({ "model": "a", "n": "inf" })).unwrap_err().contains("a number"));
    assert!(given(json!({ "model": "a", "how": "dawn" })).unwrap_err().contains("Day, Night"));
    assert!(given(json!({ "model": "a", "yes": "maybe" })).unwrap_err().contains("yes or no"));
    assert!(given(json!({ "model": "a", "colour": "red" })).unwrap_err().contains("asks for: model, n, yes, how"));
    assert!(given(json!({ "model": "x".repeat(2000) })).unwrap_err().contains("too long"));
    assert_eq!(super::said(&["a=1".into(), "b=x=y".into()]).unwrap(), said(json!({ "a": "1", "b": "x=y" })));
    assert!(super::said(&["a".into()]).is_err() && super::said(&["a=1".into(), "a=2".into()]).is_err());
}

#[test]
fn a_manifest_that_isnt_right_says_what_to_put_right() {
    let says = |m: Value| {
        let m: Result<Manifest, _> = serde_json::from_value(m);
        match m {
            Ok(m) => m.check().map_err(|e| format!("{e:#}")).err().unwrap_or_default(),
            Err(e) => e.to_string(),
        }
    };
    let ok = json!({ "name": "t", "version": "1", "description": "d" });
    let with = |k: &str, v: Value| {
        let mut m = ok.clone();
        m[k] = v;
        m
    };
    assert_eq!(says(ok.clone()), "");
    assert!(says(with("name", json!("My Plugin"))).contains("lower-case"));
    assert!(says(with("name", json!("../x"))).contains("lower-case"));
    assert!(says(with("version", json!(""))).contains("version"));
    assert!(says(with("description", json!(""))).contains("description"));
    assert!(says(with("colour", json!("red"))).contains("unknown field"));
    assert!(says(with("inputs", json!([{ "name": "a", "kind": "text" }, { "name": "a", "kind": "text" }]))).contains("two inputs"));
    assert!(says(with("inputs", json!([{ "name": "a", "kind": "choice" }]))).contains("from 1 to 50 choices"));
    assert!(says(with("inputs", json!([{ "name": "a", "kind": "number", "default": "x" }]))).contains("default of \"a\""));
    assert!(says(with("inputs", json!([{ "name": "A", "kind": "text" }]))).contains("lower-case"));
    assert!(says(with("inputs", json!([{ "name": "a", "kind": "text", "min": 1 }]))).contains("isn't a number"));
    assert!(says(with("inputs", (0..40).map(|i| json!({ "name": format!("a{i}"), "kind": "text" })).collect::<Vec<_>>().into())).contains("32 things at most"));
}

#[test]
fn plugins_are_found_in_folders_and_files() {
    let dir = std::env::temp_dir().join(format!("rendercraft-plugins-{}", safe::fresh()));
    let folder = dir.join("two");
    std::fs::create_dir_all(&folder).unwrap();
    let m = |n: &str| json!({ "name": n, "version": "1", "description": "d" }).to_string();
    std::fs::write(folder.join("plugin.json"), m("two")).unwrap();
    std::fs::write(folder.join("main.js"), "return 2;").unwrap();
    std::fs::write(dir.join("one.js"), format!("/*plugin {} */ return 1;", m("one"))).unwrap();
    let run = |p: &Plugin| p.run(&Map::new(), &mut echo).unwrap().result;
    assert_eq!((run(&Plugin::load(&folder).unwrap()), run(&Plugin::load(&dir.join("one.js")).unwrap())), (json!(2), json!(1)));
    assert_eq!(run(&find(dir.join("one.js").to_str().unwrap()).unwrap()), json!(1));
    // trouble is said, with where, and doesn't hide the rest
    std::fs::write(dir.join("three.js"), "return 3;").unwrap();
    std::fs::write(dir.join("four.js"), format!("/*plugin {} */", m("five"))).unwrap();
    let (found, trouble) = all(&[folder.clone(), dir.join("three.js"), dir.join("four.js"), dir.join("none.js")]);
    assert!(found.iter().any(|p| p.manifest.name == "two"));
    assert!(trouble.iter().any(|t| t.contains("three.js") && t.contains("begins with its manifest")), "{trouble:?}");
    assert!(trouble.iter().any(|t| t.contains("four.js should be called five")), "{trouble:?}");
    assert!(trouble.iter().any(|t| t.contains("there is no plugin at")), "{trouble:?}");
    assert!(read_folder(&dir).0.len() == 2 && read_folder(&dir).1.len() == 2);
    assert!(Plugin::installed("../etc").unwrap_err().to_string().contains("isn't the name of a plugin"));
    assert!(Plugin::installed("no-such-plugin-here").unwrap_err().to_string().contains("there is no plugin called"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_plugins_that_come_with_it_are_right() {
    for at in ["plugins/every-view", "plugins/try-finishes.js"] {
        let p = Plugin::load(Path::new(at)).unwrap_or_else(|e| panic!("{at}: {e:#}"));
        // (with what they need, they only ask for commands that exist)
        let given = if p.manifest.name == "every-view" { json!({ "model": "scene/room.sketchcraft" }) } else { json!({ "model": "scene/room.sketchcraft", "surface": "oak floor" }) };
        let mut asked = vec![];
        let mut host = |c: Value| {
            asked.push(c["cmd"].as_str().unwrap_or_default().to_string());
            Ok(match c["cmd"].as_str() {
                Some("open_model") => json!({ "views": [{ "name": "Sofa" }, { "name": "By/the door" }] }),
                Some("scene_info") => json!({ "materials": [{ "name": "oak floor" }] }),
                _ => json!({}),
            })
        };
        p.run(&said(given), &mut host).unwrap_or_else(|e| panic!("{at}: {e:#}"));
        assert!(asked.iter().all(|c| crate::commands::catalog().as_array().unwrap().iter().any(|t| t["name"] == c.as_str())) && asked.len() >= 4, "{asked:?}");
    }
}
