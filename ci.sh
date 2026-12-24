#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

lint/comments.py
(cd crates/web/ui && bun install --frozen-lockfile && bun run build && bun test)
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
python3 -m unittest discover -q -s scripts/tests -t scripts
