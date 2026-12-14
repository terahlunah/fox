# use PowerShell instead of sh:
set shell := ["powershell.exe", "-c"]

default:
    @just --list

lint:
    cargo clippy --all-targets --all-features -- -D warnings
    cargo +nightly fmt --all --check
    cargo sort --check

fmt:
    cargo +nightly fmt --all
    cargo sort -w

build:
    cargo build

test:
    cargo test

# Install the fox CLI into ~/.cargo/bin.
install:
    cargo install --path . --locked

# Run a fox script on an input file.
run file input:
    cargo run -q -- {{file}} {{input}}

# Rewrite the expectation blocks of tests/cases after a deliberate change; review with git diff.
bless:
    $env:FOX_BLESS = '1'; cargo test --test cases
