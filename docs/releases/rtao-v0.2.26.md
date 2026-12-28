# rtao 0.2.26

## Changes by decision

### Staking

Wallets with a subnet allowlist reject basket deposits. The validator
can allocate a deposit across subnets when it executes the call. This
check covers exact and full deposits, including calls inside a batch,
proxy, multisig or crowdloan callback. Wallets without a subnet
allowlist keep their existing behavior (D-759).

A move followed by a swap requires at least two rao. If the amount is
too small, validation now leaves the approved move available for the
next attempt in the same multisig rebuild (D-758).

## Journal compatibility

This release reads operation journal schemas 1 through 4 and newer
schemas whose `readable_by` value is at most 4. It writes schema 3.
Explicit compaction can upgrade a finished record to schema 4. Weight
work, attempt material and scheduler checkpoints use format 1.

rtao 0.2.25 can reopen records written by 0.2.26, including compacted
records. An older reader that encounters an unsupported schema refuses
to open the journal and preserves its contents.
