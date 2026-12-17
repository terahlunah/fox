# PowerShell on Windows, sh elsewhere; recipes stick to commands both understand.
set windows-shell := ["powershell.exe", "-NoProfile", "-c"]

bless_env := if os() == "windows" { "$env:FOX_BLESS = '1';" } else { "FOX_BLESS=1" }
python := if os() == "windows" { "python" } else { "python3" }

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

# Time the bench/ workloads: `just bench [-Filter name] [-Runs n] [-Save]` (-Save sets the baseline).
bench *args:
    cargo build --profile profiling -q
    {{ if os() == "windows" { "powershell" } else { "pwsh" } }} -NoProfile -ExecutionPolicy Bypass -File bench/run.ps1 {{args}}

# Install the fox CLI into ~/.cargo/bin.
install:
    cargo install --path . --locked

# Run a fox script on an input file.
run file input:
    cargo run -q -- {{file}} {{input}}

# Rewrite the expectation blocks of tests/cases, site/tour and site/recipes, and the snippets embedded in site/index.html and site/recipes.html; review with git diff.
bless:
    {{bless_env}} cargo test --test cases

# Regenerate the builtin docs from the registry: editors/vscode/fox-docs.json, the docs/spec.md section, the site/reference.html list and site/llms*.txt.
docs:
    {{bless_env}} cargo test -q builtins::docs

# Refresh everything the VS Code extension uses: builtin docs and the fox binary (diagnostics).
vscode: docs install
    @echo "Done. Run 'Developer: Reload Window' in VS Code to pick up the changes."

# Build the interpreter as WebAssembly for the website's playground (site/fox.wasm).
wasm:
    cargo build --release --lib --target wasm32-unknown-unknown
    cp target/wasm32-unknown-unknown/release/fox_wasm.wasm site/fox.wasm

# Serve the website locally (copies the generated builtin docs and the playground's interpreter into site/ first).
site: docs wasm
    cp editors/vscode/fox-docs.json site/fox-docs.json
    @echo "http://localhost:8000"
    {{python}} -m http.server 8000 --directory site
