set shell := ["bash", "-euo", "pipefail", "-c"]

uv := "uv run --locked"
default_formats := if os() == "macos" { "app,dmg" } else if os() == "windows" { "nsis" } else { "deb,appimage" }

# List the available commands.
default:
    @just --list

# Run the desktop app in a debug build.
[group('Development')]
run:
    cargo run -p thasia-app

# Format Rust and Python sources.
[group('Checks')]
fmt:
    cargo fmt --all
    {{ uv }} ruff format scripts

# Run every check CI runs on the Rust workspace and the tooling scripts.
[group('Checks')]
check: check-rust check-scripts

# Check Rust formatting, lints, tests and unused dependencies.
[group('Checks')]
check-rust:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets --locked -- -D warnings
    cargo nextest run --workspace --locked
    cargo machete

# Lint and test the Python tooling and the GitHub workflows.
[group('Checks')]
check-scripts:
    {{ uv }} ruff check scripts
    {{ uv }} ruff format --check scripts
    {{ uv }} actionlint .github/workflows/*.yml
    {{ uv }} pytest -q

# Check the legacy Svelte frontend; drop with src/ when the Tauri app is removed.
[group('Checks')]
check-web:
    pnpm install --frozen-lockfile
    pnpm format:check
    pnpm lint
    pnpm check
    pnpm build

# Run Rust tests, optionally only those matching FILTER.
[group('Checks')]
test *filter:
    cargo nextest run --workspace --locked {{ filter }}

# Run everything the CI workflow runs.
[group('Checks')]
ci: check check-web

# Build installers with cargo-packager; defaults to the formats of this OS.
[group('Packaging')]
package formats=default_formats:
    cargo packager --release -p thasia-app --formats {{ formats }}

# Generate the app icon set from a square PNG of at least 1024px.
[group('Packaging')]
icon source out_dir="crates/thasia-app/icons":
    {{ uv }} scripts/generate_icons.py {{ quote(source) }} --out-dir {{ quote(out_dir) }}
