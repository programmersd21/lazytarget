<div align="center">

<img src="assets/logo.svg" height="96" alt="lazytarget logo: a gruvbox target mark">

# lazytarget

**a minimal tui for running make, just, cargo, package.json and taskfile targets without remembering flags.**

[![CI passing](https://img.shields.io/badge/CI-passing-b8bb26?style=for-the-badge&logo=github&logoColor=ebdbb2)](https://github.com/programmersd21/lazytarget/actions/workflows/ci.yml) [![release](https://img.shields.io/github/v/release/programmersd21/lazytarget?style=for-the-badge&logo=github&logoColor=ebdbb2&color=83a598)](https://github.com/programmersd21/lazytarget/releases) [![license MIT](https://img.shields.io/badge/license-MIT-fe8019?style=for-the-badge)](LICENSE) ![rust 2024 edition](https://img.shields.io/badge/rust-2024-fb4934?style=for-the-badge&logo=rust&logoColor=ebdbb2) ![linux, macos and windows](https://img.shields.io/badge/platforms-linux%20%7C%20macos%20%7C%20windows-d3869b?style=for-the-badge)

[Why](#why) · [Install](#install) · [Keybindings](#keybindings--mouse) · [Themes & config](#themes--config) · [Contributing](CONTRIBUTING.md)

<img src="assets/demo.gif" width="720" alt="lazytarget in action: browsing targets, filtering the list, and running one in the embedded terminal">

</div>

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

on windows, targets run through `%ComSpec%` (cmd.exe) since a stock windows install has no `sh`. set `LAZYTARGET_SHELL` to a sh-compatible shell (like Git Bash) if you would rather use one. env overrides from the args prompt (`a`) are passed to the process directly, so `KEY=VAL` works on windows too, quotes and spaces included.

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

## parser limitations

the make, just and taskfile parsers are deliberately small: they read target names out of the file instead of asking the tool itself (letting make parse your makefile would run its `$(shell ...)` calls, which is a lot of trust for a list view). the trade-off is that parts of each format are invisible:

- make: single-target rules only. pattern rules, multi-target rules (`a b: deps`) and variables are skipped
- just: recipes starting with `_` are hidden, which is just's private convention. attributes like `[private]` are not understood, so a non-underscore recipe under `[private]` still shows up
- taskfile: only `tasks:` keys at two-space indent ending in `:`. same-line deps (`build: [setup]`) and included taskfiles are not picked up, and quoted keys keep their quotes in the display name
- cargo: a virtual workspace root gets no invented check/test/build rows, only bins, aliases and xtask
- package.json: script values that are not strings are skipped

watch mode (`w`) watches from the launch directory up to the `.git` root, the same span discovery scans, so editing a root Makefile from a nested package still triggers a rerun. with no `.git` anywhere it just watches the launch directory.

---

[contributing](CONTRIBUTING.md) · [changelog](CHANGELOG.md) · [discussions](https://github.com/programmersd21/lazytarget/discussions) · [MIT license](LICENSE)
