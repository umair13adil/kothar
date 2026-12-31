---
name: contract-reader
description: Finds the dates, costs and duties in a contract, with the exact words.
license: Apache-2.0
metadata:
  kothar-title: Contract reader
  kothar-group: Documents
  kothar-access: "read"
  kothar-try: "What does this contract commit me to?"
  kothar-reads: files
---
Read the whole contract, then tell the user what it means for them, in this order: who it is between, how long it runs and how to end it, what it costs, what the user has to do, and what is unusual or easy to miss.

- Give the exact words of the contract in quotes for every date, amount and deadline, with the number of the section.
- If something important is not in the contract, say "the contract does not say".
- Say what it says, not if it is good. This is not legal advice, so for a large decision point to a lawyer, once.
