# Kothar - Local AI Agent

### BYOA, on your own machine.

**Bring your own agent. Give it real tools. Keep everything on your computer.**

![Kothar asks before it renames six invoices and creates a totals file](docs/images/hero.png)

*The pictures on this page are design previews. They show where Kothar is going. The test app you can build today is much plainer.*

> **Status: early build.** There is nothing to download yet. This page tells you where Kothar is going, and [what works today](#where-we-are) says how far along it is.

---

## The craftsman with the right tool

More than three thousand years ago, in the port city of Ugarit, scribes pressed their stories into wet clay. One of the names they kept was **Kothar**, the master craftsman.

Kothar was not the one who gave the orders or won the battles. He was the one people sent for when the job was too big for the tools they had.

In one tale he made two clubs for a hard fight and gave each a name that said what it was for. The first was not enough. The second finished the job.

In another he was asked to build a great house, and he said it needed a window. The owner said no. Kothar told him he would come round to it. He did.

That is the kind of helper we wanted. He makes the right tool for the job and tells you what it does. He speaks up when he disagrees, and the decision stays with you.

## Then we looked at our own computers

AI agents have become very good helpers. They can read a folder, fix a file and finish a dull job while you make tea.

But look at the usual deal. Your files travel to someone else's computer. Your history lives in someone else's account. The helper is rented, and the workshop is too.

Meanwhile, the machine on your desk can now run a capable model by itself. What it lacks is the workshop: a simple place to put a model, an agent and a set of tools together, without an evening in the terminal.

**Kothar is that workshop.**

## What BYOA means here

BYOA stands for **bring your own agent**. You may have met the idea in company software, where it means connecting an agent to somebody's cloud.

We mean something more personal. The agent works at *your* desk, on *your* files, by *your* rules. Use the one that comes with Kothar, or plug in one you already trust. Swap it whenever you like. Your threads, skills and memory stay with you, because they never belonged to the agent.

## What we are building

**Skills in one tap.** Need an agent that can sort invoices or tidy a spreadsheet? Tap **Add**. The card shows what the skill can touch before you say yes.

![The Skills page: six skills, each with an Add button and a list of what it can touch](docs/images/skills.png)

**Any local model, any time.** Kothar looks at your computer, suggests the model that suits it, and downloads it for you. Switch in the middle of a thread and carry on. On a supported Mac, Apple Intelligence is there from the first minute.

![The Models page: Gemma 4 12B picked for a Mac with 16 GB of memory, and other models with the memory each one needs](docs/images/models.png)

**An agent that asks first.** It works in the one folder you choose. You see the exact change before it happens, unless you switch a chat to Auto, and you can undo a whole turn.

![Kothar on Windows shows a two-line code fix, then asks before it goes online to push it](docs/images/agent.png)

**You can watch it work.** A live map next to the chat grows with every step: what Kothar understood, which files it opened, what the model holds in its memory, and where it waits for you.

![The live map next to the chat: a tree of finished steps, one step in yellow that waits for a yes, and dashed steps that are still to come](docs/images/live-map.png)

*This picture is not a preview. It is the app as it works today.*

**Memory you can read.** What Kothar remembers is kept in plain notes. Open them, edit them, delete them.

![The Memory page: short notes with Edit and Delete, and one new note waiting for a yes](docs/images/memory.png)

**A light app.** Our target is an installer under 120 MB, before models. No account. No usage tracking.

## The first models

| Model | Download | Good for |
| --- | --- | --- |
| Apple Intelligence | Built into supported Macs | Quick chats and small jobs |
| Spark-X2.6 4B | 3.5 GB | Agent work on smaller computers |
| Gemma 4 E4B | 5.2 GB | Chat and images |
| DeepSeek-R1-Distill-Qwen-7B | 4.7 GB | Reasoning, in chat only |
| Qwen3.5-9B | 5.7 GB | Agent work with 16 GB of memory |
| Gemma 4 12B | 7.0 GB | Agent work and images with 16 GB of memory |
| Qwen3-8B | 5.0 GB | A familiar all-rounder |
| Qwen3.8-27B | 16.6 GB | Bigger jobs with 32 GB of memory or more |

These are planned, and each one has to pass our tests before it ships.

## Honest about "local"

With a local model, your chats and files stay on your computer. If you bring an agent that uses a cloud service, that agent will send data to its provider. Kothar will label those threads clearly, so you always know which kind you are in.

## Where we are

- [x] A local model edited a real file through an agent, with every step approved first (early test, on Linux)
- [x] The same thing, safely contained, in a bare app on Mac and Windows
- [ ] Chat alpha: threads, several models, hardware check, memory
- [ ] Agent beta: approvals, undo, and the 1-tap skill gallery
- [ ] Version 1.0: bring your own agent, automatic updates, full guides

## Standing on good shoulders

A craftsman does not forge his own hammer every morning. Kothar builds on open work:

- [llama.cpp](https://github.com/ggml-org/llama.cpp) runs the models.
- [goose](https://github.com/aaif-goose/goose) is the agent in the box.
- [Agent Client Protocol](https://agentclientprotocol.com) lets you bring a different one.
- [Agent Skills](https://agentskills.io) is the open format for skills.
- [Tauri](https://tauri.app) keeps the app small.

## Pull up a stool

It is early, which is the best time to shape a workshop. Open an issue and tell us about the job you wish your computer could just do. If you write skills, test models or care about safe agents, there is a bench with your name on it.

Kothar is licensed under the [Apache License 2.0](LICENSE).

---

**Kothar. BYOA, on your own machine.**
