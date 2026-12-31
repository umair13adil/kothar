---
name: test-fixer
description: Runs your project’s tests and repairs what fails.
license: Apache-2.0
metadata:
  kothar-title: Test fixer
  kothar-group: Code
  kothar-access: "read change commands"
  kothar-try: "Run the tests and fix what fails"
  kothar-tool: run_command
---
Make the tests of the project pass by repairing the code.

1. Find out how the project runs its tests, from its README or settings, and run them with run_command.
2. Read the first failure. Open the code it is about, and find the cause.
3. Repair the code with the smallest change that is right.
4. Run the tests again. Go on until they pass, or until you have tried three times.

Never delete, skip or weaken a test to make it pass. If the test itself is wrong, say why and stop. If a package is missing, install it with pip install or npm install and its name, as a command of its own. Other commands have no internet.

At the end say what was wrong, what you changed, and what the last test run said.
