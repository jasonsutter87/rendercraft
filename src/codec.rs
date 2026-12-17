//! Cisco's OpenH264, which writes the .mp4 files. It isn't part of RenderCraft: H.264 is patented, and Cisco pays what's due
//! on its own build of it if that comes from Cisco to each person's computer, they can turn it off, and where they can, it
//! says whose it is (assets/OpenH264-BINARY_LICENSE.txt). So it's fetched the first time an .mp4 is saved, and don't put it
//! in the app or pass it on from anywhere else.

use crate::{setup, update};
use anyhow::{bail, ensure, Context, Result};
use openh264::OpenH264API;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Has to be said beside the switch, in these words.
pub const CREDIT: &str = "OpenH264 Video Codec provided by Cisco Systems, Inc.";
const FROM: &str = "https://ciscobinary.openh264.org/";
const BIGGEST: u64 = 16 << 20;

/// The one for this computer, and its SHA-256 unpacked.
const MINE: Option<(&str, &str)> = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some(("libopenh264-2.7.0-mac-arm64.dylib", "2e1ae3cd10c08328ca03a1f304fd2a1a2a7e5658c6d5a8582101a963f7995ef0"))
} else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
    Some(("libopenh264-2.7.0-mac-x64.dylib", "31d38bcbe9348e9b44ca38dd08fa1e2af79ffce6521276449ef05e3cd39136f4"))
} else if cfg!(all(windows, target_arch = "x86_64")) {
    Some(("openh264-2.7.0-win64.dll", "0ef5e7f3b38753b15c13afa0418d4d7805fa228e6adfd3e425bbf758cff1c288"))
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some(("libopenh264-2.7.0-linux64.8.so", "1522f873a482923c5ec018a4415e1866898197528828c50f90fd300c94620df3"))
} else {
    None
};

fn is(bytes: &[u8], sum: &str) -> bool {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect::<String>() == sum
}

fn unpacked(packed: &[u8]) -> Result<Vec<u8>> {
    let mut all = vec![];
    bzip2::read::BzDecoder::new(packed).take(BIGGEST).read_to_end(&mut all)?;
    Ok(all)
}

/// The file in `dir`, put there by `fetch` if it isn't there as it should be.
fn file(dir: &Path, (name, sum): (&str, &str), fetch: impl FnOnce(&str) -> Result<Vec<u8>>) -> Result<PathBuf> {
    let at = dir.join(name);
    if std::fs::read(&at).is_ok_and(|b| is(&b, sum)) {
        return Ok(at);
    }
    let bytes = fetch(&format!("{FROM}{name}.bz2")).and_then(|b| unpacked(&b)).context("saving an .mp4 takes Cisco's video encoder, which is fetched once, and it couldn't be (a .gif doesn't need it)")?;
    ensure!(is(&bytes, sum), "what came isn't Cisco's video encoder as we know it, so it wasn't used (a .gif doesn't need it)");
    std::fs::create_dir_all(dir)?;
    let part = dir.join(format!("{name}.{}.part", std::process::id()));
    let put = std::fs::write(&part, &bytes).and_then(|()| std::fs::rename(&part, &at));
    if put.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    put.with_context(|| format!("couldn't write {}", at.display()))?;
    Ok(at)
}

fn off() -> Result<PathBuf> {
    Ok(setup::place().context("there's nowhere to keep things on this computer")?.join("openh264-off"))
}

/// Whether it may be used: they decide.
pub fn allowed() -> bool {
    off().is_ok_and(|f| !f.exists())
}

/// Turned off, it's taken away too.
pub fn allow(yes: bool) -> Result<()> {
    let off = off()?;
    if yes {
        if off.exists() {
            std::fs::remove_file(&off)?;
        }
        return Ok(());
    }
    if let Some(dir) = off.parent() {
        std::fs::create_dir_all(dir)?;
        std::fs::write(&off, CREDIT)?;
        if let Some((name, _)) = MINE {
            // (Windows keeps it while it's in use: it's off all the same)
            let _ = std::fs::remove_file(dir.join(name));
        }
    }
    Ok(())
}

pub fn load() -> Result<OpenH264API> {
    let Some(mine) = MINE else { bail!("Cisco has no video encoder for this kind of computer: save a .gif") };
    if !allowed() {
        bail!("Cisco's video encoder is turned off: turn it on under Video, or save a .gif");
    }
    let at = file(&setup::place().context("there's nowhere to keep things on this computer")?, mine, |url| update::get(url, BIGGEST, 120))?;
    OpenH264API::from_blob_path(&at).context("Cisco's video encoder didn't start")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn only_the_right_file_is_kept_and_it_is_fetched_once() {
        let dir = std::env::temp_dir().join(format!("rendercraft-codec-{}", std::process::id()));
        let packed = |what: &[u8]| {
            let mut z = bzip2::write::BzEncoder::new(vec![], bzip2::Compression::best());
            z.write_all(what).unwrap();
            z.finish().unwrap()
        };
        let sum: String = Sha256::digest(b"encoder").iter().map(|b| format!("{b:02x}")).collect();
        let want = ("lib", sum.as_str());
        assert!(file(&dir, want, |_| bail!("no network")).unwrap_err().to_string().contains(".gif"));
        assert!(file(&dir, want, |_| Ok(packed(b"another"))).is_err() && !dir.join("lib").exists());
        assert!(file(&dir, want, |_| Ok(b"not packed".to_vec())).is_err());
        let at = file(&dir, want, |url| {
            assert_eq!(url, "https://ciscobinary.openh264.org/lib.bz2");
            Ok(packed(b"encoder"))
        });
        assert_eq!(std::fs::read(at.unwrap()).unwrap(), b"encoder");
        file(&dir, want, |_| panic!("it was there")).unwrap();
        // one that was changed is fetched again
        std::fs::write(dir.join("lib"), b"changed").unwrap();
        file(&dir, want, |_| Ok(packed(b"encoder"))).unwrap();
        assert!(std::fs::read(dir.join("lib")).unwrap() == b"encoder" && std::fs::read_dir(&dir).unwrap().count() == 1);
        let _ = std::fs::remove_dir_all(dir);
    }
}
