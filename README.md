<h1 align="center">618wow</h1>

<p align="center">
  <strong>A native World of Warcraft addon manager.</strong><br />
  Your addons, their updates and where they come from, in one dense window, written in Rust.
</p>

---

## What it does

- Finds your WoW installs (Battle.net under Wine or Bottles, mounted Windows
  drives, or a folder you pick) and lists the addons of each flavor.
- Reads every addon from its TOC files and groups the folders of one
  download into one addon (ElvUI's three folders are one row).
- Checks for updates on Tukui, WoWInterface, CurseForge (with your own API
  key) and GitHub, then updates one addon or all of them.
- Removes an addon after asking again, in place. Your addon settings in
  `WTF` are never touched.
- Exports the addon list as JSON, to the clipboard or a file.
- 25 themes, switched live from Settings.

## Run it

You need **Rust 1.97** or newer and **GTK 4** (on Linux).

```sh
git clone https://github.com/re-ton618/618wow
cd 618wow
cargo run --release                                  # finds your installs
cargo run --release -- "path/to/World of Warcraft"   # opens that one
```

CurseForge addons are only checked once you add an API key in Settings
(get one at [console.curseforge.com](https://console.curseforge.com)). A
GitHub token is optional; it lifts GitHub's rate limit.

## Keyboard

| Key | Does |
| --- | --- |
| `F5` | Read the addons again and check for updates |
| `Ctrl+1` `Ctrl+2` | Installed, Updates |
| `Ctrl+F` `Ctrl+K` | Search |

## Development

```sh
cargo run      # the desktop build
cargo test     # the TOC reader, grouping, sites, installer and UI, headless, offline
```

| Module | Holds |
| --- | --- |
| `src/wow/` | The game on disk: installs, flavors, TOC files, grouping. No UI. |
| `src/source/` | The update sites. No UI. |
| `src/installer.rs` | Unpacking a download into AddOns, and removing. No UI. |
| `src/store.rs` | The app's state and every action, run off the UI thread. |
| `src/shell/`, `src/ui/` | The window and its shared controls. |
| `src/theme.rs`, `themes/*.json` | The color roles, and one file per theme. |

The UI follows the 618 style: everything is a block, a color is always a
theme role, a size is a named constant, and messages are strips, never
dialogs.
