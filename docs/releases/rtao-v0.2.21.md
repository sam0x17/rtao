# rtao 0.2.21

## Changes by decision

### Multisig approvals

Before you approve or execute a pending call, rtao checks its hash and
opening block and index against finalized state. A suggested follow-up
must match the complete group and its threshold. When several wallets
represent a member, automatic selection prefers a wallet with a coldkey
file. You can still choose one explicitly (D-731, D-733, D-734).

Resolve EVM addresses online when adding a multisig. Offline, an
unresolved member keeps the group address unavailable. An approval
alone no longer counts as evidence of cancellation (D-736).

An opening or execution still inherits the inner call’s mandatory
MEV shielding. A later approval sends only the hash and keeps the
spend and subnet limits. Named multisig and crowdloan calls report
missing inner arguments during construction (D-741).

### Delayed proxy calls

rtao verifies the saved call against its on-chain commitment before
offering a replay command. One member can pay for execution after the
delay. Cancellation still requires controller authorization. When you
select a wallet without a call or index, rtao checks saved announcements
in index order and skips calls that are still delayed, unverified or
possibly repeated (D-732, D-735, D-737).

Queue inspection estimates the controller’s funding needs without
unlocking a wallet. It shows verified pending transfers separately from
spendable funds. If a quote is unavailable, you can still inspect the
queue (D-739, D-740).

### Subnet balances

Right-to-left currency symbols stay with their amounts in terminal
tables. JSON values are unchanged (D-738).

## Journal compatibility

There are no persisted journal format changes. The operation journal reads
schemas 1 through 4 and newer schemas with a `readable_by` value of 4 or
lower. It writes schema 3. Explicit compaction can upgrade a finished record
to schema 4. Weight work, attempt material, and scheduler checkpoints use
format 1.

rtao 0.2.20 can reopen records written by 0.2.21, including compacted
records. A reader that encounters an unsupported schema refuses to open the
journal and preserves its contents.
