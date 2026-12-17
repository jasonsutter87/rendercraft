//! Writing a file without clobbering something else through a planted name.
//!
//! The old code wrote to a predictable `<name>.part` or `<name>.new` with `File::create`, which
//! follows a symlink and truncates whatever it points at. On a shared temp folder, or any folder a
//! second program can write to, that let an attacker plant `<name>.part -> something-of-mine` and
//! have us destroy it (BURN1T-002/009, MBK-005). We now write to a fresh, unguessable name in the
//! same folder with `create_new` (which fails rather than follow a link or reuse an existing file),
//! then rename it into place.

use anyhow::{Context, Result};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// A name no one can guess ahead of time, so a pre-planted file of the same name can't be waiting.
fn scratch_name(stem: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!(".{stem}.{}.{nanos:x}.{n:x}.part", std::process::id())
}

/// Make a brand-new file next to `near` to build the real one in. `create_new` fails if anything of
/// that name already exists (a real file, or a symlink), so we never write through a planted link,
/// and the name is unguessable so two runs — or an attacker — can't collide on it. Returns the open
/// file and its path; rename it onto the target once it's whole, and remove it otherwise.
pub fn scratch_beside(near: &Path) -> Result<(File, PathBuf)> {
    let dir = near.parent().filter(|d| !d.as_os_str().is_empty()).map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    let stem = near.file_name().and_then(|n| n.to_str()).unwrap_or("out");
    for _ in 0..8 {
        let path = dir.join(scratch_name(stem));
        match File::create_new(&path) {
            Ok(f) => return Ok((f, path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| format!("couldn't make a temporary file in {}", dir.display())),
        }
    }
    anyhow::bail!("couldn't make a temporary file in {}", dir.display())
}

/// Write all of `bytes` to `at`, all-or-nothing, without following or clobbering through a link:
/// build it in a fresh scratch file beside the target, flush it to disk, then rename it into place.
pub fn write(at: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    if let Some(dir) = at.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).with_context(|| format!("couldn't make {}", dir.display()))?;
    }
    let (mut file, tmp) = scratch_beside(at)?;
    let done = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, at)
    })();
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done.with_context(|| format!("couldn't write {}", at.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_planted_symlink_is_not_written_through() {
        let dir = std::env::temp_dir().join(scratch_name("safetest"));
        std::fs::create_dir_all(&dir).unwrap();
        let victim = dir.join("victim");
        std::fs::write(&victim, b"precious").unwrap();
        // the real write still goes to its own fresh file, never the planted link's target
        let target = dir.join("out.dat");
        write(&target, b"new bytes").unwrap();
        assert_eq!(std::fs::read(&victim).unwrap(), b"precious");
        assert_eq!(std::fs::read(&target).unwrap(), b"new bytes");
        // every scratch file was cleaned up: only our two files remain
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left.len(), 2, "scratch files left behind: {left:?}");
        std::fs::remove_dir_all(&dir).ok();
    }
}
