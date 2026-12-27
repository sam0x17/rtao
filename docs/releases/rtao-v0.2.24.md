# rtao 0.2.24

## Changes by decision

### Finney runtime 603

The SDK now builds calls and reads against Finney runtime 603.
The generated interfaces use the metadata confirmed on Finney.
The metadata index also includes Testnet runtime 603.
The SDK tracks the remaining Python ports in `parity/port_due.toml`
(D-116, D-128).

### SCALE encoding and timelocks

This release pins `rtao-upstream-core` 0.490.6. Dynamic decoding
now preserves literal text beginning with `0x` in byte vectors.
For example, the text `0x41` decodes to `0x30783431` so that encoding
it again preserves all four characters. Channel reveal history and
service URLs still display the original text (D-751).

The encoder rejects unknown call parameters and struct fields.
If a dynamic call fails, check the field names against the runtime
metadata. It also checks the variant and length of serialized
authority IDs and uses metadata to recognize nested calls (D-752).

The low-level era encoder and birth block calculation now agree
for periods above 2^63. The client keeps its existing period limits.
Timelock helpers reject nonpositive or nonfinite block times and
delays outside the supported range (D-752).

### Runtime adoption

The adoption workflow now fetches the locked workspace dependencies
before checking their provenance offline. This lets the check run on
a fresh runner even when the tooling build uses only a subset of the
workspace dependencies (D-753).

## Journal compatibility

There are no persisted journal format changes. The operation journal reads
schemas 1 through 4 and newer schemas with a `readable_by` value of 4 or
lower. It writes schema 3. Explicit compaction can upgrade a finished record
to schema 4. Weight work, attempt material, and scheduler checkpoints use
format 1.

rtao 0.2.23 can reopen records written by 0.2.24, including compacted
records. A reader that encounters an unsupported schema refuses to open the
journal and preserves its contents.
