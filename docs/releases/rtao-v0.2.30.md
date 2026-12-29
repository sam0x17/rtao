# rtao 0.2.30

## Changes by decision

### Block lookups

Numbered snapshots and block information now check that the returned
header belongs to the requested height (D-763). Previously a provider
could return a different block with an internally consistent header and
body, and a later lookup could reuse that incorrect mapping.

The SDK and CLI now report a protocol error for a mismatched height.
The client discards the conflicting cache entry so a subsequent lookup
can recover. An absent block still returns no block information.

## Journal compatibility

This release reads operation journal schemas 1 through 4 and newer
schemas whose `readable_by` value is at most 4. It writes schema 3.
Explicit compaction can upgrade a finished record to schema 4. Weight
work, attempt material and scheduler checkpoints use format 1.

rtao 0.2.29 can reopen records written by 0.2.30, including compacted
records. An older reader that encounters an unsupported schema refuses
to open the journal and preserves its contents.
