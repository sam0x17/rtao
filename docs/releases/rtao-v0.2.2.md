# rtao 0.2.2

This patch adds an independent destination confirmation to immediate coldkey
swaps and lets multisig groups include EVM signatories. It carries the
Finney runtime 600 metadata and dependency pins from rtao 0.2.1.

## Changes by decision

- D-341 requires an independently supplied destination for immediate coldkey
  swaps through either CLI entry point. Interactive users retype it.
  Noninteractive users supply `--confirm-destination`. Dry runs remain
  available without confirmation.
- D-343 resolves EVM signatories at a single finalized block and saves their
  native account IDs. A failed resolution or threshold check preserves the
  previous book entry.
- D-344 limits subnet name decoration to references with up to ten decimal
  digits and retains support for Unicode decimal digits.

## Journal compatibility

The operation journal reads schemas 1 through 4 and newer schemas that
advertise `readable_by` of 4 or lower. It writes schema 3 until explicit
compaction of a finished operation raises that journal to schema 4. Weight
work, attempt material and scheduler checkpoints retain format 1.

Version 0.2.1 can reopen journals written by 0.2.2. An unsupported
`readable_by` value produces a version error and preserves the file.
Reconcile unresolved transactions against finalized chain evidence after
rollback before resubmitting.

## Release artifacts

Install the CLI with `cargo install --locked rtao --version 0.2.2`.
