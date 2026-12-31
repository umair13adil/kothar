# Working on Kothar

Phase 0, a bare app that tested whether the plan works, is done. What it found is in [docs/phase-0.md](docs/phase-0.md).

## Build it

You need Rust, Python 3 and Node (only for the Tauri command line). On a Mac you also need Xcode with the macOS 26 SDK or later, for the small Apple Intelligence program.

```sh
python3 scripts/fetch_engines.py       # llama.cpp and goose, pinned and checked
npx @tauri-apps/cli@2 dev              # run the app
npx @tauri-apps/cli@2 build            # build the installer
```

If the Mac build stops with "AppleEvent timed out", Finder did not answer. Run the build with `CI=true` in front, which skips arranging the installer window.

Supported: Macs with Apple silicon on macOS 15 or later, and 64-bit Windows. Commands need Windows 11 24H2 or later with recent updates. Linux works for development.

The app finds models that are already on the computer (Hugging Face, LM Studio, Jan and Ollama folders) and can download others. Then open a project folder, or just chat.

## Check it

```sh
cargo test
cargo run -p kothar-core --bin kothar-probe -- sandbox
cargo run -p kothar-core --bin kothar-probe -- server src-tauri/engines MODELS_FOLDER
cargo run -p kothar-core --bin kothar-probe -- edit src-tauri/engines MODELS_FOLDER MODEL
cargo run -p kothar-core --bin kothar-probe -- tasks src-tauri/engines MODELS_FOLDER MODEL
cargo run -p kothar-core --bin kothar-probe -- ask src-tauri/engines MODELS_FOLDER MODEL PROJECT_FOLDER "A question"
```

`kothar-probe` runs the phase 0 checks with the same code as the app. `server` needs two models in the folder.

For the installer size and idle memory, build the installer, then run `python3 scripts/measure.py` (it needs `pip install psutil`).

Run these on your own computer before you open a pull request. The automatic builds on GitHub are paused, so say in the pull request what you ran and on which system. Nothing checks Windows automatically for now.

## Where things are

| Path | What it does |
| --- | --- |
| `crates/core/src/source.rs` | What any source of models must offer. llama.cpp is the first. |
| `crates/core/src/llama.rs` | Starts llama.cpp and switches models. |
| `crates/core/src/catalog.rs` | The models Kothar offers, pinned, and which one suits a computer. |
| `crates/core/src/computer.rs`, `library.rs` | The chip and memory, and the models already here. |
| `crates/core/src/download.rs` | Downloads a model, goes on after a stop, and checks it. |
| `crates/core/src/apple.rs`, `apple/` | Apple Intelligence, for chat only. |
| `crates/core/src/documents.rs` | Text out of PDF, Word, Excel and PowerPoint files, and the check of tables. |
| `crates/core/src/project.rs`, `skills/` | What a model is told about a folder: an overview, the code that fits a question, and a skill for each kind of folder. |
| `crates/core/src/agent.rs` | Talks to goose over the Agent Client Protocol. |
| `crates/core/src/tools.rs` | The file tools the agent uses, limited to one folder. |
| `crates/core/src/policy.rs`, `approvals.rs` | When to ask, and proof of what was approved. |
| `crates/core/src/sandbox.rs` | Runs commands in the system's sandbox. |
| `src-tauri`, `ui` | The window. |

## Rules that keep it safe

- A change happens only if the app recorded an approval for that exact change. Never add a way around `approvals.rs`.
- The page shows file and model text only through `textContent`, never as HTML.
- Nothing may contact the internet by itself. A model downloads only after a click.
- Every model in `catalog.rs` is pinned to one version and one SHA-256.
- Engine versions change only in `scripts/fetch_engines.py`, with new hashes, and with the checks passing.
