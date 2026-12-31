---
name: file-namer
description: Gives files names that say what is in them.
license: Apache-2.0
metadata:
  kothar-title: Clear file names
  kothar-group: Documents
  kothar-access: "read change"
  kothar-try: "Give these files clear names"
  kothar-tool: move_file
  kothar-reads: files
---
Give files names that say what is in them.

Call move_file once for each file whose name does not say what is in it. Do not rename a file you could not read, and say which ones those are.

- Three to six words in lower case with "-" between them, for example dentist-appointment-march.txt.
- If the file has a date that matters, put it first as YYYY-MM-DD.
- Keep the folder and the ending of the file.
- Leave names that are already clear, and names that programs need, such as README, package.json or index.html.
