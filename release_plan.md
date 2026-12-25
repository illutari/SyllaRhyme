# SyllaRhyme — Packaging, Distribution & Release Plan

This document captures our research, decisions, and recommended roadmap for distributing **SyllaRhyme** (`https://github.com/illutari/SyllaRhyme`) across **Linux** (primary) and **Windows** with both **portable** and **installer** options, plus update strategies.

---

## 1. Distribution Goals

SyllaRhyme compiles to a single, self-contained Rust executable (~15 MB release binary with embedded dictionaries and zero external runtime assets). That makes it straightforward to offer:

1. **Portable builds** (extract & run anywhere, no installation required).
2. **Native installer / package builds** (app launcher / Start Menu shortcuts, icon integration, clean uninstall).
3. **Automated GitHub Releases** driven by version tags (e.g. `v1.0.0`) and [CHANGELOG.md](CHANGELOG.md).

### Target Artifacts per Release Tag

| Platform | Portable Artifact | Installer / Package Artifact(s) |
| :--- | :--- | :--- |
| **Linux (`x86_64`)** | `SyllaRhyme-vX.Y.Z-linux-x86_64-portable.tar.gz` | `.deb` (Debian/Ubuntu via `cargo-deb`), `.AppImage` (universal Linux desktop bundle), Arch `PKGBUILD` (for Arch/Omarchy & optional AUR `syllarhyme-bin`) |
| **Windows (`x86_64`)** | `SyllaRhyme-vX.Y.Z-windows-x86_64-portable.zip` | Traditional `.exe` installer (via **Inno Setup** — wizard UI, Start Menu/Desktop shortcut, Add/Remove Programs uninstaller) |
| **Verification** | `SHA256SUMS.txt` | Covers all release archives and installers |

---

## 2. How OS Updates Actually Work (`.deb`, Arch, AppImage, Windows `.exe`)

A critical distinction when choosing installers vs. an in-app updater:

### Standalone installers do **not** auto-update on their own
- **Standalone `.deb` (Debian / Ubuntu)**:
  - Installing `sudo apt install ./syllarhyme.deb` installs the app cleanly, **but `sudo apt update && sudo apt upgrade` will NOT update it**, because `apt` only checks configured repositories in `/etc/apt/sources.list.d/`.
  - **How to enable real `apt upgrade`**: Host a signed APT repository (can be hosted for free on **GitHub Pages** via GitHub Actions + a GPG signing key, or via Launchpad PPA / Cloudsmith). Users add the repo once, after which `sudo apt update && sudo apt upgrade` works natively.
- **Arch Linux (`PKGBUILD` / AUR)**:
  - A standalone `PKGBUILD` in the repo supports manual builds/installs.
  - Publishing a **`syllarhyme-bin`** package on the **AUR** (pointing at the GitHub Release tarball) gives Arch / Omarchy users native **`yay -Syu` / `paru -Syu`** updates—and GitHub Actions can auto-update the AUR repo on every release tag via an SSH deploy key.
- **Linux `.AppImage`**:
  - Self-contained portable desktop file that works across distros. Optional delta updates are possible via `AppImageUpdate` (`zsync`), though most users simply download newer releases or use an AppImage manager (e.g. Gear Lever).
- **Windows Inno Setup `.exe`**:
  - Provides the classic Windows installer experience (wizard, shortcuts, clean uninstall), **but does not self-update**.
  - **How to enable native Windows CLI updates**: Auto-submit release manifests to **WinGet** (`microsoft/winget-pkgs` via the `winget-releaser` GitHub Action), enabling built-in **`winget upgrade`** on Windows 10/11 for free.
  - *SmartScreen note*: Unsigned Windows `.exe` binaries/installers will show a Windows SmartScreen warning until signed with a Code Signing Certificate (typically paid) or until reputation builds.

---

## 3. In-App Update Checker vs. Full Self-Updater

| Option | Behavior | Pros | Tradeoffs / Risks |
| :--- | :--- | :--- | :--- |
| **A. Read-Only Update Checker** | Queries GitHub Releases API (`releases/latest`) on user click (`Help -> Check for Updates`) or optional launch check; shows changelog + "Open Download Page". | Works identically on Linux & Windows; never fights `apt`/`pacman`/`winget`; zero root/UAC permission issues; minimal dependency weight; stays offline-first. | User clicks through to download (or upgrades via package manager). |
| **B. Full In-App Self-Updater** | Downloads release asset, verifies SHA-256, replaces executable on disk, restarts app. | One-click update for portable users and Windows users (by running the new Inno Setup `.exe`). | **Cannot overwrite root-owned Linux system packages** (`/usr/bin/syllarhyme` installed by `.deb` or AUR), and doing so would corrupt `dpkg`/`pacman` state. Requires extra TLS/HTTP client + platform-specific restart/elevation code. |
| **C. Hybrid Strategy (Recommended)** | **Native packages/repos** for OS-level updates **+** lightweight **in-app Update Checker** (optionally offering one-click installer launch on Windows / binary swap *only* on user-writable portable builds, while directing Linux system installs to their package manager or GitHub Releases). | Cleanest UX across every installation method without ever breaking system package managers. | Slightly more initial CI setup (fully automated once wired in GitHub Actions). |

---

## 4. Recommended Implementation Checklist (When Ready)

### Step A — App Icon & Metadata Integration
- [x] Finalize app icon choice (`assets/icons/`):
  - `syllarhyme.png` (512×512), `syllarhyme_256.png`, `syllarhyme_64.png`, `syllarhyme.ico`, and embedded `syllarhyme_128_rgba.gz`.
- [x] Bump `Cargo.toml` metadata (`version = "1.0.0"`, `license = "Unlicense"`, author/repo/homepage) and embed runtime window icon via `egui::ViewportBuilder::with_icon(...)` in `src/main.rs` (plus About modal icon).
- [ ] Add `build.rs` with `winresource` (Windows target only) so `syllarhyme.exe` displays the `.ico` icon and version metadata in Windows Explorer & Taskbar.
- [ ] Add Linux desktop integration file `packaging/linux/syllarhyme.desktop` (`StartupWMClass=syllarhyme` matching `.with_app_id("syllarhyme")`).

### Step B — Packaging Definitions
- **Portable mode (optional enhancement)**: Support a `portable` marker file (or `--portable` flag) next to the executable so portable users can optionally keep `config.json` and `rhyme_overrides.json` alongside the binary.
- **Linux `.deb`**: Add `[package.metadata.deb]` to `Cargo.toml` for `cargo-deb` (installs `/usr/bin/syllarhyme`, `.desktop` entry, and hicolor icons).
- **Linux `.AppImage`**: Build `AppDir` + `linuxdeploy` / `appimagetool` in GitHub Actions.
- **Arch `PKGBUILD`**: Add `packaging/arch/PKGBUILD` (and optionally automate AUR `syllarhyme-bin` pushes).
- **Windows `.exe` Installer**: Add `packaging/windows/syllarhyme.iss` (Inno Setup script compiled via `iscc` on `windows-latest` runner).

### Step C — Automated GitHub Release Workflow
- Add `.github/workflows/release.yml` triggered on `v*` git tags (and manual `workflow_dispatch`):
  1. Run `cargo clippy` and `cargo test` on both `ubuntu-latest` and `windows-latest`.
  2. Build stripped LTO release binaries for Linux `x86_64` and Windows `x86_64`.
  3. Package portable archives (`.tar.gz`, `.zip`) and installers (`.deb`, `.AppImage`, Inno Setup `.exe`).
  4. Generate `SHA256SUMS.txt`.
  5. Extract the matching version section from `CHANGELOG.md` and publish the GitHub Release via `softprops/action-gh-release`.
- *(Optional Phase 2)*:
  - Add GitHub Pages signed APT repo job for `sudo apt update && sudo apt upgrade`.
  - Add `winget-releaser` job for `winget upgrade`.
  - Add AUR push job for `yay -Syu` / `paru -Syu`.

### Step D — In-App Update Checker (Optional)
- Add `Help -> Check for Updates...` (and optional `Check for updates on startup` config toggle, respecting offline-first usage).
- Fetch `https://api.github.com/repos/illutari/SyllaRhyme/releases/latest`, compare semver against `env!("CARGO_PKG_VERSION")`, and display a clean update dialog with release notes and download/upgrade action.
