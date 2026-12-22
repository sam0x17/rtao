# rtao 0.2.11

## Changes by decision

D-693 makes Shield carrier fee quotes reject unsupported eras and return a protocol
error when the account nonce cannot represent the next nonce. The asynchronous
Rust client and blocking facade apply the same bounds as submission.

## Journal compatibility

The operation journal reads schemas 1 through 4 and newer schemas with
a `readable_by` value of 4 or lower. It writes schema 3. Explicit
compaction can upgrade a finished record to schema 4. Weight work,
attempt material and scheduler checkpoints use format 1.

rtao 0.2.10 can reopen records written by 0.2.11, including compacted
records. A reader that encounters an unsupported schema refuses to
open the journal and preserves its contents.
