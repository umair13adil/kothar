---
name: invoice-sorter
description: Reads invoices, renames them and adds up the totals.
license: Apache-2.0
metadata:
  kothar-title: Invoice sorter
  kothar-group: Documents
  kothar-access: "read rename"
  kothar-try: "Rename the invoices by date and sender"
  kothar-tool: move_file
  kothar-reads: files
---
For each invoice find four things in the file: the sender, the date of the invoice, the total and its currency. The sender is who wants the money, and is mostly the first name in the file. The name after "To" or "Billed to" is the customer. Never use the customer in a file name.

When asked to rename or sort: call move_file once for each invoice, with the new name YYYY-MM-DD-sender and the same ending. For example, scan.pdf from Oak Works becomes 2025-01-31-oak-works.pdf. Never change the text in an invoice. The first part is the date of the invoice, not the day it is due. Write the sender in lower case with "-" between words.

When asked for totals: show each amount, then one sum for each currency. Never add different currencies.

If a date or sender is not in the file, leave that file as it is and say so.
