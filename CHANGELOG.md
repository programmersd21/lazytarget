# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.1] - 2026-12-17

### Fixed

- Native Windows execution: targets now run through `%ComSpec%` (`cmd`)
  instead of assuming `sh` exists on a stock Windows install.
  `LAZYTARGET_SHELL` can still point at a sh-compatible shell, and env
  overrides from the args prompt are passed to the process natively.
- Extra args are tokenized like a shell instead of `split_whitespace`,
  so quoted values with spaces work, including env assignments like
  `FOO="a b"`. Arguments are re-quoted when the command is rendered
  and when it runs.
- Watch mode now watches from the launch directory up to the `.git`
  root, the same span discovery scans, so editing an ancestor
  `Makefile` from a nested package triggers a rerun.

### Changed

- Code split into smaller modules: one parser file per target format
  under `src/scan/`, rendering separated from UI state, and mouse/key
  handling extracted to `src/input.rs`. No behavior change.
- Hand-written parser limits are now pinned down by tests and listed
  in the README (make pattern and multi-target rules, taskfile
  same-line deps and included files, virtual cargo workspaces, and
  similar cases that discovery deliberately skips).

## [0.1.0] - 2026-12-15

### Added

- Unified target discovery across `Makefile`, `justfile`, `package.json`
  scripts, `Cargo.toml` binaries/aliases/`xtask`, and `Taskfile.yml`,
  walking up to the `.git` root with per-target working directories.
- Embedded PTY output pane, interactive foreground-tty mode (`I`),
  editor jump (`e`), extra args / env overrides (`a`), gitignore-aware
  watch mode (`w`), OSC 52 yank (`y`).
- Built-in themes plus pywal/matugen dynamic themes, with an optional
  `~/.config/lazytarget/config.toml`.
- Standard GitHub repository files: contributing guide, code of
  conduct, security policy, issue/PR templates, Dependabot, editorconfig.
- Demo recording is now a fuller tour of the app (navigation, inspector
  tabs, watch, filtering, running a target, focus cycling, args prompt,
  themes, help), recorded in JetBrainsMono Nerd Font.

### Fixed

- Demo tape runs the locally built binary (`./target/debug/lazytarget`)
  instead of assuming `lazytarget` is on `PATH`; regenerated
  `assets/demo.gif`, which previously showed `command not found`.
- Selection highlight no longer paints across the whole row past the
  selection bar; it now covers only the selected row's text spans.

### Removed

- Redundant `Taskfile.yml` from this repository (its targets were a
  subset of the justfile's). Taskfile support for other projects is
  unchanged.
