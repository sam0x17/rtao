# rtao 0.2.31

## Changes by decision

### Transaction recovery

Receipt scans now check the block header against the height being
scanned (D-764). Previously, a node could return a complete block
body from a different height and the scan could incorrectly conclude
that a transaction was absent.

If the header is missing or inconsistent, the SDK leaves the attempt
unresolved. A shielded call cannot be sealed again on that evidence.
The public hash-only lookup is unchanged.

## Journal compatibility

This release reads operation journal schemas 1 through 4 and newer
schemas whose `readable_by` value is at most 4. It writes schema 3.
Explicit compaction can upgrade a finished record to schema 4. Weight
work, attempt material and scheduler checkpoints use format 1.

rtao 0.2.30 can reopen records written by 0.2.31, including compacted
records. An older reader that encounters an unsupported schema refuses
to open the journal and preserves its contents.
