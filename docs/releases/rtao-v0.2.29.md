# rtao 0.2.29

## Changes by decision

### Multisig

A safe multisig now creates a safe pure proxy by default (D-762).
The SDK and CLI preserve the group's derivation mode in the reviewed
plan. An explicit choice on the pure proxy still takes precedence.
When dispatching on behalf of another account, the group default
does not follow the call to that account.

If you have an earlier approval, check the saved call before continuing.
For a call that used legacy derivation, select legacy explicitly if that
is still your intent. The approved bytes must match exactly. Existing
pure proxies keep their original derivation.

## Journal compatibility

This release reads operation journal schemas 1 through 4 and newer
schemas whose `readable_by` value is at most 4. It writes schema 3.
Explicit compaction can upgrade a finished record to schema 4. Weight
work, attempt material and scheduler checkpoints use format 1.

rtao 0.2.28 can reopen records written by 0.2.29, including compacted
records. It lacks the inherited derivation mode for pure proxies.
An older reader that encounters an unsupported schema refuses to open
the journal and preserves its contents.
