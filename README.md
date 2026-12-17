<div align="center">

<img src="assets/logo.svg" height="96" alt="lazytarget logo: a gruvbox target mark">

# lazytarget

**a minimal tui for running make, just, cargo, package.json and taskfile targets without remembering flags.**

[![CI passing](https://img.shields.io/badge/CI-passing-b8bb26?style=for-the-badge&logo=github&logoColor=282828)](https://github.com/programmersd21/lazytarget/actions/workflows/ci.yml)
[![release](https://img.shields.io/github/v/release/programmersd21/lazytarget?style=for-the-badge&logo=github&logoColor=ebdbb2&color=83a598)](https://github.com/programmersd21/lazytarget/releases)
[![license MIT](https://img.shields.io/badge/license-MIT-fe8019?style=for-the-badge)](LICENSE)
![rust 2024 edition](https://img.shields.io/badge/rust-2024-fb4934?style=for-the-badge&logo=rust&logoColor=ebdbb2)
![linux, macos and windows](https://img.shields.io/badge/platforms-linux%20%7C%20macos%20%7C%20windows-d3869b?style=for-the-badge)

[Why](#why) · [Install](#install) · [Keybindings](#keybindings--mouse) · [Themes & config](#themes--config) · [Contributing](CONTRIBUTING.md)

</div>

<p align="center">
  <img src="assets/demo.gif" width="720" alt="lazytarget in action: browsing targets, filtering the list, and running one in the embedded terminal">
</p>

<h2 align="center">why</h2>

- unifies `Makefile`, `justfile`, `package.json` (`bun`/`pnpm`/`yarn`/`npm`), `Cargo.toml` (`bins`, `.cargo/config.toml` aliases, `xtask`), and `Taskfile.yml` in one place.
- walks up from `./` toward the `.git` root (to the filesystem root when there is none) so monorepo root recipes sit right next to nested package targets, each running in its own `cwd`.
- zero setup, zero async runtime bloat, transparent terminal background by default.

<h2 align="center">install</h2>

```sh
cargo install lazytarget
```

prebuilt static binaries are on [github releases](https://github.com/programmersd21/lazytarget/releases):

```sh
curl -fsSL https://github.com/programmersd21/lazytarget/releases/latest/download/lazytarget-x86_64-unknown-linux-musl.tar.gz | tar -xz -C ~/.local/bin
```

or build from source:

```sh
git clone https://github.com/programmersd21/lazytarget
cd lazytarget
cargo install --path .
```

<h2 align="center">keybindings &amp; mouse</h2>

| key / action | what it does |
| --- | --- |
| `j` / `k` / `up` / `down` | move selection (or scroll pty output when focused) |
| `/` | filter targets |
| `enter` | run target in embedded pty |
| `I` | drop into native foreground tty |
| `e` | open `$EDITOR +<line> <file>` at exact target definition |
| `a` | set extra args or `KEY=VAL` env overrides |
| `w` | toggle gitignore-aware watch mode |
| `x` | send SIGHUP to running target |
| `y` | yank resolved command via osc 52 (works over ssh/tmux) |
| `tab` | cycle focus between targets, history, and output |
| `1` / `2` | switch inspector tab (`recipe` / `graph`) |
| `r` | rescan targets |
| `T` | cycle themes (`catppuccin-mocha`, `rose-pine`, `gruvbox-dark`, `tokyo-night`, `mono-phosphor`, `pywal`, `matugen`) |
| `?` | toggle help overlay |
| `q` | quit |
| `click` / `double-click` / `wheel` | focus pane, select/run target, scroll list or pty |

<h2 align="center">themes &amp; config</h2>

optional `~/.config/lazytarget/config.toml`:

```toml
theme = "matugen"
transparent = true

[[commands]]
name = "nuke-target"
cmd = "cargo clean"
```

`matugen` (`~/.cache/matugen/colors.json`) hot-reloads automatically when your wallpaper changes.

---

<p align="center">
  <a href="CONTRIBUTING.md">contributing</a> · <a href="CHANGELOG.md">changelog</a> · <a href="https://github.com/programmersd21/lazytarget/discussions">discussions</a> · <a href="LICENSE">MIT license</a>
</p>
