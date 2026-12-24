# psst

psst gathers messages from apps, scripts and machines in one server, and lets views (the web app, the CLI) read them and answer the source that asked.

## Docs

Read the doc for the part you touch before changing it. [docs/PSST.md](docs/PSST.md) has the requirements, the concepts and the map. Each file in [docs/features/](docs/features/) holds the requirements and design of one part: [PROTOCOL](docs/features/PROTOCOL.md), [VIEWS](docs/features/VIEWS.md), [WEB](docs/features/WEB.md), [RELAY](docs/features/RELAY.md), [SNITCH](docs/features/SNITCH.md), [SERVER](docs/features/SERVER.md). Their numbered requirements are the contract; a change that breaks one needs the user's agreement first. The docs hold only the contract: requirements, concepts and user-visible behaviour, with no source paths or file names. Update them only when one of those changes, never for a bug fix, a refactor or an internal mechanism.

## Crates

| Crate | Role |
|---|---|
| `protocol` | Messages, frames, keys and signatures, shared by everything else |
| `client` | Source and view clients that the other crates use to talk to a server or relay |
| `server` | The server (container), with its SQLite store |
| `relay` | `psst-relay`, the per-machine queue |
| `snitch` | `snitch`, which runs scripts and speaks for them |
| `cli` | `psst`, the CLI view |
| `web` | `psst-web`, the web app's Rust backend (view and source) |
| `desktop` | `psst-desktop`, the Linux tray and D-Bus notification view |
| `e2e` | Starts a real server and relay in-process, for the tests in `crates/e2e/tests/` and the web crate's |

The web app's front end is Preact and TypeScript in `crates/web/ui/`, built with bun. `rust-embed` compiles `ui/dist/` into the binary, so build the UI (`bun run build` there) before building or testing the `web` crate.

`scripts/` holds the Python scripts the snitch ships (`journal.py`, `containers.py`) and `snitch.py`, the helper they import. They use only the standard library.

## Security

Every message, outcome, confirmation and view login is signed with Ed25519, and each signature names what it's for. The relay holds no secret. Keep it that way: don't make anything trust a party in the middle, and don't let a view do more than its key allows.

## No comments

`lint/comments.py` fails CI on any comment in Rust, Python, shell, TOML, YAML or Dockerfiles. Write code that reads without them, and put the why in the docs. `lint/comments.py --fix` strips them.

## Tests

`./ci.sh` runs everything CI runs: the comment lint, the UI build, type check and tests, fmt, clippy with `-D warnings`, the Rust tests, and the scripts' unittests. Run it before saying something works.

## Mock data

`cargo build -p psst-web && cargo run -p psst-e2e --example mock` serves the web app over made-up data that covers its states: long names, every kind of body, questions, a quiet home, a device that only reads. The page it prints lists them, sends live messages and stops the server. Use it to check a change to the UI, and add a state there when you add one to the app.

## Releases

A release is a commit `Release X.Y.Z` that bumps the workspace version in `Cargo.toml` and `Cargo.lock`, tagged `vX.Y.Z`. `release.yml` publishes the musl binaries from CI and pushes the `psst-server` and `psst-web` images to ghcr.io. Only release when asked.
