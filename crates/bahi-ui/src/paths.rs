//! Where Bahi keeps files on the computer: one folder, `falseavarn/bahi`, under the user's
//! local app data folder. Linux: `~/.local/share/falseavarn/bahi` (or `$XDG_DATA_HOME`).
//! Windows: `%LOCALAPPDATA%\falseavarn\bahi`. macOS: `~/Library/Application Support/falseavarn/bahi`.
//! Put every new file the app saves in this folder.

use std::path::{Path, PathBuf};

pub const VENDOR: &str = "falseavarn";
pub const APP: &str = "bahi";
pub const DB_NAME: &str = "bahi.db";

/// The app folder. The folder is not created here.
pub fn app_dir() -> PathBuf {
    app_dir_in(dirs::data_local_dir())
}

fn app_dir_in(base: Option<PathBuf>) -> PathBuf {
    base.unwrap_or_else(|| PathBuf::from("."))
        .join(VENDOR)
        .join(APP)
}

pub fn db_path() -> PathBuf {
    app_dir().join(DB_NAME)
}

/// Before 0.1 the data was in `<data dir>/bahi`. Move that folder to the new place, once.
/// Nothing is moved when the new folder exists already or the old one does not. Returns true if it moved.
pub fn move_legacy(old: &Path, new: &Path) -> std::io::Result<bool> {
    if new.exists() || !old.join(DB_NAME).exists() {
        return Ok(false);
    }
    if let Some(parent) = new.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::rename(old, new)?;
    Ok(true)
}

/// Run `move_legacy` for the folder of the old versions. A failure is not fatal: the app then
/// starts with an empty folder, and the old files stay where they are.
pub fn migrate() {
    let Some(base) = dirs::data_dir() else {
        return;
    };
    let old = base.join(APP);
    if old == app_dir() {
        return;
    }
    if let Err(e) = move_legacy(&old, &app_dir()) {
        eprintln!(
            "Could not move the data from {} to {}: {e}",
            old.display(),
            app_dir().display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_is_vendor_then_app() {
        let p = app_dir_in(Some(PathBuf::from("/data")));
        assert_eq!(p, PathBuf::from("/data/falseavarn/bahi"));
    }

    #[test]
    fn legacy_folder_moves_once() {
        let root = std::env::temp_dir().join(format!("bahi-paths-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (old, new) = (root.join("bahi"), root.join("falseavarn").join("bahi"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join(DB_NAME), b"x").unwrap();
        assert!(move_legacy(&old, &new).unwrap());
        assert!(new.join(DB_NAME).exists() && !old.exists());
        // A second run finds nothing to move, and an existing new folder is never replaced.
        assert!(!move_legacy(&old, &new).unwrap());
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join(DB_NAME), b"y").unwrap();
        assert!(!move_legacy(&old, &new).unwrap());
        assert_eq!(std::fs::read(new.join(DB_NAME)).unwrap(), b"x");
        let _ = std::fs::remove_dir_all(&root);
    }
}
