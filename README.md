# lazytarget

[![CI](https://github.com/programmersd21/lazytarget/actions/workflows/ci.yml/badge.svg)](https://github.com/programmersd21/lazytarget/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/programmersd/lazytarget)](https://github.com/programmersd21/lazytarget/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)

a minimal tui for running targets without remembering flags.

![demo](assets/demo.gif)

## why

- unifies `Makefile`, `justfile`, `package.json` (`bun`/`pnpm`/`yarn`/`npm`), `Cargo.toml` (`bins`, `.cargo/config.toml` aliases, `xtask`), and `Taskfile.yml` in one place.
- walks up from `./` toward the `.git` root (to the filesystem root when there is none) so monorepo root recipes sit right next to nested package targets, each running in its own `cwd`.
- zero setup, zero async runtime bloat, transparent terminal background by default.

## install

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

## keybindings & mouse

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

## themes & config

optional `~/.config/lazytarget/config.toml`:

```toml
theme = "matugen"
transparent = true

[[commands]]
name = "nuke-target"
cmd = "cargo clean"
```

`matugen` (`~/.cache/matugen/colors.json`) hot-reloads automatically when your wallpaper changes.
