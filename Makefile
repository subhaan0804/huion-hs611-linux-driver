# `just` is not installed on the target machine, so the task runner is make.
.PHONY: check fmt lint test run-gui replay

check: fmt lint test

fmt:
	cargo fmt --all --check

lint:
	cargo clippy --workspace --all-targets -- -D warnings

test:
	cargo test --workspace

run-gui:
	cargo run -p inkdeck-gui

# Runs a capture through the full pipeline and prints the result.
# Touches neither the tablet nor uinput: make replay FIXTURE=fixtures/keys.bin
replay:
	cargo run -p inkdeck-daemon -- --replay $(FIXTURE) --dry-run
