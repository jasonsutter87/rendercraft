//! Writing files without harming others.
//!
//! What is written is made under a new name beside where it goes, and only gets its own name once it's whole. So a save that is
//! broken off leaves what was there, and since the new name can't be guessed and has to be free, a link that someone put there
//! beforehand can't send the writing to another file.

use anyhow::{ensure, Context, Result};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const BEGINS: &str = ".rendercraft-";
const ENDS: &str = ".part";
/// Nothing is still being written after this long: it was broken off, and left behind.
const STALE: Duration = Duration::from_secs(24 * 3600);

/// A word that wasn't used before, and is hard to guess.
pub fn fresh() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{}-{now:x}-{:x}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed))
}

/// The folder a file is in.
fn folder(of: &Path) -> &Path {
    of.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."))
}

/// A new file beside `near`, to write what goes there in: `put` gives it its name.
pub fn scratch(near: &Path) -> Result<(File, PathBuf)> {
    let at = folder(near).join(format!("{BEGINS}{}{ENDS}", fresh()));
    // (it fails when there is something of that name, a link too)
    let file = File::create_new(&at).with_context(|| format!("couldn't write in {}", folder(near).display()))?;
    Ok((file, at))
}

/// Gives what was written in `scratch` its own name. Without `replace`, nothing that's there by now is written over.
pub fn put(scratch: &Path, to: &Path, replace: bool) -> Result<()> {
    let done = if replace { std::fs::rename(scratch, to).map_err(Into::into) } else { put_if_free(scratch, to) };
    if done.is_err() {
        let _ = std::fs::remove_file(scratch);
    }
    done.with_context(|| format!("couldn't write {}", to.display()))
}

fn put_if_free(scratch: &Path, to: &Path) -> Result<()> {
    // (a second name is only given if it's free, in one step; some disks, like most USB sticks, can't)
    if std::fs::hard_link(scratch, to).is_ok() {
        let _ = std::fs::remove_file(scratch);
        return Ok(());
    }
    ensure!(to.symlink_metadata().is_err(), "something of that name is there by now");
    Ok(std::fs::rename(scratch, to)?)
}

/// All of it or nothing.
pub fn write(to: &Path, bytes: &[u8]) -> Result<()> {
    std::fs::create_dir_all(folder(to)).with_context(|| format!("couldn't make {}", folder(to).display()))?;
    make(to, true, |f| Ok(f.write_all(bytes)?))
}

/// A picture, of the kind its name ends in.
pub fn picture(p: &image::RgbImage, to: &Path, replace: bool) -> Result<()> {
    let kind = image::ImageFormat::from_path(to).with_context(|| format!("{} isn't the name of a picture", to.display()))?;
    make(to, replace, |f| Ok(p.write_to(f, kind)?))
}

fn make(to: &Path, replace: bool, fill: impl FnOnce(&mut BufWriter<File>) -> Result<()>) -> Result<()> {
    let (file, at) = scratch(to)?;
    let mut file = BufWriter::new(file);
    // (on the disk before it takes the place of anything: a power cut could leave an empty file otherwise)
    let done = fill(&mut file).and_then(|()| Ok(file.flush()?)).and_then(|()| Ok(file.get_ref().sync_all()?));
    drop(file);
    if let Err(e) = done {
        let _ = std::fs::remove_file(&at);
        return Err(e).with_context(|| format!("couldn't write {}", to.display()));
    }
    put(&at, to, replace)
}

/// Removes what a program that was stopped half way left beside `near`.
pub fn sweep(near: &Path) {
    let old = |m: std::fs::Metadata| m.is_file() && m.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > STALE);
    for f in std::fs::read_dir(folder(near)).into_iter().flatten().flatten() {
        let name = f.file_name();
        let ours = name.to_str().is_some_and(|n| n.starts_with(BEGINS) && n.ends_with(ENDS));
        if ours && f.metadata().is_ok_and(old) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(dir: &Path) -> Vec<String> {
        let mut all: Vec<_> = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        all.sort();
        all
    }

    #[test]
    fn a_save_is_whole_and_keeps_what_it_should() {
        let dir = std::env::temp_dir().join(format!("rendercraft-safe-{}", fresh()));
        let to = dir.join("a.png");
        write(&to, b"mine").unwrap();
        let p = image::RgbImage::new(4, 4);
        assert!(picture(&p, &to, false).is_err());
        assert_eq!((std::fs::read(&to).unwrap(), names(&dir)), (b"mine".to_vec(), vec!["a.png".into()]));
        picture(&p, &to, true).unwrap();
        assert!(std::fs::read(&to).unwrap().starts_with(b"\x89PNG"));
        picture(&p, &dir.join("b.png"), false).unwrap();
        assert!(picture(&p, &dir.join("c.txt"), true).is_err());
        assert_eq!(names(&dir), ["a.png", "b.png"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_replaced_and_not_followed() {
        let dir = std::env::temp_dir().join(format!("rendercraft-safe-{}", fresh()));
        let (precious, to) = (dir.join("precious"), dir.join("a.png"));
        write(&precious, b"mine").unwrap();
        std::os::unix::fs::symlink(&precious, &to).unwrap();
        let p = image::RgbImage::new(4, 4);
        assert!(picture(&p, &to, false).is_err());
        picture(&p, &to, true).unwrap();
        assert_eq!(std::fs::read(&precious).unwrap(), b"mine");
        assert!(to.symlink_metadata().unwrap().is_file());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_old_leftovers_are_swept() {
        let dir = std::env::temp_dir().join(format!("rendercraft-safe-{}", fresh()));
        write(&dir.join("theirs.part"), b"").unwrap();
        let (new, _) = scratch(&dir.join("x")).unwrap();
        let (old, _) = scratch(&dir.join("x")).unwrap();
        let long_ago = SystemTime::now() - STALE * 2;
        old.set_modified(long_ago).unwrap();
        File::options().write(true).open(dir.join("theirs.part")).unwrap().set_modified(long_ago).unwrap();
        drop((new, old));
        sweep(&dir.join("x"));
        assert_eq!(names(&dir).len(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
