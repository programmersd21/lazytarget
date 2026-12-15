# Contributing

Thanks for helping out. This is a small Rust TUI, the bar is simple:
keep it small, keep it compiling warning-free, and don't add a
dependency where twenty lines would do.

## Development setup

You need a current stable Rust toolchain (the crate uses edition 2024).

```sh
git clone https://github.com/programmersd21/lazytarget
cd lazytarget
cargo build
```

## Checks

Run the same checks CI runs before opening a pull request:

```sh
just check
# the long way round, identical to CI:
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --locked
```

`make check` / `make test` also work if you don't have `just`.

## Pull requests

- Keep changes focused; one concern per PR is easier to review.
- Run the checks above and mention anything you couldn't run.
- Update `README.md` and this file when behavior, keybindings, or
  configuration changes. Add a `CHANGELOG.md` entry for notable changes.
- If you touch anything visible (`src/ui.rs`, `src/theme.rs`), the demo
  recording probably needs regenerating (see below).

## Regenerating the demo

The README gif comes from `assets/demo.tape` and needs
[vhs](https://github.com/charmbracelet/vhs) and ffmpeg installed. The
tape uses the **JetBrainsMono Nerd Font** family if it's installed:

```sh
cargo build
vhs assets/demo.tape
# or, with npm around:
npm run demo
```

## Code of conduct

This project follows the [Contributor Covenant](CODE_OF_CONDUCT.md).
Be kind, be direct, assume good faith.

## Reporting bugs

Use the bug report template under
[Issues](https://github.com/programmersd21/lazytarget/issues). For
security problems, don't open a public issue; see
[SECURITY.md](SECURITY.md).
