# rtao 0.2.19

## Changes by decision

D-726 fixes a case where the CLI could turn off the default MEV Shield
for a transaction that still needed free TAO. For example, a batch of
stake exits needs TAO to pay for the batch even when each exit could
pay its own fee in alpha.

If free TAO cannot cover the Shield fee, the CLI checks both the
requested operation and the outer call against the current runtime.
An eligible direct call can still fall back to paying in alpha. For
a batch or proxy, the CLI asks you to fund the signing account and
stops before confirmation or signing. A dry run shows the funding
warning. The same checks apply to local and external signers.
Explicit Shield choices are unchanged.

## Journal compatibility

There are no persisted journal format changes. The operation journal reads
schemas 1 through 4 and newer schemas with a `readable_by` value of 4 or
lower. It writes schema 3. Explicit compaction can upgrade a finished record
to schema 4. Weight work, attempt material, and scheduler checkpoints use
format 1.

rtao 0.2.18 can reopen records written by 0.2.19, including compacted
records. A reader that encounters an unsupported schema refuses to open the
journal and preserves its contents.
