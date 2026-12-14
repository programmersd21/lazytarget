# run all checks
check:
    cargo fmt --check
    cargo clippy --all-targets -- -D warnings
    cargo test --locked

# run with matugen theme
run-matugen:
    cargo run -- --theme matugen
