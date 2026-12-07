# List all recipes
default:
    @just --list

# Build the whole workspace
build:
    cargo build --workspace --all-targets

# Run all tests
test:
    cargo test --workspace

# Run clippy, treating warnings as errors
lint:
    cargo clippy --workspace --all-targets -- -D warnings

# Format the workspace
fmt:
    cargo fmt --all

# Check formatting only (for CI)
fmt-check:
    cargo fmt --all --check

# Full pre-commit check: formatting, lint, tests
check: fmt-check lint test

# Build the API docs and open them in a browser
doc:
    cargo doc --workspace --no-deps --open

# Regenerate the docs snippets and insta snapshots
update-snippets:
    HORNERO_UPDATE_SNIPPETS=1 cargo test -p hornero-docs

# Run the todo example (config and sqlite paths are relative to the working directory)
example:
    cd examples/todo && cargo run

# Run the ledger example's API on 127.0.0.1:8000
ledger-backend:
    cd examples/ledger/apps/backend && cargo run

# Run the ledger example's Nuxt front end on localhost:3000 (proxies /api to the API)
ledger-frontend:
    cd examples/ledger/apps/frontend && pnpm install && pnpm dev

# Test the ledger example: API unit and integration tests, front-end unit and component tests,
# type checks, then end-to-end tests in a browser (they start their own API and front end)
ledger-test:
    cargo test -p ledger
    cd examples/ledger/apps/frontend && pnpm install && pnpm test && pnpm typecheck && pnpm test:e2e

# Coverage summary (requires cargo-llvm-cov: cargo install cargo-llvm-cov)
coverage:
    cargo llvm-cov --workspace --summary-only

# Coverage HTML report, written to target/llvm-cov/html
coverage-html:
    cargo llvm-cov --workspace --html --open

# Coverage lcov report, written to target/llvm-cov/lcov.info (for CI or editors)
coverage-lcov:
    cargo llvm-cov --workspace --lcov --output-path target/llvm-cov/lcov.info

# Remove coverage artifacts
coverage-clean:
    cargo llvm-cov clean --workspace
