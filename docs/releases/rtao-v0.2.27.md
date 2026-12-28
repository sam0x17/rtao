# rtao 0.2.27

## Changes by decision

### Saved proxy announcements

When executing a saved proxy announcement, rtao rebuilds the declared
operation for the protected account. It uses approved inputs such as the
original staking price limit and checks the recipient guards. The rebuilt
call must match the announced bytes exactly. The check also preserves
account-mode and deposit information for review (D-760).

Bulk execution checks every ready item before opening the first signer.
If the saved operation and the announced call disagree, review the
original announcement. The mismatch leaves the pending record intact.

## Journal compatibility

This release reads operation journal schemas 1 through 4 and newer
schemas whose `readable_by` value is at most 4. It writes schema 3.
Explicit compaction can upgrade a finished record to schema 4. Weight
work, attempt material and scheduler checkpoints use format 1.

rtao 0.2.26 can reopen records written by 0.2.27, including compacted
records. It lacks the new checks on saved announcements. An older
reader that encounters an unsupported schema refuses to open the
journal and preserves its contents.
