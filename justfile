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

# Regenerate the builtin docs from the registry: editors/vscode/fox-docs.json and the docs/spec.md section.
docs:
    $env:FOX_BLESS = '1'; cargo test -q builtins::docs

# Refresh everything the VS Code extension uses: builtin docs and the fox binary (diagnostics).
vscode: docs install
    @echo "Done. Run 'Developer: Reload Window' in VS Code to pick up the changes."
