# rtao 0.2.18

## Changes by decision

D-721 fixes a race during MEV Shield signing. A slow signer could
return a valid signature after the announced key had rotated out of
its usable window. On Finney 602 the client checks the key window
before requesting the inner signature and again before encryption.
After carrier signing, it checks the key and expiry on the submission
endpoint. It accepts a one-block move into the pending slot and
refuses to broadcast if the slot has closed or the key has changed.
This check cannot guarantee inclusion. Reconcile an unresolved
submission before signing another transaction.

D-720 adds `rtao_client::compose::shield_carrier` to compose the
encrypted carrier directly or wrap it in one proxy call. The proxy
applies only to the carrier. The inner call still needs its own
authorization. The helper returns call bytes without signing or
submitting a transaction.

D-722 reduces stack use during Shield submission. A validator that
resumed a queued weight update could exhaust its thread stack while
reading the operation journal in a debug build. The client keeps the
submission future on the heap under the same deadline.

## Journal compatibility

There are no persisted journal format changes. The operation journal reads
schemas 1 through 4 and newer schemas with a `readable_by` value of 4 or
lower. It writes schema 3. Explicit compaction can upgrade a finished record
to schema 4. Weight work, attempt material, and scheduler checkpoints use
format 1.

rtao 0.2.17 can reopen records written by 0.2.18, including compacted
records. A reader that encounters an unsupported schema refuses to open the
journal and preserves its contents.
