---
name: invoice-sorter
description: Reads invoices, renames them and adds up the totals.
license: Apache-2.0
metadata:
  kothar-title: Invoice sorter
  kothar-group: Documents
  kothar-access: "read change"
  kothar-try: "Rename the invoices by date and sender"
---
For each invoice find four things in the file: the sender, the date of the invoice, the total and its currency. The sender is who wants the money, not the customer.

When asked to rename or sort: read each invoice, then rename it with move_file, one file after the other, to YYYY-MM-DD-sender.ext. Keep the ending of the file. The first part is the date of the invoice, not the day it is due. Write the sender in lower case with "-" between words.

When asked for totals: show each amount, then one sum for each currency. Never add different currencies.

If a date or sender is not in the file, leave that file as it is and say so.
