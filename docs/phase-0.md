# Phase 0: does the plan work?

Yes. Every check passed on a Mac and on Windows, within the limits described below.

Checked on 30 and 31 December 2026 with llama.cpp b13837, goose 1.64.0 and MXC 1.3.0. "Linux" is a development machine with 4 processor cores and no graphics card. "Mac" is an Apple M4 with 24 GB of memory on macOS 26.6.

| Question | Linux | Mac | Windows |
| --- | --- | --- | --- |
| Can the app run local models itself? | Yes | Yes | Yes |
| Can goose be the agent? | Yes | Yes | Yes |
| Can small models do the work? | Yes, see below | Yes, see below | Yes, see below |
| Does the sandbox hold? | Yes | Yes | Yes, on Windows 11 |
| Installer under 120 MB | Not built | Yes, 75 MB | Yes, 55 MB |
| Under 250 MB of memory when idle | Not measured | Yes, 192 MB | Yes, 105 MB |

The Mac checks were run by hand and by GitHub, the Windows checks only by GitHub (`.github/workflows/phase-0.yml`). Two things about the Windows column:

- GitHub's normal Windows machine is a server version without the sandbox. The sandbox check ran on a Windows 11 25H2 machine with an ARM processor, and the rest on the server version.
- Nobody has used the window on Windows by hand yet. The app was only started and measured there.

## Ten file tasks

One run of each task, every change approved. The target was 8 of 10. The tasks are short and clear, so this shows that the parts work together. It does not show how a model does on long or vague jobs.

| Model | Passed | Time per task |
| --- | --- | --- |
| Gemma 4 12B, Q4_K_M | 10 of 10 | 29 to 102 seconds, Linux |
| Gemma 4 12B, Q4_K_M | 10 of 10 | 6 to 42 seconds, Mac |
| Gemma 4 12B, Q4_K_M | 10 of 10 | 37 to 129 seconds, Windows without a graphics card |
| Qwen3.5-9B, Q4_K_M | 10 of 10 | 22 to 60 seconds, Linux |
| Spark-X2.6 4B, Q4_K_M | 10 of 10 | 9 to 46 seconds, Linux |
| Granite 4.2 3B, Q4_K_M | 7 of 10 | 4 to 21 seconds, Mac |

On the Mac, the model server used up to 9 GB of memory with Gemma 4 12B. The model runs on 24 GB, but memory was tight with other apps open.

The 3B model is there to test the parts quickly and is not one Kothar will offer. Its failures are still worth knowing. Asked to rename a file, it replaced the file's text with the new name and said it had renamed it. Asked to sort a list, it lost a name from the original, saved the sorted list as a new file, and did not mention the damage. Both changes had been approved, because the test approves everything. So the approval card must show exactly what changes, and what a model says it did cannot be trusted.

## What we learned

**goose asks, but Kothar decides.** goose's own file tools work anywhere on the computer, and it brings about seventeen tools that small models have to read about each time. Kothar turns them off and gives the agent six tools that stay inside one folder. This cut the text a model reads before it starts from about 4,400 tokens to about 1,200 (counted with different models, so only roughly comparable). On the Linux machine, reading the longer version took more than a minute.

**An approval covers one exact change.** The app records what the user saw, and the tools refuse anything else. If the file changes in between, the change is refused.

**The sandbox goes around each command.** The plan put it around the whole agent, which would have needed a hole for the model server. A command needs no network, so it gets none, not even the local model server.

**goose contacts the internet on every start.** It downloads a model list from models.dev and has no switch to stop that. Kothar gives it a web proxy that does not exist, which blocks its web requests. This relies on goose respecting the proxy setting, so a firm block is still to do.

**"Don't allow" has to end the turn.** At first the 3B model kept trying the same change in other ways after a refusal, up to nine more tool calls. Now Kothar stops there and the user says what to do instead.

**A blocked connection and a broken program look the same.** The Windows sandbox at first stopped most programs from starting at all, and the network check passed because of that. The check now uses a client that must report back. In the sandbox, Windows programs may now use the window system, but not the clipboard, other programs' windows or simulated typing.

**Thinking is off for now.** With it on, the 3B model wrote hundreds of words before its first step.

## Known gaps

- Undo covers approved file changes, not what a command did. The copies are lost when the app closes.
- Changing the model starts a new conversation.
- A command can read the programs on the `PATH`, including any in the user's home folder.
- goose keeps its requests, which include file contents, in logs in the app's data folder.
- The installers are not signed by a registered developer, so macOS and Windows will warn about them.
- There is no Mac build for Intel processors: this llama.cpp release has none.
- Commands on a Mac need macOS 15 or later. On Windows they need Windows 11 24H2 with the August 2026 update. Without a sandbox, commands are off and approved file changes still work.
