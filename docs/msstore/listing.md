# Microsoft Store: what to enter in Partner Center

Store ID 9N47SXN9B02M. Checked against Store Policies 7.20, in force since 22 October 2026. Nothing here was submitted.

Build the package with `python scripts/build_msix.py` and upload the `.msix` file. It has no signature, because the Store signs it.

## Pricing and availability

- Price: free, no trial.
- Markets: all, except mainland China. This is the choice made for the App Store, so confirm it here.
- Discoverability: public.

## Properties

- Category: Productivity.
- Personal information: the app opens files that the user picks, so give the privacy policy: https://www.seednseeds.com/kothar/privacy/
- Website: https://www.seednseeds.com/kothar/
- Support: https://github.com/umair13adil/kothar-local-ai-agent/issues
- Generative AI: yes, the product makes live content with AI. Policy 11.16 asks to say so here and in the description.
- System requirements, minimum: Windows 11, 64-bit Intel or AMD processor, 8 GB of memory, 10 GB of free disk space.
- System requirements, recommended: 16 GB of memory, a graphics card with Vulkan.

## Age rating

Answer the questionnaire as it is asked. The facts: a chat with an AI that runs on the computer, no talk between users, no sharing of location, no purchases, no ads, no gambling, no content from us that is violent or sexual. What the AI writes is not filtered by us. Policy 11.1 and 11.11 ask for a rating that fits, so say that the app has AI-written content where the form asks.

## Store listing, English (United States)

**Name:** Kothar - Local AI Agent

**Short description** (under 270 characters)

> A private AI agent for your own files. It reads, writes and sorts them with an AI model that runs on your computer. No account, no tracking, no ads.

**Description**

> Kothar is an AI agent that works with your files on your own computer. It uses generative AI: the model runs on your PC, and its answers are written live. They can be wrong, so check what matters.
>
> ASK YOUR FILES ANYTHING
> Drop in PDFs, Word and Excel files, a zip, logs or a whole folder. Kothar reads them where they are.
>
> GET THE FINISHED FILE
> Ask for a PDF, a Word document or a spreadsheet, and it is in your folder.
>
> YOU SET HOW FAR IT GOES
> Read only answers. Plan says what it would do. Write shows you each change and asks first. Auto makes the file changes you asked for by itself. You can undo changes to files in every mode.
>
> SKILLS IN ONE TAP
> Sort invoices, name files, compare documents, read a contract, make a table from notes. Each skill shows what it may touch. You can write your own.
>
> FOR CODE TOO
> Kothar can fix code and run your project's tests. It asks before each command, and commands run in a closed-off space without internet. Installing packages with pip or npm is the one exception, and you allow each install. This part needs Windows 11 24H2 or later, and Python or Node if your project uses them.
>
> IT DOES NOT TAKE ORDERS FROM FILES
> A document can hide a line that tries to give the AI orders. Kothar looks for such lines, shows them to you and then asks before each change. No filter finds them all, so read a change before you allow it.
>
> WORKS WITHOUT INTERNET
> Once a model is on your computer, chats and files stay there. Kothar has no server and no account.
>
> BEFORE YOU START
> You need to download an AI model in the app first, 3.5 to 17 GB from Hugging Face. Kothar looks at your computer and suggests one. The smallest needs about 5 GB of free memory while it works. Without a strong graphics card, answers can take minutes. Kothar does not read pictures yet.
>
> Kothar is free and open source, under the Apache License 2.0. To report a harmful answer, open Context in a chat and choose "Report a harmful answer".

**Product features**

- The AI runs on your own computer
- Reads PDF, Word, Excel, PowerPoint, zip files and logs
- Makes PDF, Word and Excel files
- Four modes: Read, Plan, Write and Auto
- Shows each change before it happens in Write mode
- Undo for changed files
- 13 skills to add in one tap, and your own
- Side chats to follow a thought
- A live map of every step
- Commands in a closed-off space, each one only after your yes
- No account, no tracking, no ads
- Free and open source

**Pictures** (in `docs/msstore/pictures`, 3840 x 2160, taken from the packaged app on Windows 11)

| File | Caption |
| --- | --- |
| 1-your-files-your-ai.png | Kothar works on your own files with an AI that runs on your computer. |
| 2-ask-your-files.png | Ask about a folder and get the answer from your files. |
| 3-you-say-yes.png | In Write mode you see each change before it happens. Auto asks less. |
| 4-get-the-finished-file.png | Ask for a PDF, a Word document or a spreadsheet, and it is in your folder. |
| 5-new-skill-one-tap.png | Add a skill with one tap, or write your own. |
| 6-watch-every-step.png | The live map shows each step while it happens. |
| 7-pick-your-ai.png | Kothar shows which AI models fit your PC. |
| 8-run-your-tests.png | Each command waits for your yes and runs without internet. |

Store logo, 1:1 app tile icon: `tile-300x300.png`.

**Search terms** (at most 7, no prices and no names of other products)

local AI, private AI, AI agent, offline AI, file assistant, document chat, AI for files

**Copyright:** 2027 Umair Adil

**License terms:** Apache License 2.0, https://github.com/umair13adil/kothar-local-ai-agent/blob/main/LICENSE

**What's new:** leave empty for the first version.

## Submission options

**Why the app needs `runFullTrust`**

> Kothar is a desktop (Win32) app built with Rust and WebView2. It needs full trust to start the AI engine that comes inside the package (llama.cpp) and the agent (goose) as local programs, and to read and change files in the folder that the user picks. It installs no driver or service, and asks for no administrator rights.

**Notes for certification**

> No account is needed.
>
> 1. Start Kothar. It suggests an AI model for this computer. Choose "See all models" and get Spark-X2.6 4B (3.5 GB), the smallest. The download is from huggingface.co.
> 2. Choose "Just chat" and ask anything.
> 3. Choose "Open a project folder", pick a folder with a text file, and ask for a change to it. Kothar shows the change and asks. Press Allow. "Undo" puts the file back.
>
> The model runs on the computer. Without a graphics card an answer can take a minute or more.
>
> Live generative AI: yes. To report an answer: open Context in a chat, then "Report a harmful answer".
>
> Commands and packages: the agent can run a command in the user's folder, such as the tests of a project. The user approves each one. It runs in the Windows process container, without network. Only "pip install" and "npm install" get a connection, after a separate yes for each, and they install into the user's project, not into Kothar. Skills are plain text. Kothar does not download code to change what it does itself.
>
> Uninstalling removes the app with its models, chats and settings. Files in the user's own folders stay.
