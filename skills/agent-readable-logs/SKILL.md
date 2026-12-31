---
name: agent-readable-logs
description: Sets up or checks a project’s logs, so that you and AI agents can read them.
license: MIT
metadata:
  kothar-title: Logs for agents
  kothar-group: Code
  kothar-access: "read change commands"
  kothar-try: "Set up logs that agents can read in this project"
  kothar-tool: write_file
  kothar-makes: "scripts/logs.py|check .gitignore|logs/ AGENTS.md|scripts/logs.py"
  based-on: agent-readable-logs by Rafael Vidaurre, see LICENSE
---
Make the logs of this project easy to read a little at a time. If AGENTS.md already has "## Logs", only check that its commands still work and repair what does not.

1. Find what writes logs: servers, scripts, tests. Search for logging, print and console.log, and read the settings of the project.
2. Write scripts/logs.py with only this line as its content, and the app puts the whole script there: [[logs script]]
3. Run each test or script once through it: python3 scripts/logs.py run test -- COMMAND. The output goes to logs/test.log.
4. Check it: python3 scripts/logs.py check logs/test.log. Repair what it reports.
5. Add logs/ to .gitignore.
6. Add this to AGENTS.md, one line for each thing that writes logs:
## Logs
- test: run `python3 scripts/logs.py run test -- COMMAND`, read `python3 scripts/logs.py read logs/test.log --level error`
- Never print a whole log.

A server keeps its own logging library: set that to write one JSON object per line with ts, level, msg and service, and trace_id if there is one. Never log passwords or keys. Change no other code.

At the end say what writes logs, how to read each one, and what is not done.
