# rtao 0.2.28

## Changes by decision

### Proxy announcements

The CLI now uses the announced operation's default MEV shielding
when executing a proxy announcement. For example, a staking call
that uses shielding by default keeps that setting whether the CLI
loads saved call bytes or rebuilds the call. This also applies to
operations inside batches and multisig calls (D-761).

You can still choose whether to shield an operation that allows a
choice. Mandatory shielding and checks on the exact announced call
are unchanged.

## Journal compatibility

This release reads operation journal schemas 1 through 4 and newer
schemas whose `readable_by` value is at most 4. It writes schema 3.
Explicit compaction can upgrade a finished record to schema 4. Weight
work, attempt material and scheduler checkpoints use format 1.

rtao 0.2.27 can reopen records written by 0.2.28, including compacted
records. Its CLI lacks the new shielding default for announcements.
An older reader that encounters an unsupported schema refuses to open
the journal and preserves its contents.
