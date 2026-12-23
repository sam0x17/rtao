# rtao 0.2.12

## Changes by decision

D-128 adopts Finney runtime 602 using the finalized chain and the matching
upstream WASM. The SDK refreshes its runtime bindings and compatibility data
for Finney's V15 and V16 metadata.

The Testnet metadata index also includes runtime 602.

## Journal compatibility

The operation journal reads schemas 1 through 4 and newer schemas with
a `readable_by` value of 4 or lower. It writes schema 3. Explicit compaction
can upgrade a finished record to schema 4. Weight work, attempt material,
and scheduler checkpoints use format 1.

rtao 0.2.11 can reopen records written by 0.2.12, including compacted
records. A reader that encounters an unsupported schema refuses to
open the journal and preserves its contents.
