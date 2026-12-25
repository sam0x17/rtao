# rtao 0.2.16

## Changes by decision

D-716 fixes offline post-quantum signing requests that ignored the
requested nonce. For fixed keys, an explicit nonce must be at least
the finalized account nonce and below 4,294,967,295. The client
does not check the transaction pool for an explicit nonce. Check
for conflicts with pending transactions before signing. Automatic
selection uses the pool. For rotating keys, the client requires the
current finalized nonce and refuses a pending transaction.
Preparation leaves the local nonce cache unchanged.

D-713 requires a destination for immediate coldkey swaps through
both CLI routes. Both accept `--new-coldkey` and
`--new-coldkey-ss58`. Destination confirmation and the final
check against the composed call still apply.

D-714 and D-715 add regression tests for registration admission and
challenge validity under the v602 policy. They cover a worker that
finishes after another registration has consumed its block.

## Journal compatibility

There are no persisted journal format changes. The operation journal reads
schemas 1 through 4 and newer schemas with a `readable_by` value of 4 or
lower. It writes schema 3. Explicit compaction can upgrade a finished record
to schema 4. Weight work, attempt material, and scheduler checkpoints use
format 1.

rtao 0.2.15 can reopen records written by 0.2.16, including compacted
records. A reader that encounters an unsupported schema refuses to open the
journal and preserves its contents.
