# rtao 0.2.10

This patch fixes Polkadot Vault approval of Shield transactions and
brings coldkey lock listings in line with Finney spec 601.

## Changes by decision

- D-691 sends the current Shield scan stage to the Vault page and
  verifies each scanned signature against the exact prepared payload.
  The page clears the first QR before showing the second and ignores
  repeated scans of the first signature.
- D-692 returns one coldkey lock target per subnet on runtimes that
  support buy-long collateral. An ordinary lock takes precedence when
  both are present.

## Journal compatibility

The operation journal reads schemas 1 through 4 and newer schemas with
a `readable_by` value of 4 or lower. It writes schema 3. Explicit
compaction can upgrade a finished record to schema 4. Weight work,
attempt material and scheduler checkpoints use format 1.

rtao 0.2.9 can reopen records written by 0.2.10, including compacted
records. A reader that encounters an unsupported schema refuses to
open the journal and preserves its contents.
