//! Newer versions of this app: is there one, and putting it in place of this one. It asks GitHub, where the releases are, and
//! sends nothing but the question.

use anyhow::{anyhow, bail, ensure, Context, Result};
use minisign_verify::{PublicKey, Signature};
use sha2::{Digest, Sha256};
use std::ffi::OsString;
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

/// What new versions are signed with (minisign). The other half isn't on GitHub or on any build machine: whoever gets hold of
/// the account can put up a release, but not one that this takes. See packaging/sign.sh.
const KEY: &str = include_str!("../packaging/update.pub");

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

/// Is `body` the file that was signed as `name`? (That says which version it is, and for what kind of computer: another one
/// won't do, even one that was signed too.)
fn signed(key: &str, body: &[u8], signature: &str, name: &str) -> Result<()> {
    let key = PublicKey::decode(key.trim()).map_err(|_| anyhow!("this copy has no key to check new versions with"))?;
    let s = Signature::decode(signature).map_err(|_| anyhow!("the new version isn't signed as it should be, so it wasn't used"))?;
    key.verify(body, &s, false).map_err(|_| anyhow!("the new version isn't signed by RenderCraft's maker, so it wasn't used"))?;
    ensure!(s.trusted_comment() == name, "what was signed is another version, so it wasn't used");
    Ok(())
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

/// How this copy was installed, when the system keeps account of its files (Linux): it is updated the same way, and never by
/// putting another program where the system's own is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Package {
    Deb,
    Rpm,
}

impl Package {
    /// Each package brings a file that says what it is (packaging/linux.sh), found from where the program is: a copy that
    /// was unpacked somewhere else on the same computer isn't the package's.
    fn of(exe: &Path) -> Option<Package> {
        let says = std::fs::read_to_string(exe.parent()?.parent()?.join("share/rendercraft/package")).ok()?;
        match says.trim() {
            "deb" => Some(Package::Deb),
            "rpm" => Some(Package::Rpm),
            _ => None,
        }
    }

    pub fn this() -> Option<Package> {
        Package::of(&std::env::current_exe().ok()?)
    }

    /// What to do to have `version`.
    pub fn how(self, version: &str) -> String {
        let (kind, with) = match self {
            Package::Deb => ("deb", "apt"),
            Package::Rpm => ("rpm", "dnf"),
        };
        let file = format!("RenderCraft-{version}-linux-x86_64.{kind}");
        format!("This copy came as a .{kind} package, so it's updated with one: download {file} and open it, or run sudo {with} install ./{file}")
    }
}

/// The page of a release, with all its files.
pub fn page(version: &str) -> String {
    format!("https://github.com/jasonsutter87/rendercraft/releases/tag/v{version}")
}

/// What is replaced: the whole .app on a Mac, else the program.
fn this(exe: &Path) -> Result<PathBuf> {
    ensure!(Package::of(exe).is_none(), "this copy came as a package, so it's updated with one");
    if !cfg!(target_os = "macos") {
        return Ok(exe.to_path_buf());
    }
    let app = exe.ancestors().nth(3).filter(|a| a.extension().is_some_and(|e| e == "app")).context("this copy isn't an app that can be replaced")?;
    // where macOS runs an app from that was never moved out of the download
    ensure!(!app.starts_with("/Volumes") && !app.components().any(|c| c.as_os_str() == "AppTranslocation"), "drag RenderCraft to your Applications folder first, and open it from there");
    Ok(app.to_path_buf())
}

/// The other files that come with a version, by name and what's in them: on Windows the ones beside the program, which it
/// may need (the shader compiler), and the notices.
type Others = Vec<(OsString, Vec<u8>)>;

/// Takes the new version out of what was downloaded, to `to`, and on Windows what comes with it.
fn unpack(file: &Path, work: &Path, to: &Path) -> Result<Others> {
    if cfg!(target_os = "macos") {
        let disk = work.join("disk");
        std::fs::create_dir_all(&disk)?;
        run("opening the download", Command::new("/usr/bin/hdiutil").args(["attach", "-quiet", "-nobrowse", "-readonly", "-mountpoint"]).arg(&disk).arg(file))?;
        let copied = run("copying the new version", Command::new("/usr/bin/ditto").arg(disk.join("RenderCraft.app")).arg(to));
        let _ = run("closing the download", Command::new("/usr/bin/hdiutil").args(["detach", "-quiet", "-force"]).arg(&disk));
        copied?;
        return run("checking the new version", Command::new("/usr/bin/codesign").args(["--verify", "--strict"]).arg(to)).map(|()| vec![]);
    }
    // (Windows has had it since 2018, and it opens .zip there)
    let tar = if cfg!(windows) { PathBuf::from(std::env::var_os("SystemRoot").context("no Windows folder")?).join("System32").join("tar.exe") } else { "tar".into() };
    run("opening the download", Command::new(tar).arg("-xf").arg(file).arg("-C").arg(work))?;
    let inside = work.join(if cfg!(windows) { "RenderCraft/RenderCraft.exe" } else { "rendercraft/rendercraft" });
    std::fs::copy(&inside, to)?;
    if cfg!(windows) { others(inside.parent().context("no folder")?, &inside) } else { Ok(vec![]) }
}

/// What else is in `folder` beside `program`.
fn others(folder: &Path, program: &Path) -> Result<Others> {
    let mut all = vec![];
    for e in std::fs::read_dir(folder)? {
        let e = e?;
        if e.file_type()?.is_file() && e.path() != program {
            all.push((e.file_name(), std::fs::read(e.path())?));
        }
    }
    Ok(all)
}

/// Puts each beside the app, with the one that was there kept as `.old-` till `tidy` (one in use can be moved, though it
/// can't be written over). The new version runs without them, if not as well: so one that can't be put there is left out.
fn put_others(app: &Path, others: &Others) {
    for (name, body) in others {
        let at = app.with_file_name(name);
        let Ok((next, old)) = beside(&at, "new").and_then(|n| Ok((n, beside(&at, "old")?))) else { continue };
        remove(&next);
        remove(&old);
        let put = std::fs::write(&next, body).and_then(|()| if at.exists() { std::fs::rename(&at, &old) } else { Ok(()) }).and_then(|()| std::fs::rename(&next, &at));
        if let Err(e) = put {
            eprintln!("rendercraft: {} wasn't updated: {e}", at.display());
            remove(&next);
            if !at.exists() {
                let _ = std::fs::rename(&old, &at);
            }
        }
    }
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
    let signature = get(&format!("{}.minisig", new.url), 4 << 10, 30).context("the new version isn't signed, so it wasn't used")?;
    signed(KEY, &body, &String::from_utf8_lossy(&signature), &format!("RenderCraft-{}{MINE}", new.version))?;

    let work = private_folder()?;
    let file = work.join(format!("new{MINE}"));
    let unpacked = std::fs::write(&file, &body).map_err(Into::into).and_then(|()| unpack(&file, &work, &next));
    remove(&work);
    let others = match unpacked {
        Ok(o) => o,
        Err(e) => {
            remove(&next);
            return Err(e);
        }
    };
    swap(&app, &next, &old)?;
    put_others(&app, &others);
    #[cfg(windows)]
    if app.with_file_name("uninstall.exe").exists() {
        // (only what Settings › Apps says: the new version is in place either way)
        if let Err(e) = list_version(INSTALLED, &new.version) {
            eprintln!("rendercraft: {e:#}");
        }
    }
    Ok(app)
}

/// Where the installer (packaging/windows.nsi) told Windows about this app.
#[cfg(windows)]
const INSTALLED: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\RenderCraft";

/// The version that Windows lists under Settings › Apps.
#[cfg(windows)]
fn list_version(key: &str, version: &str) -> Result<()> {
    let reg = PathBuf::from(std::env::var_os("SystemRoot").context("no Windows folder")?).join("System32").join("reg.exe");
    run("telling Windows the version", Command::new(reg).args(["add", key, "/v", "DisplayVersion", "/d", version, "/f"]))
}

/// A new folder that only this person can get into. The temporary folder can be everyone's (Linux): in one that somebody
/// made there beforehand, they could change the download after it was checked.
fn private_folder() -> Result<PathBuf> {
    let at = std::env::temp_dir().join(format!("rendercraft-update-{}", crate::safe::fresh()));
    #[allow(unused_mut)]
    let mut how = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut how, 0o700);
    // (it fails when there is something of that name)
    how.create(&at).with_context(|| format!("couldn't make {}", at.display()))?;
    Ok(at)
}

/// Puts `next` where `app` is, which is kept as `old`: until the new one has shown that it starts (`tidy`).
fn swap(app: &Path, next: &Path, old: &Path) -> Result<()> {
    // in one step where that can be done: whatever happens then, there is always one of them in place
    if exchange(app, next).is_ok() {
        let _ = std::fs::rename(next, old);
        return Ok(());
    }
    std::fs::rename(app, old).context("this version couldn't be moved aside")?;
    if let Err(e) = std::fs::rename(next, app) {
        remove(next);
        std::fs::rename(old, app).with_context(|| format!("the new version couldn't be put in place ({e}), and the one you had is now {}", old.display()))?;
        bail!("the new version couldn't be put in place: {e}");
    }
    Ok(())
}

/// Two files, or folders, each get the other's name at once.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn exchange(a: &Path, b: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let name = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(std::io::Error::other);
    let (a, b) = (name(a)?, name(b)?);
    // SAFETY: both are strings that end in a zero, and live until it's done
    #[cfg(target_os = "macos")]
    let done = unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) };
    #[cfg(target_os = "linux")]
    let done = unsafe { libc::renameat2(libc::AT_FDCWD, a.as_ptr(), libc::AT_FDCWD, b.as_ptr(), libc::RENAME_EXCHANGE) };
    if done == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn exchange(_: &Path, _: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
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

/// Once this version has shown that it starts: the one before it goes.
pub fn tidy() {
    if let Some(app) = std::env::current_exe().ok().and_then(|e| this(&e).ok()) {
        tidy_up(&app);
    }
}

fn tidy_up(app: &Path) {
    let name = app.file_name().unwrap_or_default().to_string_lossy();
    // this is the one that was put aside, started by hand because an update broke off: it goes back to its place
    if let Some(home) = name.strip_prefix(".old-").map(|n| app.with_file_name(n)) {
        if home.symlink_metadata().is_err() {
            let _ = std::fs::rename(app, home);
        }
        return;
    }
    if let Ok(old) = beside(app, "old") {
        remove(&old);
    }
    if cfg!(windows) {
        tidy_others(app);
    }
}

/// The files that came with the version before (`put_others`), in the program's own folder.
fn tidy_others(app: &Path) {
    let Some(Ok(all)) = app.parent().map(std::fs::read_dir) else { return };
    for e in all.flatten() {
        if e.file_type().is_ok_and(|t| t.is_file()) && e.file_name().to_string_lossy().starts_with(".old-") {
            remove(&e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_with_it_is_put_beside_it_and_the_old_tidied_away() {
        let new = private_folder().unwrap();
        let here = private_folder().unwrap();
        let program = new.join("RenderCraft.exe");
        std::fs::write(&program, b"new program").unwrap();
        std::fs::write(new.join("dxcompiler.dll"), b"new compiler").unwrap();
        std::fs::write(new.join("NOTICES.txt"), b"new notices").unwrap();
        let mut o = others(&new, &program).unwrap();
        o.sort();
        assert_eq!(o.iter().map(|(n, _)| n.to_string_lossy().into_owned()).collect::<Vec<_>>(), ["NOTICES.txt", "dxcompiler.dll"]);

        let app = here.join("RenderCraft.exe");
        std::fs::write(&app, b"old program").unwrap();
        std::fs::write(here.join("NOTICES.txt"), b"old notices").unwrap();
        put_others(&app, &o);
        assert_eq!(std::fs::read(here.join("dxcompiler.dll")).unwrap(), b"new compiler");
        assert_eq!(std::fs::read(here.join("NOTICES.txt")).unwrap(), b"new notices");
        assert_eq!(std::fs::read(here.join(".old-NOTICES.txt")).unwrap(), b"old notices");
        assert_eq!(std::fs::read(&app).unwrap(), b"old program", "the program itself is swap's");
        tidy_others(&app);
        assert!(!here.join(".old-NOTICES.txt").exists() && here.join("NOTICES.txt").exists() && app.exists());
        remove(&new);
        remove(&here);
    }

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

    /// The names a release has (.github/workflows/apps.yml): the installers and packages are never taken for an update, and
    /// neither is another system's file. Every version that is out picks by the same three endings.
    #[test]
    fn of_a_releases_files_only_one_is_an_update() {
        let names = ["linux-x86_64.deb", "linux-x86_64.rpm", "linux-x86_64.tar.gz", "mac.dmg", "windows-setup.exe", "windows.zip", "x86_64.AppImage", "x86_64.AppImage.zsync"];
        for mine in ["-mac.dmg", "-windows.zip", "-linux-x86_64.tar.gz"] {
            assert_eq!(names.iter().filter(|n| format!("RenderCraft-9.0.0-{n}").ends_with(mine)).count(), 1, "{mine}");
        }
        let assets: Vec<_> = names.iter().map(|n| format!("RenderCraft-9.0.0-{n}")).map(|n| serde_json::json!({ "name": n, "browser_download_url": format!("{FROM}v9.0.0/{n}"), "digest": format!("sha256:{}", "ab".repeat(32)) })).collect();
        let n = newer(&serde_json::json!({ "tag_name": "v9.0.0", "assets": assets }), "0.3.2").unwrap();
        assert_eq!(n.url, format!("{FROM}v9.0.0/RenderCraft-9.0.0{MINE}"));
    }

    #[test]
    fn a_package_is_left_to_the_system() {
        let root = private_folder().unwrap();
        let (bin, share) = (root.join("usr/bin"), root.join("usr/share/rendercraft"));
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&share).unwrap();
        let exe = bin.join("rendercraft");
        std::fs::write(&exe, b"the package's").unwrap();
        assert_eq!(Package::of(&exe), None);
        let new = Newer { version: "9.0.0".into(), url: "https://localhost/never-asked".into(), digest: String::new() };
        for (says, is, command) in [("deb\n", Package::Deb, "sudo apt install ./RenderCraft-9.0.0-linux-x86_64.deb"), ("rpm\n", Package::Rpm, "sudo dnf install ./RenderCraft-9.0.0-linux-x86_64.rpm")] {
            std::fs::write(share.join("package"), says).unwrap();
            assert_eq!(Package::of(&exe), Some(is));
            assert!(is.how("9.0.0").ends_with(command));
            assert!(put(&new, &exe).unwrap_err().to_string().contains("came as a package"));
        }
        assert_eq!(std::fs::read(&exe).unwrap(), b"the package's");
        assert_eq!(std::fs::read_dir(&bin).unwrap().count(), 1, "nothing was left beside it");
        // one that was unpacked in their own folder still updates itself
        assert_eq!(Package::of(&root.join("home/bin/rendercraft")), None);
        remove(&root);
    }

    #[cfg(windows)]
    #[test]
    fn windows_is_told_the_version() {
        let key = format!(r"HKCU\Software\RenderCraft-test-{}", crate::safe::fresh());
        list_version(&key, "9.0.0").unwrap();
        let reg = |what: &str| Command::new("reg").args([what, &key]).args(if what == "delete" { &["/f"][..] } else { &[] }).output().unwrap();
        let said = String::from_utf8_lossy(&reg("query").stdout).into_owned();
        reg("delete");
        assert!(said.contains("DisplayVersion") && said.contains("9.0.0"), "{said}");
    }

    #[test]
    fn this_copy_can_check_the_versions_after_it() {
        PublicKey::decode(KEY.trim()).unwrap();
    }

    /// (signed with a key that was made for this and thrown away)
    #[test]
    fn only_what_was_signed_will_do() {
        let (key, ours, theirs) = (include_str!("testdata/key.pub"), include_str!("testdata/ours.minisig"), include_str!("testdata/theirs.minisig"));
        let (body, name) = (b"the new version", "RenderCraft-9.0.0-mac.dmg");
        signed(key, body, ours, name).unwrap();
        let says = |r: Result<()>| r.unwrap_err().to_string();
        assert!(says(signed(key, b"another version", ours, name)).contains("isn't signed by"));
        assert!(says(signed(key, body, theirs, name)).contains("isn't signed by"));
        assert!(says(signed(key, body, ours, "RenderCraft-9.1.0-mac.dmg")).contains("another version"));
        assert!(says(signed(key, body, &ours.replace("9.0.0", "9.1.0"), "RenderCraft-9.1.0-mac.dmg")).contains("isn't signed by"));
        assert!(says(signed(key, body, "", name)).contains("isn't signed as"));
        assert!(says(signed("untrusted comment: none\n", body, ours, name)).contains("no key"));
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
        let left = || std::fs::read_dir(app.parent().unwrap()).unwrap().count();
        assert_eq!(left(), 2);
        tidy_up(&app);
        assert_eq!(left(), 1);
    }

    #[test]
    fn one_version_is_always_in_place() {
        let dir = private_folder().unwrap();
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&dir.metadata().unwrap().permissions()) & 0o777, 0o700);
        let (app, next, old) = (dir.join("App"), dir.join(".new-App"), dir.join(".old-App"));
        let is = |p: &Path, what: &str| std::fs::read_to_string(p.join("version")).is_ok_and(|v| v == what);
        for (p, v) in [(&app, "1"), (&next, "2")] {
            std::fs::create_dir(p).unwrap();
            std::fs::write(p.join("version"), v).unwrap();
        }
        swap(&app, &next, &old).unwrap();
        assert!(is(&app, "2") && is(&old, "1") && !next.exists());
        // nothing to put there: what was there stays
        assert!(swap(&app, &next, &dir.join("aside")).is_err());
        assert!(is(&app, "2"));
        // broken off half way, and the old one started by hand
        remove(&app);
        tidy_up(&old);
        assert!(is(&app, "1") && !old.exists());
        // and only a version that starts throws away the one before
        std::fs::create_dir(&old).unwrap();
        tidy_up(&app);
        assert!(is(&app, "1") && !old.exists());
        remove(&dir);
    }
}
