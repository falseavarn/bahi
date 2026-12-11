//! Puts the short git hash and the build target in the binary, for the About dialog.

use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn main() {
    let hash = git(&["rev-parse", "--short=8", "HEAD"]).unwrap_or_else(|| "unknown".into());
    // Uncommitted changes make the build differ from the commit, so say so.
    let dirty = git(&["status", "--porcelain"]).is_some_and(|s| !s.is_empty());
    println!(
        "cargo:rustc-env=BAHI_GIT={hash}{}",
        if dirty { "-dirty" } else { "" }
    );
    println!(
        "cargo:rustc-env=BAHI_TARGET={}",
        std::env::var("TARGET").unwrap_or_default()
    );
    #[cfg(windows)]
    windows_resources();
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!("cargo:rerun-if-changed=../../.git/index");
}

/// The icon and the version fields that Windows shows in Explorer and in the task manager.
#[cfg(windows)]
fn windows_resources() {
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icons/bahi.ico")
        .set("ProductName", "Bahi")
        .set("FileDescription", "Bahi, a private expense tracker")
        .set("CompanyName", "FalseAvarn")
        .set("LegalCopyright", "MIT licence");
    if let Err(e) = res.compile() {
        println!("cargo:warning=Could not add the Windows icon: {e}");
    }
}
