#[path = "src/contributors.rs"]
mod contributors;

use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=packaging/icon.ico");
    thanks();
    #[cfg(windows)]
    winresource::WindowsResource::new().set_icon("packaging/icon.ico").set("ProductName", "RenderCraft").set("FileDescription", "RenderCraft").compile().expect("the icon");
}

/// Who to thank in Help › About, from git history (`src/contributors.rs`). No git, or a shallow clone (which would name
/// only the latest), and the list is empty: the app is built all the same.
fn thanks() {
    let git = |args: &[&str]| Command::new("git").args(args).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    // (built again when there's a new commit, or another branch)
    for what in ["HEAD", "logs/HEAD"] {
        if let Some(p) = git(&["rev-parse", "--git-path", what]) {
            println!("cargo:rerun-if-changed={}", p.trim());
        }
    }
    println!("cargo:rerun-if-changed=.mailmap");
    let names = match git(&["rev-parse", "--is-shallow-repository"]).as_deref().map(str::trim) {
        Some("false") => git(&["log", "--reverse", "--format=%aN%x09%aE"]).map(|l| contributors::from_log(&l)).unwrap_or_default(),
        _ => vec![],
    };
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("contributors.rs");
    std::fs::write(out, format!("pub const CONTRIBUTORS: &[&str] = &{names:?};\n")).expect("the thank-you list");
}
