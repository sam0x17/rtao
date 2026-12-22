# rtao 0.2.9

This patch provides a fee quote for proxy-wrapped Shield carriers and
adds Finney and Testnet runtime 601 metadata.

## Changes by decision

- D-686 adds `estimate_proxied_shielded_carrier_fee` to the async and
  blocking clients. The quote sizes the ciphertext from the composed
  inner call and prices the proxy wrapper with the delegate's
  signing envelope and nonce.
- D-687 records Testnet runtime 601. The indexed metadata comes from
  finalized Testnet blocks, and the runtime code matches the upstream
  v601 WASM.
- Finney spec 601 was first finalized at block 9,773,892. The indexed
  V15 and V16 metadata match the live chain and the runtime code
  matches the upstream v601 release.

## Journal compatibility

The operation journal reads schemas 1 through 4 and newer schemas with
a `readable_by` value of 4 or lower. It writes schema 3. Explicit
compaction can upgrade a finished record to schema 4. Weight work,
attempt material and scheduler checkpoints use format 1.

rtao 0.2.8 can reopen records written by 0.2.9, including compacted
records. A reader that encounters an unsupported schema refuses to
open the journal and preserves its contents.
