.PHONY: check test build clean

check:
	cargo check --all-targets

test:
	cargo test --locked

build:
	cargo build --release --locked

clean:
	cargo clean
