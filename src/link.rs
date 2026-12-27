//! Between the window and an assistant's `rendercraft mcp` (#91), when a person has switched it on.
//!
//! The window listens on this computer only (127.0.0.1, a port the system picks), and leaves the port and a secret in a file
//! only this person can read. The secret is new each time it's switched on, and the file goes when it's switched off. Both
//! ends prove they know the secret without sending it, so neither another program that listens on an old port nor a web page
//! that knocks learns anything. One assistant at a time. After that it's a line of JSON each way, asked and answered.

use crate::safe;
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const HELLO: &str = "RENDERCRAFT-1";
/// How long whoever knocks has to prove who they are.
const PATIENCE: Duration = Duration::from_secs(3);
/// The longest question, and the longest answer (there's a picture in some).
const MOST_ASKED: u64 = 1 << 20;
const MOST_SAID: u64 = 16 << 20;

#[derive(Serialize, Deserialize)]
struct Card {
    port: u16,
    secret: String,
}

fn place() -> Option<PathBuf> {
    Some(crate::setup::own_place()?.join("assistant.json"))
}

fn random() -> Result<String> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("this computer gave no random numbers: {e}"))?;
    Ok(b.iter().map(|b| format!("{b:02x}")).collect())
}

/// What only one who knows the secret can say to `nonce`.
fn proof(secret: &str, who: &str, nonces: [&str; 2]) -> String {
    Sha256::digest(format!("{secret}|{who}|{}|{}|{secret}", nonces[0], nonces[1])).iter().map(|b| format!("{b:02x}")).collect()
}

/// (It takes as long whichever letter is wrong.)
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (a, b)| d | (a ^ b)) == 0
}

/// A short line, within the time there is. It's read a byte at a time so that nothing after it is lost.
fn short_line(from: &mut TcpStream, until: Instant) -> Result<String> {
    let mut l = vec![];
    loop {
        let left = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()).context("it took too long")?;
        from.set_read_timeout(Some(left))?;
        let mut b = [0u8];
        ensure!(from.read(&mut b)? == 1, "it hung up");
        if b[0] == b'\n' {
            return Ok(String::from_utf8(l)?);
        }
        l.push(b[0]);
        ensure!(l.len() <= 200, "that isn't one of us");
    }
}

/// A line of JSON; None when the other end is gone.
fn json_line(from: &mut impl BufRead, most: u64) -> Result<Option<Value>> {
    let mut l = vec![];
    from.take(most).read_until(b'\n', &mut l)?;
    if l.is_empty() {
        return Ok(None);
    }
    ensure!(l.ends_with(b"\n"), "that message is too long, or was cut off");
    Ok(Some(serde_json::from_slice(&l)?))
}

/// A file only this person can read, whole or not at all.
fn write_private(at: &Path, text: &str) -> Result<()> {
    let folder = at.parent().context("nowhere to put it")?;
    std::fs::create_dir_all(folder)?;
    let scratch = folder.join(format!(".rendercraft-{}.part", safe::fresh()));
    let mut how = std::fs::OpenOptions::new();
    how.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut how, 0o600);
    // (on Windows it's in the person's own folder, which others can't read)
    how.open(&scratch)?.write_all(text.as_bytes())?;
    safe::put(&scratch, at, true)
}

/// The window's end, while it's switched on. Dropped, it's off: nobody is connected any more, and nobody can.
pub struct Host {
    secret: String,
    at: PathBuf,
    off: Arc<AtomicBool>,
    guest: Arc<Mutex<Option<TcpStream>>>,
}

impl Host {
    /// `answer` is asked on a thread of its own: (what's wanted, its arguments). `told` is called when someone comes or goes.
    pub fn open(answer: impl Fn(&str, Value) -> Value + Send + 'static, told: impl Fn() + Send + 'static) -> Result<Host> {
        Host::open_at(&place().context("this computer has no place to keep it")?, answer, told)
    }

    fn open_at(at: &Path, answer: impl Fn(&str, Value) -> Value + Send + 'static, told: impl Fn() + Send + 'static) -> Result<Host> {
        let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).context("nothing could be opened for an assistant to connect to")?;
        door.set_nonblocking(true)?;
        let host = Host { secret: random()?, at: at.into(), off: Arc::default(), guest: Arc::default() };
        write_private(at, &serde_json::to_string(&Card { port: door.local_addr()?.port(), secret: host.secret.clone() })?)?;
        let (secret, off, guest) = (host.secret.clone(), host.off.clone(), host.guest.clone());
        std::thread::spawn(move || {
            while !off.load(Ordering::SeqCst) {
                let Ok((s, _)) = door.accept() else {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                };
                // (who can't say it, or not in time, is just hung up on)
                let Ok(s) = let_in(s, &secret) else { continue };
                {
                    let mut g = guest.lock().unwrap_or_else(|e| e.into_inner());
                    // (switched off while they were at the door)
                    if off.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(copy) = s.try_clone() else { continue };
                    *g = Some(copy);
                }
                told();
                let _ = attend(s, &answer, &off);
                *guest.lock().unwrap_or_else(|e| e.into_inner()) = None;
                told();
            }
        });
        Ok(host)
    }

    pub fn connected(&self) -> bool {
        self.guest.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.off.store(true, Ordering::SeqCst);
        if let Some(s) = self.guest.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = s.shutdown(Shutdown::Both);
        }
        // (another window may have put its own there since)
        if read_card(&self.at).is_ok_and(|c| c.secret == self.secret) {
            let _ = std::fs::remove_file(&self.at);
        }
    }
}

fn let_in(mut s: TcpStream, secret: &str) -> Result<TcpStream> {
    s.set_nonblocking(false)?;
    s.set_write_timeout(Some(Duration::from_secs(30)))?;
    let until = Instant::now() + PATIENCE;
    let hello = short_line(&mut s, until)?;
    let theirs = hello.strip_prefix(HELLO).map(str::trim).filter(|n| n.len() == 64 && n.bytes().all(|b| b.is_ascii_hexdigit())).context("that isn't one of us")?;
    let ours = random()?;
    writeln!(s, "{ours} {}", proof(secret, "window", [theirs, &ours]))?;
    ensure!(same(&short_line(&mut s, until)?, &proof(secret, "assistant", [theirs, &ours])), "they don't know the secret");
    s.write_all(b"in\n")?;
    s.set_read_timeout(None)?;
    Ok(s)
}

fn attend(s: TcpStream, answer: &impl Fn(&str, Value) -> Value, off: &AtomicBool) -> Result<()> {
    let mut to = s.try_clone()?;
    let mut from = BufReader::new(s);
    while let Some(mut q) = json_line(&mut from, MOST_ASKED)? {
        let args = q.get_mut("args").map(Value::take).unwrap_or_default();
        let said = answer(q["want"].as_str().unwrap_or_default(), args);
        if off.load(Ordering::SeqCst) {
            break;
        }
        writeln!(to, "{said}")?;
    }
    Ok(())
}

fn read_card(at: &Path) -> Result<Card> {
    Ok(serde_json::from_str(&safe::read_text(at, 1000)?)?)
}

/// The assistant's end.
pub struct Guest(BufReader<TcpStream>);

const OFF: &str = "no RenderCraft window lets an assistant in right now: ask the person to open RenderCraft and switch on \"Work with an assistant\" in its Edit menu";

impl Guest {
    pub fn knock() -> Result<Guest> {
        Guest::knock_at(&place().context(OFF)?)
    }

    fn knock_at(at: &Path) -> Result<Guest> {
        let card = read_card(at).ok().context(OFF)?;
        let mut s = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, card.port)), PATIENCE).ok().context(OFF)?;
        s.set_write_timeout(Some(PATIENCE))?;
        let until = Instant::now() + PATIENCE * 2;
        let ours = random()?;
        let shaken = (|| {
            writeln!(s, "{HELLO} {ours}")?;
            let said = short_line(&mut s, until)?;
            let (theirs, proved) = said.split_once(' ').context("that isn't RenderCraft")?;
            ensure!(same(proved, &proof(&card.secret, "window", [&ours, theirs])), "that isn't RenderCraft's window");
            writeln!(s, "{}", proof(&card.secret, "assistant", [&ours, theirs]))?;
            ensure!(short_line(&mut s, until)? == "in", "the window said no");
            Ok(())
        })();
        shaken.context("RenderCraft's window didn't let this assistant in (another one may be connected: one can be at a time)")?;
        s.set_read_timeout(Some(Duration::from_secs(300)))?;
        Ok(Guest(BufReader::new(s)))
    }

    pub fn ask(&mut self, want: &str, args: &Value) -> Result<Value> {
        let gone = "the window closed the connection: the person may have stopped it";
        writeln!(self.0.get_mut(), "{}", serde_json::json!({ "want": want, "args": args })).ok().context(gone)?;
        json_line(&mut self.0, MOST_SAID).ok().flatten().context(gone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn host(at: &Path) -> Host {
        Host::open_at(at, |want, args| json!({ "you said": want, "with": args }), || ()).unwrap()
    }

    fn folder() -> PathBuf {
        std::env::temp_dir().join(format!("rendercraft-link-{}", safe::fresh()))
    }

    #[test]
    fn an_assistant_is_let_in_answered_and_put_out() {
        let (dir, at) = (folder(), folder().join("a.json"));
        assert!(Guest::knock_at(&at).err().unwrap().to_string().contains("Edit menu"));
        let h = host(&at);
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&at).unwrap().permissions()) & 0o777, 0o600);
        let mut g = Guest::knock_at(&at).unwrap();
        assert_eq!(g.ask("x", &json!([1])).unwrap(), json!({ "you said": "x", "with": [1] }));
        assert!(h.connected());
        // one at a time
        assert!(Guest::knock_at(&at).is_err());
        assert!(g.ask("y", &json!({})).is_ok());
        let was = read_card(&at).unwrap();
        drop(h);
        assert!(g.ask("z", &json!({})).is_err() && !at.exists());
        // switched on again, it's another secret, and the old one is no use
        let h = host(&at);
        let now = read_card(&at).unwrap();
        assert_ne!(was.secret, now.secret);
        let old = at.with_file_name("old.json");
        write_private(&old, &serde_json::to_string(&Card { port: now.port, secret: was.secret }).unwrap()).unwrap();
        assert!(Guest::knock_at(&old).is_err() && !h.connected());
        drop(h);
        let _ = (std::fs::remove_dir_all(at.parent().unwrap()), std::fs::remove_dir_all(dir));
    }

    #[test]
    fn who_does_not_know_the_secret_gets_nothing_and_does_not_block_the_door() {
        let at = folder().join("a.json");
        let _h = host(&at);
        let port = read_card(&at).unwrap().port;
        for said in ["GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n".to_string(), format!("{HELLO} short\n"), "x".repeat(5000), format!("{HELLO} {}\nnot it\n", "a".repeat(64))] {
            let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            let _ = s.write_all(said.as_bytes());
            s.set_read_timeout(Some(PATIENCE * 2)).unwrap();
            let mut all = vec![];
            let _ = s.read_to_end(&mut all);
            let all = String::from_utf8_lossy(&all).into_owned();
            assert!(!all.contains("in\n") && !all.contains(&read_card(&at).unwrap().secret), "{all}");
        }
        assert!(Guest::knock_at(&at).is_ok());
        // a program that listens on the port but isn't the window learns nothing it could use
        let fake = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let card = at.with_file_name("fake.json");
        write_private(&card, &serde_json::to_string(&Card { port: fake.local_addr().unwrap().port(), secret: "s".into() }).unwrap()).unwrap();
        let t = std::thread::spawn(move || {
            let mut s = fake.accept().unwrap().0;
            let _ = short_line(&mut s, Instant::now() + PATIENCE);
            let _ = writeln!(s, "{} {}", "b".repeat(64), "c".repeat(64));
            let mut rest = String::new();
            let _ = s.read_to_string(&mut rest);
            rest
        });
        assert!(Guest::knock_at(&card).is_err());
        assert_eq!(t.join().unwrap(), "");
        std::fs::remove_dir_all(at.parent().unwrap()).unwrap();
    }
}
