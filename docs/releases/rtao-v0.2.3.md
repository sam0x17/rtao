# rtao 0.2.3

This patch records validated Finney spec 600 compatibility in the release.
It carries the SDK and dependency pins from rtao 0.2.2.

## Changes by decision

- D-349 records the exact release version's attested compatibility reports.
  The CLI recognizes Finney spec 600 when the live runtime identity matches
  the release evidence.

## Journal compatibility

The operation journal reads schemas 1 through 4 and newer schemas that
advertise `readable_by` of 4 or lower. It writes schema 3 until explicit
compaction of a finished operation raises that journal to schema 4. Weight
work, attempt material and scheduler checkpoints retain format 1.

Version 0.2.2 can reopen journals written by 0.2.3. An unsupported
`readable_by` value produces a version error and preserves the file.
Reconcile unresolved transactions against finalized chain evidence after
rollback before resubmitting.

## Release artifacts

Install the CLI with `cargo install --locked rtao --version 0.2.3`.
