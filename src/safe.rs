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

/// Words from someone else's file, to print in a terminal: some control characters would change what else it shows.
pub fn plain(said: &str) -> String {
    said.chars().map(|c| if c.is_control() && c != '\n' { ' ' } else { c }).collect()
}

/// A file someone else named, to read: only an ordinary file here, no bigger than `most` bytes. Not a pipe or a device,
/// which could be read for ever, and not a place on another computer (on Windows, opening one sends who you are).
pub fn readable(at: &Path, most: u64) -> Result<()> {
    here(at)?;
    let m = std::fs::metadata(at).with_context(|| format!("there is no file {}", at.display()))?;
    ensure!(m.is_file(), "{} isn't a file", at.display());
    ensure!(m.len() <= most, "{} is too big ({} MB; {} MB at most)", at.display(), m.len() >> 20, most >> 20);
    Ok(())
}

/// A picture someone else named, read with care: a small file can say it's an enormous one.
pub fn read_picture(at: &Path) -> Result<image::DynamicImage> {
    const WIDEST: u32 = 16384;
    readable(at, MOST_PICTURE)?;
    let mut read = image::ImageReader::open(at)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(WIDEST), Some(WIDEST), Some(512 << 20));
    read.limits(limits);
    read.decode().with_context(|| format!("{} couldn't be read as a picture", at.display()))
}

/// A text file someone else named, read with care (see `readable`).
pub fn read_text(at: &Path, most: u64) -> Result<String> {
    readable(at, most)?;
    let mut text = String::new();
    std::io::Read::read_to_string(&mut std::io::Read::take(File::open(at)?, most), &mut text).with_context(|| format!("{} isn't text", at.display()))?;
    Ok(text)
}

/// The most a picture that's read (a decal, a backdrop) may be, as a file.
pub const MOST_PICTURE: u64 = 64 << 20;

/// Refuses a place on another computer: on Windows, merely opening one sends who you are to it. (Slashes either way,
/// and Windows' own spellings of such a place: \\server, \\?\UNC, \\.\, \??\.)
pub fn here(at: &Path) -> Result<()> {
    let said = at.to_string_lossy().replace('/', "\\");
    // (\\?\D:\… and \??\D:\… are Windows' long way of writing a place on this one's own drive D, as it gives them back)
    let local = |rest: &str| rest.as_bytes().get(..3).is_some_and(|d| d[0].is_ascii_alphabetic() && d[1] == b':' && d[2] == b'\\');
    let far = match said.get(..4) {
        Some(r"\\?\" | r"\??\") => !local(&said[4..]),
        _ => said.starts_with(r"\\"),
    };
    ensure!(!far, "{} is on another computer; copy it here first", at.display());
    Ok(())
}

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
#[cfg(test)]
pub fn picture(p: &image::RgbImage, to: &Path, replace: bool) -> Result<()> {
    picture_at(p, to, replace, None)
}

/// A picture that says how many dots an inch it has, so it prints at its size (in a PNG or a JPEG; others have no place for it).
pub fn picture_at(p: &image::RgbImage, to: &Path, replace: bool, dpi: Option<u32>) -> Result<()> {
    use image::ImageFormat::{Jpeg, Png};
    let kind = image::ImageFormat::from_path(to).with_context(|| format!("{} isn't the name of a picture", to.display()))?;
    make(to, replace, |f| match (kind, dpi) {
        (Png, Some(dpi)) => {
            let mut png = vec![];
            p.write_to(&mut std::io::Cursor::new(&mut png), Png)?;
            let with = crate::output::png_with_dpi(&png, dpi);
            Ok(f.write_all(with.as_deref().unwrap_or(&png))?)
        }
        (Jpeg, Some(dpi)) => {
            let mut e = image::codecs::jpeg::JpegEncoder::new(f);
            e.set_pixel_density(image::codecs::jpeg::PixelDensity::dpi(dpi.min(u32::from(u16::MAX)) as u16));
            Ok(e.encode_image(p)?)
        }
        _ => Ok(p.write_to(f, kind)?),
    })
}

/// A picture with see-through parts, as a .png.
pub fn see_through(p: &image::RgbaImage, to: &Path, replace: bool) -> Result<()> {
    make(to, replace, |f| Ok(p.write_to(f, image::ImageFormat::Png)?))
}

/// Any picture (16-bit grey, say), of the kind its name ends in.
pub fn any_picture(p: &image::DynamicImage, to: &Path, replace: bool) -> Result<()> {
    let kind = image::ImageFormat::from_path(to).with_context(|| format!("{} isn't the name of a picture", to.display()))?;
    make(to, replace, |f| Ok(p.write_to(f, kind)?))
}

/// Some bytes, written whole or not at all; over what's there only if `replace`.
pub fn bytes(to: &Path, bytes: &[u8], replace: bool) -> Result<()> {
    make(to, replace, |f| Ok(f.write_all(bytes)?))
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

/// A view's name as a file name: nothing a disk won't take, nothing it would read as a place or a device.
fn file_name(of: &str) -> String {
    let said: String = of.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c }).collect();
    let said = said.trim_matches(|c: char| c.is_whitespace() || c == '.');
    let said: String = said.chars().take(80).collect();
    let device = said.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&device.as_str()) || (["COM", "LPT"].iter().filter_map(|d| device.strip_prefix(d)).any(|n| n.chars().count() == 1 && n.contains(|c: char| c.is_ascii_digit() || "¹²³".contains(c))));
    match said.as_str() {
        "" => "View".into(),
        _ if reserved => format!("{said} view"),
        _ => said,
    }
}

/// A file name for each view, with its extension, none the same as another (a disk may not tell "Sofa" from "sofa").
pub fn view_files(views: &[&str], kind: &str) -> Vec<String> {
    let mut taken: Vec<String> = vec![];
    views
        .iter()
        .map(|v| {
            let stem = file_name(v);
            let name = (1..).map(|n| if n == 1 { stem.clone() } else { format!("{stem} {n}") }).find(|c| !taken.contains(&c.to_lowercase())).unwrap_or_default();
            taken.push(name.to_lowercase());
            format!("{name}.{kind}")
        })
        .collect()
}

/// Where `name` can go in `dir` without writing over anything: as it is, or with a number before its end.
pub fn unused(dir: &Path, name: &str) -> PathBuf {
    let free = |n: &str| dir.join(n).symlink_metadata().is_err();
    let (stem, kind) = name.rsplit_once('.').unwrap_or((name, ""));
    (1..).map(|n| if n == 1 { name.to_string() } else { format!("{stem} {n}.{kind}") }).find(|n| free(n)).map_or_else(|| dir.join(name), |n| dir.join(n))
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

    #[test]
    fn words_from_a_stranger_cannot_steer_the_terminal() {
        assert_eq!(plain("a\u{1b}]0;hi\u{7}\r\u{9b}2J é\nb"), "a ]0;hi   2J é\nb");
    }

    #[test]
    fn a_place_on_another_computer_is_refused() {
        for far in [r"\\server\share\a.png", r"\\?\UNC\server\a.png", r"\\.\pipe\x", r"\??\UNC\s\a", "//server/a.png", r"/\server\a", r"\/server\a"] {
            assert!(here(Path::new(far)).is_err(), "{far}");
        }
        for near in ["/home/a/b.png", r"C:\Users\a\b.png", "b.png", r"\Users\a.png", r"\\?\D:\a\room.sketchcraft", r"\??\C:\x"] {
            assert!(here(Path::new(near)).is_ok(), "{near}");
        }
    }

    #[test]
    fn only_an_ordinary_file_of_a_sensible_size_is_read() {
        let dir = std::env::temp_dir().join(format!("rendercraft-readable-{}", fresh()));
        std::fs::create_dir_all(&dir).unwrap();
        let small = dir.join("a.ies");
        std::fs::write(&small, "TILT=NONE").unwrap();
        assert_eq!(read_text(&small, 100).unwrap(), "TILT=NONE");
        assert!(read_text(&small, 4).unwrap_err().to_string().contains("too big"));
        assert!(readable(&dir, 100).unwrap_err().to_string().contains("isn't a file"));
        assert!(readable(Path::new("//elsewhere/share/a.png"), 100).is_err());
        #[cfg(unix)]
        assert!(read_text(Path::new("/dev/zero"), 100).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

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

    #[test]
    fn a_picture_for_print_says_its_dots_an_inch() {
        let dir = std::env::temp_dir().join(format!("rendercraft-safe-{}", fresh()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = image::RgbImage::new(8, 8);
        picture_at(&p, &dir.join("a.png"), false, Some(300)).unwrap();
        let png = std::fs::read(dir.join("a.png")).unwrap();
        assert!(png.windows(4).any(|w| w == b"pHYs"));
        assert_eq!(image::open(dir.join("a.png")).unwrap().width(), 8);
        picture_at(&p, &dir.join("a.jpg"), false, Some(300)).unwrap();
        let jpg = std::fs::read(dir.join("a.jpg")).unwrap();
        // JFIF: units are dots an inch (1), then 300 across and 300 down
        assert!(jpg.windows(10).any(|w| w[..5] == *b"JFIF\0" && w[7] == 1 && w[8..10] == [1, 44]), "{:?}", &jpg[..24]);
        assert_eq!(image::open(dir.join("a.jpg")).unwrap().height(), 8);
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
    fn views_get_file_names_that_differ() {
        let files = view_files(&["Sofa", "sofa", "Kitchen/Dining", "  ", "CON", "a:b?", "Sofa"], "png");
        assert_eq!(files, ["Sofa.png", "sofa 2.png", "Kitchen-Dining.png", "View.png", "CON view.png", "a-b-.png", "Sofa 3.png"]);
        assert!(view_files(&[&"x".repeat(500)], "png")[0].len() < 100);
        assert_eq!(view_files(&["COM1", "lpt²", "COM12", "Comé"], "png"), ["COM1 view.png", "lpt² view.png", "COM12.png", "Comé.png"]);
    }

    #[test]
    fn nothing_there_is_written_over() {
        let dir = std::env::temp_dir().join(format!("rendercraft-safe-{}", fresh()));
        assert_eq!(unused(&dir, "Sofa.png"), dir.join("Sofa.png"));
        write(&dir.join("Sofa.png"), b"mine").unwrap();
        write(&dir.join("Sofa 2.png"), b"mine").unwrap();
        assert_eq!(unused(&dir, "Sofa.png"), dir.join("Sofa 3.png"));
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
