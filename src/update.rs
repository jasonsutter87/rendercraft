//! Newer versions of this app: is there one, and putting it in place of this one. It asks GitHub, where the releases are, and
//! sends nothing but the question.

use anyhow::{bail, ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const LATEST: &str = "https://api.github.com/repos/jasonsutter87/rendercraft/releases/latest";
/// Nothing is taken from anywhere else.
const FROM: &str = "https://github.com/jasonsutter87/rendercraft/releases/download/";
const BIGGEST: u64 = 300 << 20;
/// Which of a release's files is for this computer.
const MINE: &str = if cfg!(target_os = "macos") { "-mac.dmg" } else if cfg!(windows) { "-windows.zip" } else { "-linux-x86_64.tar.gz" };

#[derive(Clone, Debug, PartialEq)]
pub struct Newer {
    pub version: String,
    url: String,
    /// SHA-256, as GitHub worked it out when the file was put there
    digest: String,
}

fn numbers(v: &str) -> Option<[u32; 3]> {
    let mut n = v.trim_start_matches('v').split('.').map(|p| p.parse().ok());
    let all = [n.next()??, n.next()??, n.next()??];
    n.next().is_none().then_some(all)
}

/// The release in GitHub's answer, if it's newer than `than` and has something for this computer.
fn newer(answer: &serde_json::Value, than: &str) -> Option<Newer> {
    let version = answer["tag_name"].as_str()?.trim_start_matches('v').to_string();
    if answer["draft"] == true || answer["prerelease"] == true || numbers(&version)? <= numbers(than)? {
        return None;
    }
    let file = answer["assets"].as_array()?.iter().find(|a| a["name"].as_str().is_some_and(|n| n.ends_with(MINE)))?;
    let (url, digest) = (file["browser_download_url"].as_str()?, file["digest"].as_str()?.strip_prefix("sha256:")?);
    (url.starts_with(FROM) && !url.contains("..") && digest.len() == 64).then(|| Newer { version, url: url.into(), digest: digest.to_lowercase() })
}

pub fn get(url: &str, most: u64, time: u64) -> Result<Vec<u8>> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(time))).https_only(true).user_agent("RenderCraft").build().into();
    let mut body = Vec::new();
    agent.get(url).call()?.body_mut().as_reader().take(most + 1).read_to_end(&mut body)?;
    ensure!(body.len() as u64 <= most, "more came than there should be");
    Ok(body)
}

/// Is there a newer version? None too when there's no answer: that is no trouble of theirs. `RENDERCRAFT_NO_UPDATES` keeps
/// it from asking.
pub fn look() -> Option<Newer> {
    if std::env::var_os("RENDERCRAFT_NO_UPDATES").is_some() {
        return None;
    }
    newer(&serde_json::from_slice(&get(LATEST, 4 << 20, 15).ok()?).ok()?, env!("CARGO_PKG_VERSION"))
}

fn run(what: &str, how: &mut Command) -> Result<()> {
    let out = how.output().with_context(|| format!("{what} didn't start"))?;
    ensure!(out.status.success(), "{what} failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    Ok(())
}

/// What is replaced: the whole .app on a Mac, else the program.
fn this(exe: &Path) -> Result<PathBuf> {
    if !cfg!(target_os = "macos") {
        return Ok(exe.to_path_buf());
    }
    let app = exe.ancestors().nth(3).filter(|a| a.extension().is_some_and(|e| e == "app")).context("this copy isn't an app that can be replaced")?;
    // where macOS runs an app from that was never moved out of the download
    ensure!(!app.starts_with("/Volumes") && !app.components().any(|c| c.as_os_str() == "AppTranslocation"), "drag RenderCraft to your Applications folder first, and open it from there");
    Ok(app.to_path_buf())
}

/// Takes the new version out of what was downloaded, to `to`.
fn unpack(file: &Path, work: &Path, to: &Path) -> Result<()> {
    if cfg!(target_os = "macos") {
        let disk = work.join("disk");
        std::fs::create_dir_all(&disk)?;
        run("opening the download", Command::new("/usr/bin/hdiutil").args(["attach", "-quiet", "-nobrowse", "-readonly", "-mountpoint"]).arg(&disk).arg(file))?;
        let copied = run("copying the new version", Command::new("/usr/bin/ditto").arg(disk.join("RenderCraft.app")).arg(to));
        let _ = run("closing the download", Command::new("/usr/bin/hdiutil").args(["detach", "-quiet", "-force"]).arg(&disk));
        copied?;
        return run("checking the new version", Command::new("/usr/bin/codesign").args(["--verify", "--strict"]).arg(to));
    }
    // (Windows has had it since 2018, and it opens .zip there)
    let tar = if cfg!(windows) { PathBuf::from(std::env::var_os("SystemRoot").context("no Windows folder")?).join("System32").join("tar.exe") } else { "tar".into() };
    run("opening the download", Command::new(tar).arg("-xf").arg(file).arg("-C").arg(work))?;
    let inside = work.join(if cfg!(windows) { "RenderCraft/RenderCraft.exe" } else { "rendercraft/rendercraft" });
    std::fs::copy(inside, to)?;
    Ok(())
}

fn remove(at: &Path) {
    let _ = if at.is_dir() { std::fs::remove_dir_all(at) } else { std::fs::remove_file(at) };
}

/// Beside the app: where the old one goes, since a program that runs can be moved but not always removed.
fn beside(app: &Path, what: &str) -> Result<PathBuf> {
    let name = app.file_name().context("no name")?.to_string_lossy();
    Ok(app.with_file_name(format!(".{what}-{name}")))
}

/// Puts the new version where this one is. If anything goes wrong on the way, this one stays.
fn put(new: &Newer, exe: &Path) -> Result<PathBuf> {
    let app = this(exe)?;
    let (next, old) = (beside(&app, "new")?, beside(&app, "old")?);
    remove(&next);
    remove(&old);
    // (found out now, and not after the download)
    std::fs::write(&next, b"").with_context(|| format!("RenderCraft can't change the folder it's in ({})", app.parent().unwrap_or(&app).display()))?;
    remove(&next);
    let body = get(&new.url, BIGGEST, 900).context("the download stopped")?;
    let got: String = Sha256::digest(&body).iter().map(|b| format!("{b:02x}")).collect();
    ensure!(got == new.digest, "what was downloaded isn't what was released, so it wasn't used");

    // Our own folder, with an unguessable name, that only we can enter (BURN1T-004/MBK-003). `create_dir`
    // fails if someone made it first, and 0700 keeps others out, so no one can swap the archive for theirs
    // after we've checked it.
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let work = std::env::temp_dir().join(format!("rendercraft-update-{}-{stamp:x}", std::process::id()));
    remove(&work);
    std::fs::create_dir(&work).context("couldn't make a private folder to unpack the update in")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&work, std::fs::Permissions::from_mode(0o700))?;
    }
    let file = work.join(format!("new{MINE}"));
    let unpacked = std::fs::write(&file, &body).map_err(anyhow::Error::from).and_then(|()| {
        // the bytes we're about to unpack are the bytes we checked, not something swapped in behind us
        let back = std::fs::read(&file)?;
        let same: String = Sha256::digest(&back).iter().map(|b| format!("{b:02x}")).collect();
        ensure!(same == new.digest, "the update changed on disk before it could be used, so it wasn't");
        unpack(&file, &work, &next)
    });
    remove(&work);
    if let Err(e) = unpacked {
        remove(&next);
        return Err(e);
    }
    std::fs::rename(&app, &old).context("this version couldn't be moved aside")?;
    if let Err(e) = std::fs::rename(&next, &app) {
        std::fs::rename(&old, &app).with_context(|| format!("the old version is now at {}", old.display()))?;
        bail!("the new version couldn't be put in place: {e}");
    }
    remove(&old);
    Ok(app)
}

/// Puts the new version in place of this one; `open` starts it.
pub fn install(new: &Newer) -> Result<PathBuf> {
    put(new, &std::env::current_exe()?)
}

pub fn open(app: &Path) -> Result<()> {
    if cfg!(target_os = "macos") {
        return run("starting the new version", Command::new("/usr/bin/open").arg("-n").arg(app));
    }
    Command::new(app).spawn()?;
    Ok(())
}

/// What an update left because it was still running.
pub fn tidy() {
    if let Some(old) = std::env::current_exe().ok().and_then(|e| this(&e).ok()).and_then(|a| beside(&a, "old").ok()) {
        remove(&old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(tag: &str, url: &str) -> serde_json::Value {
        serde_json::json!({ "tag_name": tag, "draft": false, "prerelease": false, "assets": [
            { "name": "SHA256SUMS", "browser_download_url": "x", "digest": "sha256:0" },
            { "name": format!("RenderCraft-9.0.0{MINE}"), "browser_download_url": url, "digest": format!("sha256:{}", "AB".repeat(32)) },
        ] })
    }

    #[test]
    fn only_a_newer_release_of_ours_will_do() {
        let ours = format!("{FROM}v9.0.0/RenderCraft-9.0.0{MINE}");
        let n = newer(&answer("v0.10.0", &ours), "0.9.3").unwrap();
        assert_eq!((n.version.as_str(), n.digest), ("0.10.0", "ab".repeat(32)));
        assert!(newer(&answer("v0.9.3", &ours), "0.9.3").is_none() && newer(&answer("v0.9.2", &ours), "0.9.3").is_none());
        assert!(newer(&answer("v1.0.0-rc1", &ours), "0.9.3").is_none() && newer(&answer("nightly", &ours), "0.9.3").is_none());
        assert!(newer(&answer("v1.0.0", "https://example.com/RenderCraft.dmg"), "0.9.3").is_none());
        assert!(newer(&answer("v1.0.0", &format!("{FROM}../../../../someone/else.dmg")), "0.9.3").is_none());
        assert!(newer(&serde_json::json!({ "message": "rate limit" }), "0.9.3").is_none());
        let mut draft = answer("v1.0.0", &ours);
        draft["draft"] = true.into();
        assert!(newer(&draft, "0.9.3").is_none());
    }

    /// The real thing, over the network: `RENDERCRAFT_TRY_UPDATE` is the program in a copy of the app, which is replaced by
    /// the latest release.
    #[test]
    fn a_copy_is_replaced_by_the_latest_release() {
        let Some(exe) = std::env::var_os("RENDERCRAFT_TRY_UPDATE").map(PathBuf::from) else { return };
        let n = newer(&serde_json::from_slice(&get(LATEST, 4 << 20, 15).unwrap()).unwrap(), "0.0.1").unwrap();
        let before = std::fs::read(&exe).unwrap();
        // the wrong file is never put in place
        let wrong = Newer { digest: "0".repeat(64), ..n.clone() };
        assert!(put(&wrong, &exe).unwrap_err().to_string().contains("isn't what was released"));
        assert!(std::fs::read(&exe).unwrap() == before);
        let app = put(&n, &exe).unwrap();
        assert!(std::fs::read(&exe).unwrap() != before);
        let left: Vec<_> = std::fs::read_dir(app.parent().unwrap()).unwrap().flatten().map(|f| f.file_name()).collect();
        assert_eq!(left.len(), 1, "{left:?}");
    }
}
