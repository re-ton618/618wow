<p align="center">
  <img src="assets/icon.png" width="112" height="112" alt="618wow" />
</p>

<h1 align="center">618wow</h1>

<p align="center">
  <strong>A lightweight World of Warcraft addon manager.</strong><br />
  <a href="https://the618.app/618wow">the618.app/618wow</a>
</p>

<p align="center">
  <a href="https://github.com/re-ton618/618wow/releases/latest"><img src="https://img.shields.io/github/v/release/re-ton618/618wow?include_prereleases&style=flat-square&logo=github&logoColor=white&label=Release&labelColor=17191c&color=d3eb6f" alt="Release" /></a>
  <img src="https://img.shields.io/badge/Windows-10%2B-0078d4?style=flat-square&logo=windows&logoColor=white&labelColor=17191c" alt="Windows 10+" />
  <img src="https://img.shields.io/badge/Linux-x86_64-fcc624?style=flat-square&logo=linux&logoColor=black&labelColor=17191c" alt="Linux x86_64" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0-d3eb6f?style=flat-square&labelColor=17191c" alt="License: GPL-3.0" /></a>
  <img src="https://img.shields.io/github/downloads/re-ton618/618wow/total?style=flat-square&logo=github&logoColor=white&label=Downloads&labelColor=17191c&color=d3eb6f" alt="Downloads" />
  <img src="https://img.shields.io/badge/NSH-0.10.1-6366f1?style=flat-square&labelColor=17191c" alt="Native Shell 0.10.1" />
  <a href="https://ko-fi.com/theton618"><img src="https://img.shields.io/badge/Ko--fi-Support%20me-ff5e5b?style=flat-square&logo=kofi&logoColor=white&labelColor=17191c" alt="Ko-fi: support me" /></a>
</p>

<p align="center">
  <img src="assets/screenshots/main.png" width="900" alt="618wow's main window: the Installed tab with updates available, and the selected addon's details and changelog" />
</p>

---

## Platforms

| Platform | Minimum | Install |
| --- | --- | --- |
| Windows | 10 1809+, x86_64 | Installer `.exe` or portable `.zip` from [Releases](https://github.com/re-ton618/618wow/releases/latest) |
| Linux | x86_64, GTK 4.14+ | One-line script, `.deb`, `.rpm`, or AUR — see [Install](#install) |

## What it does

- Finds your WoW installs (Battle.net under Wine or Bottles, mounted Windows
  drives, or a folder you pick) and lists the addons of each flavor.
- Reads every addon from its TOC files and groups the folders of one
  download into one addon (ElvUI's three folders are one row).
- Recognises addons whose TOC files name no site on CurseForge: by their
  fingerprint with a CurseForge key, else by their folder or title and
  their version.
- Checks for updates on Tukui, WoWInterface, CurseForge (no key needed),
  Wago (with your own API key) and GitHub, then updates one addon or all of them.
  Each addon follows the default release channel (Settings) or its own:
  stable, beta or alpha. An addon on several sites can be updated from the
  one you choose (its details, *Source*). An addon can be set aside from
  updates (its menu, *Ignore updates*), or downloaded again over its
  folders (*Reinstall*).
- Installs an addon from a pasted CurseForge, WoWInterface, GitHub or Wago
  link (*Add* in the bar; for CurseForge its page, or
  `curseforge.com/projects/<Project ID>`), and keeps updating it from
  there; or from the *Install* button on CurseForge's and
  Wago's addon pages (the app handles `curseforge://` and `wago-app://`
  links). Libraries an addon needs on CurseForge are installed with it; the
  details of an installed addon missing some offer to install them.
- Installs addons from zip archives dropped on the window: a panel lists
  each file and the addon folders it holds, every zip checked; uncheck
  the ones to leave out, then *Install*. Folders of the same names are
  replaced. A zip 618wow saved (below) also brings what it kept about each
  addon.
- Shows the changelog of an addon's newest build in its details, and tags
  an addon whose TOC files name no interface of the install's game version
  (`NO TOC`).
- Sorts the list by a column (press its title; again for the other way).
- Removes an addon after asking again, in place, and says which other
  addons need it. Your addon settings in `WTF` are only touched when you
  restore a backup of them.
- Backs up the settings (`WTF`) as timestamped zips in
  `<flavor>/618wow-backups`, and restores one after asking again (Export ›
  *Settings backups…*); restoring backs up the current settings first.
- Exports the addon list as JSON, to the clipboard or a file: every addon,
  the ones you check (Export › *Choose addons…*), or one (its menu, *Copy
  as list*). Imports one into another install (Add › *Import a list…* or
  *Paste a list*): the addons it lacks are installed, each its newest build.
- Saves the addons themselves as a zip (Export › *Save addons as zip…*, or
  *Zip* in *Choose addons…*): every folder of each, as it is on disk (your
  own changes too), with where it updates from, the build it is, its
  channel and whether its updates are ignored. Dropped on another
  install's window, it installs them as they are, kept the same way.
- 26 themes, switched live from Settings.
- Updates itself when you say so: a newer 618wow is offered with what
  changed, to install now, on the next restart or not at all. Settings ›
  *Check for updates* looks for one too.

## Install

Every release has its builds on
[its page](https://github.com/re-ton618/618wow/releases/latest).

### Windows (10 1809+, 64-bit)

- **`618wow-setup.exe`** installs for your user, with no admin needed.
- **`618wow-<version>-windows-x86_64.zip`** is portable: unzip it and
  run `618wow.exe`.

The app is not code-signed yet. If SmartScreen blocks it, choose **More
info**, then **Run anyway**.

### Linux (x86_64, GTK 4.14+)

```sh
curl -fsSL https://raw.githubusercontent.com/re-ton618/618wow/main/scripts/install-linux.sh | sh
```

That command installs the app for your user in `~/.local/opt/618wow` and
adds a launcher entry. Run it with `--uninstall` to remove the app. Your
settings in `~/.local/share/com.wow618.app` are kept.

There are also a **`.deb`** for Debian and Ubuntu 24.04+, an **`.rpm`** for
Fedora and openSUSE, and `packaging/aur/PKGBUILD` for `makepkg -si`.

## Run it from source

You need **Rust 1.97** or newer and **GTK 4** (on Linux).

```sh
git clone https://github.com/re-ton618/618wow
cd 618wow
cargo run --release                                  # finds your installs
cargo run --release -- "path/to/World of Warcraft"   # opens that one
```

CurseForge addons are checked without a key, through the JSON CurseForge's
own pages read (`www.curseforge.com/api/v1`): mod by mod, by the id the TOC
files name. A CurseForge API key in Settings
([console.curseforge.com](https://console.curseforge.com)) switches to the
official API, which also recognises addons whose TOC names no site by their
fingerprint. A build can ask a proxy instead of the site:
`CURSEFORGE_PROXY=https://… cargo build --release` (the Cloudflare Worker in
`worker/curseforge`). Wago addons need a key from
[addons.wago.io](https://addons.wago.io); without one, an addon that names
only Wago is looked for on GitHub (in the
[catalogue of its addons](https://github.com/layday/github-wow-addon-catalogue),
by the ids its TOC files name) and on WoWInterface, and updated from there.
A GitHub token is optional: releases made with the packager are read
without GitHub's API, which only the rest still count against.

### Command line

Without a window, against the install the window would open (or the one
`--install` names), keeping what it changes where the window reads it:

```sh
618wow list                       # name, version, source, flags; a line each
618wow update --all               # or: 618wow update <addon>…
618wow install <link>             # a CurseForge, WoWInterface, GitHub or Wago page, or an Install button's link
618wow backup                     # zips WTF into 618wow-backups
618wow help
```

Each takes `--install <folder>` and `--flavor <forever|retail|classic|classicera|anniversary>`.
Exit codes: 0 done, 1 something failed, 2 a wrong command line. Run it
with the window closed: an open window keeps its own copy of what was
installed and writes it back over the command line's on its next change.

## Keyboard

| Key | Does |
| --- | --- |
| `F5` | Read the addons again and check for updates |
| `Ctrl+1` `Ctrl+2` | Installed, Updates |
| `Ctrl+F` `Ctrl+K` | Search |

## Development

```sh
cargo run      # the desktop build
cargo test     # the TOC reader, grouping, fingerprints, sites, installer, backups, CLI and UI, headless, offline
```

| Module | Holds |
| --- | --- |
| `src/wow/` | The game on disk: installs, flavors, TOC files, grouping. No UI. |
| `src/source/` | The update sites, and links to their pages. No UI. |
| `src/installer.rs` | Unpacking a download into AddOns, and removing. No UI. |
| `src/ops.rs`, `src/backup.rs`, `src/pack.rs` | Updating, installing from a link, settings backups, addon packs (zips with what is kept about each addon): shared by the window and the command line. No UI. |
| `src/store.rs` | The app's state and every action, run off the UI thread. |
| `src/app_update.rs` | The app's own updates: checking, downloading, installing. |
| `src/cli.rs` | The command line. |
| `src/shell/`, `src/ui/` | The window and its shared controls. |
| `src/theme.rs`, `themes/*.json` | The color roles, and one file per theme. |

The UI follows the 618 style: everything is a block, a color is always a
theme role, a size is a named constant, and messages are strips, never
dialogs (but for the prompt that offers a newer 618wow).

### Releasing

1. Raise `version` in `nsh.json` and `Cargo.toml` alike, and write
   `RELEASE_NOTES.txt`.
2. Commit, then `git tag v<version> && git push origin main v<version>`.

`.github/workflows/release.yml` builds the Windows installer and portable
zip and the Linux archive, `.deb` and `.rpm`, signs the update manifest
(`latest.json`) with the `NSH_UPDATE_KEY` secret (the key of `nsh.json`'s
`publicKey`), and publishes the release.

## License

[GPL-3.0](LICENSE).
