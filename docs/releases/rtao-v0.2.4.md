# rtao 0.2.4

Transaction receipts that report an unknown outcome now point to finalized
chain evidence before another submission.

## Changes by decision

- D-350 reports uncertainty for shielded and unshielded transactions. The CLI
  supplies the native recovery hash, and the JSON receipt gives recovery
  guidance in its existing remediation field.
- D-351 checks Git history and both Rust targets before the macOS release build.

## Journal compatibility

The operation journal reads schemas 1 through 4 and newer schemas that declare
`readable_by` of 4 or lower. It writes schema 3 until explicit compaction of a
finished operation raises that journal to schema 4. Weight work, attempt
material, and scheduler checkpoints use format 1.

Version 0.2.3 can reopen journals written by 0.2.4. An unsupported `readable_by`
value produces a version error and preserves the file.
