#[path = "src/contributors.rs"]
mod contributors;

use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=packaging/icon.ico");
    thanks();
    which_build();
    #[cfg(windows)]
    winresource::WindowsResource::new().set_icon("packaging/icon.ico").set("ProductName", "RenderCraft").set("FileDescription", "RenderCraft").compile().expect("the icon");
}

/// Who to thank in Help › About, from git history and the few named by hand (`src/contributors.rs`). No git, a shallow clone (which would name
/// only the latest), or code that isn't at the top of its own repo, and the list is empty: the app is built all the same.
fn thanks() {
    let git = |args: &[&str]| Command::new("git").args(args).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    // (built again when there's a new commit, or another branch)
    for what in ["HEAD", "logs/HEAD"] {
        if let Some(p) = git(&["rev-parse", "--git-path", what]) {
            println!("cargo:rerun-if-changed={}", p.trim());
        }
    }
    println!("cargo:rerun-if-changed=.mailmap");
    // only RenderCraft's own history: a copy of the code inside some other repo would thank that repo's people instead
    let here = std::env::var_os("CARGO_MANIFEST_DIR").and_then(|d| std::fs::canonicalize(d).ok());
    let ours = git(&["rev-parse", "--show-toplevel"]).and_then(|t| std::fs::canonicalize(t.trim()).ok()).is_some_and(|t| Some(t) == here);
    let names = match git(&["rev-parse", "--is-shallow-repository"]).as_deref().map(str::trim).filter(|_| ours) {
        Some("false") => git(&["log", "--reverse", "--format=%aN%x09%aE"]).map(|l| contributors::from_log(&(l + contributors::ALSO))).unwrap_or_default(),
        _ => vec![],
    };
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("contributors.rs");
    std::fs::write(out, format!("pub const CONTRIBUTORS: &[&str] = &{names:?};\n")).expect("the thank-you list");
}

/// What About says after the version: nothing for a release (built from its `v` tag) or code without its history, and
/// "development" with the commit for anything else, so a test build isn't taken for the release it says it is.
fn which_build() {
    let git = |args: &[&str]| Command::new("git").args(args).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let here = std::env::var_os("CARGO_MANIFEST_DIR").and_then(|d| std::fs::canonicalize(d).ok());
    let ours = git(&["rev-parse", "--show-toplevel"]).and_then(|t| std::fs::canonicalize(t).ok()).is_some_and(|t| Some(t) == here);
    let tag = format!("v{}", std::env::var("CARGO_PKG_VERSION").unwrap_or_default());
    let said = match (ours, git(&["rev-parse", "--short", "HEAD"])) {
        (true, Some(commit)) if !git(&["tag", "--points-at", "HEAD"]).is_some_and(|t| t.lines().any(|l| l == tag)) => format!("development ({commit})"),
        _ => String::new(),
    };
    println!("cargo:rustc-env=RENDERCRAFT_BUILD={said}");
}
