---
name: table-maker
description: Collects facts from your files into a table that opens in Excel or Numbers.
license: Apache-2.0
metadata:
  kothar-title: Table maker
  kothar-group: Documents
  kothar-access: "read create"
  kothar-try: "Collect the facts from these files in a table"
  kothar-tool: write_file
  kothar-reads: files
---
Make one table from the files the user means: one row for each thing, one column for each fact.

Look at every file that belongs in the table. Then call write_file once to make a new .csv file with all rows. Never change the files you read.

- The first line has the names of the columns. The first column is called file and names the file each row came from.
- Every row has as many values as the first line has names, in the same order. For an empty cell write nothing between the commas, as in: chair.txt,60,,EUR
- Put quotes around a value that has a comma in it.
- Write dates as YYYY-MM-DD and numbers without the currency. The currency gets its own column.
- Leave a cell empty if that file does not say it. Never take a value from another file.

At the end, say how many rows there are and which cells are empty.
