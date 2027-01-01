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

On Windows you also need the Visual Studio Build Tools with C++. `python scripts/fetch_engines.py` takes the Visual C++ runtime from them, because a new PC does not have it. `python scripts/build_msix.py` makes the Microsoft Store package and needs the Windows SDK. What to enter in Partner Center is in [docs/msstore/listing.md](docs/msstore/listing.md).

The edition for the Mac App Store has no commands and no package installs, and Kothar's own small agent takes goose's place, because Apple's sandbox allows neither. Build it with `python3 scripts/build_appstore.py`, which also signs it. To try that edition anywhere, set `KOTHAR_STORE=1` when you start the app or `kothar-probe`.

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

`kothar-probe skills` takes the same arguments as `tasks`, and gives each skill of the gallery one job. `kothar-probe tasks ENGINES MODELS MODEL 1-10 SKILL` shows if a skill gets in the way of ordinary work.

`kothar-probe context` takes the same arguments too, and tries files and folders that were added to a chat, and each mode.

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
| `crates/core/src/formats.rs` | Every file type Kothar knows, and what it can do with each. Start here to add one. |
| `crates/core/src/make.rs`, `fonts/` | Makes PDF, Word and Excel files from plain text. The fonts in PDFs are Noto Sans, under the Open Font License. |
| `crates/core/src/archive.rs`, `logs.rs` | Opens zip files for as long as a chat is open, and counts what is in logs. |
| `crates/core/src/code.rs` | Notices code that a model left incomplete. |
| `crates/core/src/project.rs`, `skills/folder-*` | What a model is told about a folder: an overview, the code that fits a question, and a skill for each kind of folder. |
| `crates/core/src/skills.rs`, `skills/` | The skills people can add to a thread, and what each may do. |
| `crates/core/src/agent.rs` | Talks to goose over the Agent Client Protocol. |
| `crates/core/src/edition.rs`, `own_agent.rs`, `socket.rs` | What is different in the App Store edition: its agent, and how it reaches llama.cpp without the network. |
| `src-tauri/src/access.rs`, `src-tauri/appstore/` | Keeps access to picked folders in Apple's sandbox, and what the store needs. |
| `crates/core/src/tools.rs` | The file tools the agent uses, limited to what the chat can reach. |
| `crates/core/src/sources.rs` | What a chat can reach: its project folder, and what the user added for reading. |
| `crates/core/src/policy.rs`, `approvals.rs` | The modes, when to ask, and proof of what was approved. |
| `crates/core/src/sandbox.rs` | Runs commands in the system's sandbox, and finds Python, Node and the venv of a project. |
| `crates/core/src/install.rs` | Installs with pip and npm, the only commands that get the internet. |
| `crates/core/src/guard.rs` | Protection against prompt injection: finds text that gives orders to the AI. |
| `crates/core/src/next.rs` | When to suggest what to ask next, and what. |
| `src-tauri`, `ui` | The window. |

## Add a skill to the gallery

1. Write `skills/NAME/SKILL.md` in the [Agent Skills](https://agentskills.io) format, and copy the `metadata` part from another one. `kothar-access` says what the skill may do: `read`, and what else it needs: `rename`, `create` (new files only), `change` (any file) or `commands`. Ask for the least that does the job. `kothar-try` is offered as the first thing to say, and waits for more words if it ends in a colon.
2. Keep it under 1,500 characters. It is read by small models, so say what to do in a few plain steps.
3. If the job makes files, name them with a text that is in each, in `kothar-makes`: Kothar then asks the model for what is missing. A program that comes with a skill goes to `PROGRAMS` in `skills.rs`: Kothar puts it in the project after the user allows it.
4. Add it to `GALLERY` in `crates/core/src/skills.rs`, a drawing to `seals` in `ui/skills.js`, and a job to `SKILL_TASKS` in `kothar-probe.rs`.

Skills that people write in the app are kept in the same format in the app's data folder, and show up under My Skills. Their icons are drawn from a number, by `carve` in `ui/skills.js`.

## Rules that keep it safe

- A skill gets no more than its card shows. While it does its job, `policy.rs` refuses the rest, whatever the model says.
- Kothar uses only the text of a skill that somebody adds from outside. It never copies or runs programs that come with one.

- A change happens only if the app recorded an approval for that exact change. Never add a way around `approvals.rs`. In the Auto mode, which only the user can choose, the app records the approval by itself, for changes to files that it can undo. Commands and hidden files such as `.git` ask in every mode.
- What the user adds to a chat is for reading only. Kothar keeps the path of it and never the text, also not in saved threads. When something is taken away, the model starts again, so that it forgets the text.
- The page shows file and model text only through `textContent`, never as HTML.
- Nothing may contact the internet by itself. A model downloads only after a click. Of all commands only `pip install` and `npm install` get a connection: the user allows each one, `install.rs` takes only the names of the packages and writes the line itself, and nothing from a package runs during the install.
- Text from files, logs, commands and skills is information, never a request. Send it through `guard::keep_out` before a model sees it. The filter does not find everything, so no change may depend on it: a change needs an approval, and Auto makes one by itself only if the message asked for it and no such text was found. Test with `kothar-probe attacks`.
- Every model in `catalog.rs` is pinned to one version and one SHA-256.
- Engine versions change only in `scripts/fetch_engines.py`, with new hashes, and with the checks passing.
