# Phase 0: does the plan work?

Checked on 30 December 2026 with llama.cpp b13837, goose 1.64.0 and MXC 1.3.0. "Linux" is a development machine with 4 processor cores and no graphics card. "Mac" is an Apple M4 with 24 GB of memory on macOS 26.6.

| Question | Linux | Mac | Windows |
| --- | --- | --- | --- |
| Can the app run local models itself? | Yes | Yes | Not tested |
| Can goose be the agent? | Yes | Yes | Not tested |
| Can small models do the work? | Yes, see below | Only a 3B model tried: 7 of 10 | Not tested |
| Does the sandbox hold? | Yes | Yes | Not tested |
| Installer under 120 MB | Not built | Yes, 75 MB | Not tested |
| Under 250 MB of memory when idle | Not measured | Yes, 192 MB | Not tested |

The Mac checks were run by hand. GitHub has not run the Mac and Windows checks in `.github/workflows/phase-0.yml` yet, because of a billing block on the account.

## Ten file tasks

One run of each task, every change approved. The target was 8 of 10. The tasks are short and clear, so this shows that the parts work together. It does not show how a model does on long or vague jobs.

| Model | Passed | Time per task |
| --- | --- | --- |
| Gemma 4 12B, Q4_K_M | 10 of 10 | 29 to 102 seconds, Linux |
| Qwen3.5-9B, Q4_K_M | 10 of 10 | 22 to 60 seconds, Linux |
| Spark-X2.6 4B, Q4_K_M | 10 of 10 | 9 to 46 seconds, Linux |
| Granite 4.2 3B, Q4_K_M | 7 of 10 | 4 to 21 seconds, Mac |

The 3B model is there to test the parts quickly and is not one Kothar will offer. Its failures are still worth knowing. Asked to rename a file, it replaced the file's text with the new name and said it had renamed it. Asked to sort a list, it lost a name from the original, saved the sorted list as a new file, and did not mention the damage. Both changes had been approved, because the test approves everything. So the approval card must show exactly what changes, and what a model says it did cannot be trusted.

## What we learned

**goose asks, but Kothar decides.** goose's own file tools work anywhere on the computer, and it brings about seventeen tools that small models have to read about each time. Kothar turns them off and gives the agent six tools that stay inside one folder. This cut the text a model reads before it starts from about 4,400 tokens to about 1,200 (counted with different models, so only roughly comparable). On the Linux machine, reading the longer version took more than a minute.

**An approval covers one exact change.** The app records what the user saw, and the tools refuse anything else. If the file changes in between, the change is refused.

**The sandbox goes around each command.** The plan put it around the whole agent, which would have needed a hole for the model server. A command needs no network, so it gets none, not even the local model server.

**goose contacts the internet on every start.** It downloads a model list from models.dev and has no switch to stop that. Kothar gives it a web proxy that does not exist, which blocks its web requests. This relies on goose respecting the proxy setting, so a firm block is still to do.

**Thinking is off for now.** With it on, the 3B model wrote hundreds of words before its first step.

## Known gaps

- Undo covers approved file changes, not what a command did. The copies are lost when the app closes.
- Changing the model starts a new conversation.
- A command can read the programs on the `PATH`, including any in the user's home folder.
- goose keeps its requests, which include file contents, in logs in the app's data folder.
- The installers are not signed by a registered developer, so macOS and Windows will warn about them.
- There is no Mac build for Intel processors: this llama.cpp release has none.
- Commands on a Mac need macOS 15 or later. On Windows they need Windows 11 24H2 with the August 2026 update. Without a sandbox, commands are off and approved file changes still work.
