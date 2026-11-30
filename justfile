default:
    @just --list

# Build every crate
build:
    cargo build --workspace

# Run the CLI
run *args:
    cargo run --quiet --package homekeeper-cli -- {{args}}

# Run all tests
test:
    cargo test --workspace

# Format the code
fmt:
    cargo fmt --all

# Check formatting and lints
lint:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- --deny warnings
