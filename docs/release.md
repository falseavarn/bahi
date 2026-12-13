# Release

## Where Bahi keeps files

All files are in one folder, `falseavarn/bahi`, under the local app data folder.
* Linux: `~/.local/share/falseavarn/bahi`
* Windows: `%LOCALAPPDATA%\falseavarn\bahi`
* macOS: `~/Library/Application Support/falseavarn/bahi`

The first start of 0.1 moves the old folder (`<data dir>/bahi`) to the new place. Put every new file in this folder (`paths::app_dir`).

## Build files

* Linux: a `.deb` (`cargo deb`) and a `.tar.gz` with the binary, the desktop file and the icon.
* Linux RPM (Fedora): `cargo build --release -p bahi-ui`, then `cargo generate-rpm -p crates/bahi-ui`. The file is in `target/generate-rpm/`. The workflow does not build it.
* Windows: a portable `.zip` and a per-user installer made with Inno Setup (`packaging/windows/bahi.iss`).
* A tag `vX.Y.Z` starts `.github/workflows/release.yml`. It tests, builds on Ubuntu 22.04 and Windows, and makes a draft GitHub release with a `SHA256SUMS.txt` file.

## How to release

1. Set `version` in the root `Cargo.toml`. Update the release date in `packaging/linux/com.falseavarn.bahi.metainfo.xml`.
2. Commit. Make a tag: `git tag v0.1.0`. Push the tag.
3. Check the draft release. Install the Linux and Windows files on a clean computer. Publish the draft.
4. Add the download link to falseavarn.com.

## How to distribute

1. Now: GitHub Releases, with a download page on falseavarn.com that links to the files.
2. Next: a Flatpak on Flathub (the file dialog already uses the portal) and a winget entry.
3. Sign the Windows files before a wide release. Unsigned files cause a SmartScreen warning. Options: Azure Trusted Signing, or a certificate from a code-signing provider.
4. There is no auto-update. This fits the rule that Bahi sends nothing out.

## Open before the first release

* The Privacy Policy section for Bahi on falseavarn.com.
* A GitHub remote for this repository. There is none now.
* The workflow was never run. Test it with `workflow_dispatch` first.
* The Windows build was never run on Windows.
