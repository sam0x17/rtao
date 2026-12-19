# rtao 0.2.1

This patch reduces peak memory use when loading and updating large native
operation journals. It retains the Finney runtime 600 metadata and the
dependency pins from rtao 0.2.0.

## Changes by decision

- D-342 checks raw field preservation one operation at a time. Native updates
  release the prior journal image before atomic compare-and-swap publication.
  A representative 640-operation replay completed under a 672 MiB memory cap
  after the prior implementation exhausted that cap.

## Journal compatibility

The operation journal reads schemas 1 through 4 and newer schemas that
advertise `readable_by` of 4 or lower. It writes schema 3 until explicit
compaction of a finished operation raises that journal to schema 4. Weight
work, attempt material and scheduler checkpoints retain format 1.

Version 0.2.0 can reopen journals written by 0.2.1. An unsupported
`readable_by` value produces a version error and preserves the file.
Reconcile unresolved transactions against finalized chain evidence after
rollback before resubmitting.

## Release artifacts

Install the CLI with `cargo install --locked rtao --version 0.2.1`.
