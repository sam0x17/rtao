# rtao 0.2.32

## Changes by decision

### Transaction receipts

The SDK now checks the block body against the selected block before
reading events for a transaction (D-765). If the height differs or
the node supplies a conflicting block hash, the SDK leaves the
transaction unresolved. This prevents a receipt from picking up
events for a transaction at the same index in a different block.

The check applies both to direct receipt lookups and to the lookup
after a scan. Journal recovery still distinguishes conflicting block
information from a temporarily unavailable receipt.

## Journal compatibility

This release reads operation journal schemas 1 through 4 and newer
schemas whose `readable_by` value is at most 4. It writes schema 3.
Explicit compaction can upgrade a finished record to schema 4. Weight
work, attempt material and scheduler checkpoints use format 1.

rtao 0.2.31 can reopen records written by 0.2.32, including compacted
records. An older reader that encounters an unsupported schema refuses
to open the journal and preserves its contents.
