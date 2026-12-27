//! `rendercraft mcp`: the same without a window, for an assistant to work (Model Context Protocol, over standard input and
//! output). Nothing listens on the network. Each tool is a command (see `commands`); this only speaks the protocol.

use crate::commands::{self, Session};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::io::{BufRead, Read, Write};

const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const ABOUT: &str = "RenderCraft draws realistic pictures and films of 3D models (.sketchcraft, .skp, .fbx, .obj, .glb, .gltf, .dxf) and of scenes saved from them (.rendercraft). Start with open_model: it says which views and lights there are (scene_info says more: its materials, which render_picture can change). Then render_picture, with few samples until it looks right. Lengths are meters, z is up, y is north. make_film comes back at once and works on; ask film_status how far it is. A minute of film can take hours. plugins and run_plugin list and run the user's installed plugins. To work in the window the user has open, use window_scene, change_window and see_window.";

fn wrong(id: Value, code: i32, what: &str) -> Option<Value> {
    Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": what } }))
}

pub struct Server {
    session: Session,
    /// the open window, once it has been asked for something
    window: std::cell::RefCell<Option<crate::link::Guest>>,
}

impl Server {
    fn new() -> Server {
        Server { session: Session::new(), window: Default::default() }
    }

    #[cfg(test)]
    fn busy(&self) -> bool {
        self.session.busy()
    }

    fn call(&self, name: &str, args: Value) -> Result<Vec<Value>> {
        match name {
            "open_model" | "scene_info" | "plugins" | "run_plugin" | "render_picture" | "save_scene" | "make_film" | "make_walkthrough" | "film_status" | "stop_film" => {
                let mut args = args;
                if name == "render_picture" {
                    // (an assistant is shown the picture, unless it says not)
                    if let Some(o) = args.as_object_mut() {
                        o.entry("image").or_insert(true.into());
                    }
                }
                let mut said = self.session.run(commands::named(name, args)?)?;
                Ok(match name {
                    "open_model" | "scene_info" | "plugins" => vec![text(&serde_json::to_string_pretty(&said)?)],
                    "render_picture" => {
                        let image = said.as_object_mut().and_then(|o| o.remove("image"));
                        std::iter::once(text(said["message"].as_str().unwrap_or_default())).chain(image).collect()
                    }
                    "make_film" | "make_walkthrough" => vec![text(said["message"].as_str().unwrap_or_default())],
                    "run_plugin" => vec![text(&serde_json::to_string_pretty(&said)?)],
                    _ => vec![text(&status(said)?)],
                })
            }
            "window_scene" | "change_window" | "see_window" => self.in_window(name, &args),
            "run" => self.run(args),
            _ => bail!("there is no tool called {name}"),
        }
    }

    /// Asks the open window, if the person lets an assistant in.
    fn in_window(&self, name: &str, args: &Value) -> Result<Vec<Value>> {
        let mut to = self.window.borrow_mut();
        if to.is_none() {
            *to = Some(crate::link::Guest::knock()?);
        }
        let Some(guest) = to.as_mut() else { bail!("there is no window") };
        let mut said = match guest.ask(name, args) {
            Ok(said) => said,
            Err(e) => {
                // (it isn't knocked again by itself: the person may just have stopped it)
                *to = None;
                return Err(e);
            }
        };
        if let Some(e) = said["error"].as_str() {
            bail!("{e}");
        }
        match said["content"].take() {
            Value::Array(all) => Ok(all),
            _ => bail!("the window gave no answer"),
        }
    }

    /// A list of commands, in order; the answers come as one text, and the pictures asked for after it.
    fn run(&self, args: Value) -> Result<Vec<Value>> {
        let list = args.get("commands").and_then(Value::as_array).context("run needs commands: a list of objects, each with its name in \"cmd\"")?;
        if let Some(i) = list.iter().position(|c| c["cmd"] == "wait_film") {
            bail!("command {} (wait_film) is for scripts: here, ask film_status how far the film is", i + 1);
        }
        let mut answers = self.session.run_all(list.clone())?;
        let pictures: Vec<Value> = answers.iter_mut().filter_map(|a| a.as_object_mut()?.remove("image")).collect();
        Ok(std::iter::once(text(&serde_json::to_string_pretty(&answers)?)).chain(pictures).collect())
    }

    /// The answer to one message, if it wants one.
    fn answer(&self, line: &str) -> Option<Value> {
        let Ok(m) = serde_json::from_str::<Value>(line) else { return wrong(Value::Null, -32700, "that isn't JSON") };
        let id = m.get("id").filter(|i| !i.is_null())?.clone();
        // (an answer, to something never asked)
        let method = m.get("method")?.as_str()?;
        let result = match method {
            "initialize" => {
                let asked = m["params"]["protocolVersion"].as_str().unwrap_or_default();
                let version = VERSIONS.iter().find(|v| **v == asked).unwrap_or(&VERSIONS[0]);
                json!({ "protocolVersion": version, "capabilities": { "tools": {} }, "serverInfo": { "name": "rendercraft", "title": "RenderCraft", "version": env!("CARGO_PKG_VERSION") }, "instructions": ABOUT })
            }
            "ping" => json!({}),
            "tools/list" => json!({ "tools": tools() }),
            "tools/call" => {
                let args = m["params"].get("arguments").cloned().unwrap_or_else(|| json!({}));
                // (what goes wrong is for the one who asked to read, and put right)
                match self.call(m["params"]["name"].as_str().unwrap_or_default(), args) {
                    Ok(content) => json!({ "content": content, "isError": false }),
                    Err(e) => json!({ "content": [text(&format!("{e:#}"))], "isError": true }),
                }
            }
            _ => return wrong(id, -32601, "there is no such method"),
        };
        Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    }
}

/// What film_status says, as text: a note first if there is one.
fn status(mut said: Value) -> Result<String> {
    let note = said.as_object_mut().and_then(|o| o.remove("message")).and_then(|m| m.as_str().map(str::to_string));
    if said["state"] == "none" {
        return Ok(note.unwrap_or_default());
    }
    let said = serde_json::to_string_pretty(&said)?;
    Ok(note.map_or(said.clone(), |n| format!("{n}\n{said}")))
}

fn text(t: &str) -> Value {
    json!({ "type": "text", "text": t })
}

fn tools() -> Value {
    let mut all: Vec<Value> = commands::catalog().as_array().cloned().unwrap_or_default().into_iter().filter(|t| !["wait_film", "commands"].contains(&t["name"].as_str().unwrap_or_default())).collect();
    all.extend(commands::window_tools().as_array().cloned().unwrap_or_default());
    all.push(json!({
        "name": "run",
        "description": "Does a list of commands in order, and stops at the first that goes wrong, saying which. Each command is an object with its name in cmd, like the tools' (open_model, render_picture, make_film, film_status, stop_film) with the same arguments; {\"cmd\": \"commands\"} lists them all. Pictures come back only if a command says image: true.",
        "inputSchema": { "type": "object", "properties": { "commands": { "type": "array", "description": "what to do, in order", "items": { "type": "object", "required": ["cmd"], "properties": { "cmd": { "type": "string", "description": "the command's name" } } } } }, "required": ["commands"] },
        "annotations": { "readOnlyHint": false, "openWorldHint": false },
    }));
    Value::Array(all)
}

/// Until whoever started it is gone.
/// The longest message that's read. What can be asked for takes a few thousand letters.
const LONGEST_LINE: u64 = 4 << 20;

/// The next message; Some(None) for one that's too long, which is passed over without being kept.
pub fn line(from: &mut impl BufRead) -> Result<Option<Option<String>>> {
    let mut l = Vec::new();
    if from.by_ref().take(LONGEST_LINE).read_until(b'\n', &mut l)? == 0 {
        return Ok(None);
    }
    if l.len() as u64 == LONGEST_LINE && !l.ends_with(b"\n") {
        from.skip_until(b'\n')?;
        return Ok(Some(None));
    }
    Ok(Some(Some(String::from_utf8_lossy(&l).into_owned())))
}

pub fn run() -> Result<()> {
    let server = Server::new();
    let mut out = std::io::stdout().lock();
    let mut input = std::io::stdin().lock();
    while let Some(line) = line(&mut input)? {
        let answer = match &line {
            Some(l) if l.trim().is_empty() => None,
            Some(l) => server.answer(l),
            None => wrong(Value::Null, -32600, "that message is too long"),
        };
        if let Some(a) = answer {
            writeln!(out, "{a}")?;
            out.flush()?;
        }
    }
    // a film that's half done is given up, and leaves nothing
    server.session.finish(false);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{base64, may_write, plain};
    use crate::trace::Card;
    use crate::{place, safe};
    use std::collections::HashSet;
    use std::path::Path;

    fn ask(s: &Server, method: &str, params: Value) -> Value {
        s.answer(&json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params }).to_string()).unwrap()
    }

    fn call(s: &Server, name: &str, args: Value) -> (bool, Vec<Value>) {
        let a = ask(s, "tools/call", json!({ "name": name, "arguments": args }));
        (a["result"]["isError"] == true, a["result"]["content"].as_array().unwrap().clone())
    }

    #[test]
    fn it_speaks_the_protocol() {
        let s = Server::new();
        let hello = ask(&s, "initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } }));
        assert!(hello["result"]["protocolVersion"] == "2025-06-18" && hello["id"] == 7 && hello["result"]["serverInfo"]["name"] == "rendercraft");
        assert!(ask(&s, "initialize", json!({ "protocolVersion": "1999" }))["result"]["protocolVersion"] == VERSIONS[0]);
        assert!(s.answer(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        assert!(s.answer("{oh").unwrap()["error"]["code"] == -32700 && ask(&s, "resources/list", json!({}))["error"]["code"] == -32601);
        assert!(ask(&s, "ping", json!({}))["result"] == json!({}));
        let list = ask(&s, "tools/list", json!({}));
        let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["open_model", "scene_info", "render_picture", "save_scene", "make_film", "make_walkthrough", "film_status", "stop_film", "plugins", "run_plugin", "window_scene", "change_window", "see_window", "run"]);
        assert!(call(&s, "nothing", json!({})).0 && !call(&s, "film_status", json!({})).0);
        assert_eq!([base64(b"M"), base64(b"Ma"), base64(b"Man")], ["TQ==", "TWE=", "TWFu"]);
    }

    #[test]
    fn it_draws_films_and_stops() {
        if Card::open().is_err() {
            return println!("no graphics card here: not tested");
        }
        let dir = std::env::temp_dir().join(format!("rendercraft-mcp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let at = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let s = Server::new();
        let room = "scene/room.sketchcraft";
        let (bad, said) = call(&s, "open_model", json!({ "model": room }));
        let about: Value = serde_json::from_str(said[0]["text"].as_str().unwrap()).unwrap();
        assert!(!bad && about["views"][0]["name"] == "Sofa" && about["lights"].as_array().unwrap().iter().any(|l| l["name"] == "Table lamp"), "{about}");
        // (the whole room, and neither its lamps nor the ground around it)
        let wide = about["to"][0].as_f64().unwrap() - about["from"][0].as_f64().unwrap();
        assert!((4.0..20.0).contains(&wide), "{about}");
        let small = json!({ "model": room, "size": [160, 90], "samples": 4, "time": "night" });
        let with = |more: Value| Value::Object(small.as_object().unwrap().clone().into_iter().chain(more.as_object().unwrap().clone()).collect());
        let (bad, said) = call(&s, "render_picture", with(json!({ "save_to": at("a.png"), "lights": [{ "name": "table lamp", "on": false }], "add_lights": [{ "kind": "panel", "at": [3.2, 4.2, 1.5], "aim": [3.2, 0.0, 1.5], "color": "#2050ff" }, { "kind": "spotlight", "at": [2.4, 2.5, 2.3] }] })));
        assert!(!bad && said[1]["mimeType"] == "image/jpeg" && said[1]["data"].as_str().unwrap().starts_with("/9j/"), "{:?}", said[0]);
        assert_eq!(image::open(at("a.png")).unwrap().width(), 160);
        // what's wrong is said so that it can be put right
        for (args, says) in [(json!({ "save_to": at("a.png") }), "replace: true"), (json!({ "save_to": at("a.txt") }), ".png"), (json!({ "view": "Attic" }), "Sofa"), (json!({ "lights": [{ "name": "Sun" }] }), "Floor lamp"), (json!({ "model": "no.skp" }), "there is no")] {
            let (bad, said) = call(&s, "render_picture", with(args));
            assert!(bad && said[0]["text"].as_str().unwrap().contains(says), "{said:?}");
        }
        let (bad, said) = call(&s, "make_film", with(json!({ "save_to": at("b.gif"), "seconds": 1, "camera_points": [{ "at": 0 }, { "at": 1, "target": [2.0, 4.0, 1.0] }], "light_points": [{ "at": 0, "time": "day" }, { "at": 1, "time": "night" }] })));
        assert!(!bad, "{said:?}");
        assert!(call(&s, "render_picture", small.clone()).0 || !s.busy());
        while s.busy() {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(call(&s, "film_status", json!({})).1[0]["text"].as_str().unwrap().contains("\"done\"") && Path::new(&at("b.gif")).exists());
        assert!(!call(&s, "make_film", with(json!({ "save_to": at("c.mp4"), "seconds": 60, "move": "pan-left", "day": true }))).0);
        assert!(!call(&s, "stop_film", json!({})).0);
        while s.busy() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!Path::new(&at("c.mp4")).exists() && std::fs::read_dir(&dir).unwrap().count() == 2);
        assert!(call(&s, "make_film", with(json!({ "save_to": at("d.mp4"), "move": "fly" }))).1[0]["text"].as_str().unwrap().contains("go-round"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn passes_beside_a_picture_dont_write_over_what_was_there() {
        if Card::open().is_err() {
            return println!("no graphics card here: not tested");
        }
        let dir = std::env::temp_dir().join(format!("rendercraft-mcp-passes-{}", safe::fresh()));
        std::fs::create_dir_all(&dir).unwrap();
        let theirs = dir.join("p depth.png");
        std::fs::write(&theirs, b"someone's").unwrap();
        let s = Server::new();
        let to = dir.join("p.png").to_string_lossy().into_owned();
        let (bad, said) = call(&s, "render_picture", json!({ "model": "scene/room.sketchcraft", "size": [64, 36], "samples": 1, "passes": true, "replace": true, "save_to": to }));
        assert!(bad && said[0]["text"].as_str().unwrap().contains("wasn't made here"), "{said:?}");
        assert_eq!(std::fs::read(&theirs).unwrap(), b"someone's");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_real_sun_needs_a_place_to_be_at() {
        if Card::open().is_err() {
            return println!("no graphics card here: not tested");
        }
        let dir = std::env::temp_dir().join(format!("rendercraft-mcp-sun-{}", safe::fresh()));
        let located = place::tests::located_room(&dir, 15.0);
        let s = Server::new();
        let model = located.to_string_lossy().into_owned();
        let about: Value = serde_json::from_str(call(&s, "open_model", json!({ "model": model })).1[0]["text"].as_str().unwrap()).unwrap();
        assert!((about["location"]["lat"].as_f64().unwrap() + 23.5614).abs() < 1e-9 && about["location"]["north"] == 15.0, "{about}");
        let room: Value = serde_json::from_str(call(&s, "open_model", json!({ "model": "scene/room.sketchcraft" })).1[0]["text"].as_str().unwrap()).unwrap();
        assert!(room["location"].is_null());
        let draw = |model: &str, more: Value| call(&s, "render_picture", Value::Object(json!({ "model": model, "size": [64, 36], "samples": 1 }).as_object().unwrap().clone().into_iter().chain(more.as_object().unwrap().clone()).collect()));
        // a model with a place has a real sun; "sun" said outright still wins
        let (bad, said) = draw(&model, json!({ "date": "2026-06-21", "clock": "13:00" }));
        // (the shared software card of a test machine can stall for a minute, at any of these pictures; what's tested here is where the sun is)
        let stalled = |said: &[Value]| said[0]["text"] == "the graphics card stopped answering";
        let slow = || println!("the graphics card here is too slow: not all tested");
        if stalled(&said) {
            return slow();
        }
        let expected = place::sun_at(&place::Spot { lat: -23.5614, lon: -46.6559, north: 15.0 }, place::Date::parse("2026-06-21").unwrap(), 13.0, place::zone(-46.6559, place::local_offset()));
        assert!(!bad && said[0]["text"].as_str().unwrap().starts_with(&format!("The sun is at {:.0}, {:.0}", expected[0], expected[1])), "{said:?}");
        let (bad, said) = draw(&model, json!({ "date": "2026-06-21", "sun": [100, 20] }));
        if stalled(&said) {
            return slow();
        }
        assert!(!bad && said[0]["text"].as_str().unwrap().starts_with("The sun is at 100, 20"), "{said:?}");
        // one without a place is told so, and a day that isn't one is too
        let (bad, said) = draw("scene/room.sketchcraft", json!({ "clock": "15:30" }));
        assert!(bad && said[0]["text"].as_str().unwrap().contains("doesn't say where it is"), "{said:?}");
        let (bad, said) = draw(&model, json!({ "date": "2026-02-31" }));
        assert!(bad && said[0]["text"].as_str().unwrap().contains("year-month-day"), "{said:?}");
        let (bad, said) = draw("scene/room.sketchcraft", json!({}));
        if stalled(&said) {
            return slow();
        }
        assert!(!bad, "{said:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn run_does_a_list_and_stops_at_the_first_trouble() {
        let s = Server::new();
        let (bad, said) = call(&s, "run", json!({ "commands": [{ "cmd": "film_status" }, { "cmd": "commands" }] }));
        let answers: Value = serde_json::from_str(said[0]["text"].as_str().unwrap()).unwrap();
        assert!(!bad && answers[0]["state"] == "none" && answers[1]["commands"].as_array().unwrap().len() >= 5, "{said:?}");
        let (bad, said) = call(&s, "run", json!({ "commands": [{ "cmd": "film_status" }, { "cmd": "make_film", "model": "no.skp" }, { "cmd": "film_status" }] }));
        let says = said[0]["text"].as_str().unwrap();
        assert!(bad && says.starts_with("command 2 (make_film) went wrong, after 1 done:") && says.contains("save_to"), "{says}");
        for args in [json!({}), json!({ "commands": [{ "cmd": "wait_film" }] }), json!({ "commands": [{ "cmd": "fly" }] })] {
            assert!(call(&s, "run", args).0);
        }
        assert!(call(&s, "film_status", json!({})).1[0]["text"].as_str().unwrap().starts_with("No film"));
        if Card::open().is_ok() {
            let (bad, said) = call(&s, "run", json!({ "commands": [{ "cmd": "render_picture", "model": "scene/room.sketchcraft", "size": [64, 36], "samples": 1, "image": true }, { "cmd": "film_status" }] }));
            assert!(!bad && said[1]["mimeType"] == "image/jpeg" && !said[0]["text"].as_str().unwrap().contains("/9j/"), "{said:?}");
        }
    }

    #[test]
    fn only_what_was_made_here_is_written_over() {
        let dir = std::env::temp_dir().join(format!("rendercraft-mcp-{}", safe::fresh()));
        let (theirs, ours) = (dir.join("holiday.png"), dir.join("ours.png"));
        safe::write(&theirs, b"").unwrap();
        safe::write(&ours, b"").unwrap();
        // (however it's written)
        let made = HashSet::from([plain(&dir.join(".").join("ours.png"))]);
        let may = |to: &Path, replace| may_write(to, &["png"], replace, &made).map_err(|e| e.to_string());
        assert!(may(&theirs, true).unwrap_err().contains("wasn't made here"));
        assert!(may(&ours, false).unwrap_err().contains("replace: true"));
        assert!(may(&ours, true).is_ok() && may(&dir.join("new.png"), false).is_ok());
        assert!(may(&dir.join("no/new.png"), false).unwrap_err().contains("no folder"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_message_without_end_is_passed_over() {
        let long = vec![b'x'; 2 * LONGEST_LINE as usize];
        let mut all = &[b"one\n", &long[..], b"\ntwo"].concat()[..];
        assert_eq!(line(&mut all).unwrap(), Some(Some("one\n".into())));
        assert_eq!(line(&mut all).unwrap(), Some(None));
        assert_eq!(line(&mut all).unwrap(), Some(Some("two".into())));
        assert_eq!(line(&mut all).unwrap(), None);
    }
}
