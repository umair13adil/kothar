# Working on Kothar

Kothar is in phase 0: a bare app that tests whether the plan works. What it found is in [docs/phase-0.md](docs/phase-0.md).

## Build it

You need Rust, Python 3 and Node (only for the Tauri command line).

```sh
python3 scripts/fetch_engines.py       # llama.cpp and goose, pinned and checked
npx @tauri-apps/cli@2 dev              # run the app
npx @tauri-apps/cli@2 build            # build the installer
```

If the Mac build stops with "AppleEvent timed out", Finder did not answer. Run the build with `CI=true` in front, which skips arranging the installer window.

Supported: Macs with Apple silicon on macOS 15 or later, and 64-bit Windows. Commands need Windows 11 24H2 or later with recent updates. Linux works for development.

To try it, put one or more `.gguf` model files in a folder, start the app, choose that folder, then choose a folder to work in.

## Check it

```sh
cargo test -p kothar-core
cargo run -p kothar-core --bin kothar-probe -- sandbox
cargo run -p kothar-core --bin kothar-probe -- server src-tauri/engines MODELS_FOLDER
cargo run -p kothar-core --bin kothar-probe -- edit src-tauri/engines MODELS_FOLDER MODEL
cargo run -p kothar-core --bin kothar-probe -- tasks src-tauri/engines MODELS_FOLDER MODEL
```

`kothar-probe` runs the phase 0 checks with the same code as the app. `server` needs two models in the folder.

For the installer size and idle memory, build the installer, then run `python3 scripts/measure.py` (it needs `pip install psutil`).

Run these on your own computer before you open a pull request. The automatic builds on GitHub are paused, so say in the pull request what you ran and on which system. Nothing checks Windows automatically for now.

## Where things are

| Path | What it does |
| --- | --- |
| `crates/core/src/source.rs` | What any source of models must offer. llama.cpp is the first. |
| `crates/core/src/llama.rs` | Starts llama.cpp and switches models. |
| `crates/core/src/agent.rs` | Talks to goose over the Agent Client Protocol. |
| `crates/core/src/tools.rs` | The file tools the agent uses, limited to one folder. |
| `crates/core/src/policy.rs`, `approvals.rs` | When to ask, and proof of what was approved. |
| `crates/core/src/sandbox.rs` | Runs commands in the system's sandbox. |
| `src-tauri`, `ui` | The window. |

## Rules that keep it safe

- A change happens only if the app recorded an approval for that exact change. Never add a way around `approvals.rs`.
- The page shows file and model text only through `textContent`, never as HTML.
- Nothing may contact the internet by itself.
- Engine versions change only in `scripts/fetch_engines.py`, with new hashes, and with the checks passing.
