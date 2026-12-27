# rtao 0.2.23

## Changes by decision

### Shield retries and fees

A retry after a dropped inner call can cost another carrier fee.
In 0.2.22, that retry could restart the submission clock. The client
now keeps the original deadlines across retries, including the wait
after a nonce conflict. If admission has closed when the finalized
history proves the inner call expired, the client returns the paid
carrier's receipt without submitting again (D-748).

### Shield receipts

A finalized scan that proves the inner call expired now reports
`ShieldInnerExpired` with the `Expired` error code. The CLI explains
the deadline without suggesting that the chain rejected the call.
An unresolved submission still reports an unknown outcome (D-749).

### CLI output

`stake list` puts the subnet unit in its own column. Amounts stay
aligned when symbols have different widths. Tables and receipt labels
use terminal cell widths, and compact account and subnet names
stay on one line (D-750).

## Journal compatibility

There are no persisted journal format changes. The operation journal reads
schemas 1 through 4 and newer schemas with a `readable_by` value of 4 or
lower. It writes schema 3. Explicit compaction can upgrade a finished record
to schema 4. Weight work, attempt material, and scheduler checkpoints use
format 1.

rtao 0.2.22 can reopen records written by 0.2.23, including compacted
records. A reader that encounters an unsupported schema refuses to open the
journal and preserves its contents.
