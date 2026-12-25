# rtao 0.2.15

## Changes by decision

D-710 fixes the price limit encoded for protected staking calls. For
example, a 7% tolerance on a price of 2,000,000,000 rao now sets the
minimum to 1,860,000,000 rao. Previous versions could round it down by
one rao. Cross-subnet trades first round the price ratio down to an
integer. Explicit limits and limits approved for replay keep their
original values.

D-704 and D-705 use the connected chain to identify the protected
account for stake discovery and root positions. Selecting a position
does not authorize a controller to submit a transaction.

D-706 preserves chain errors from lending quotes during preflight.
Missing transaction arguments appear in declaration order.

D-707 lets both coldkey swap commands use the root
`--confirm-destination` option. A value supplied on the subcommand
takes precedence. The destination must still match before signing.

D-708 and D-709 add Shield fee previews for a specific public signing
identity and for a proxied carrier. A sponsor preview checks consent,
proxy grants and available funds at one block. Submission continues to
use a direct carrier.

D-711 accepts an empty list of account registration guards on a batch
item. A guarded payment or first-time registration still requires a
direct transfer.

D-712 requires explicit units when required transaction amounts use
different currencies. Wallet inspection and overview display stake
digits separately from subnet symbols. JSON amounts stay unchanged.

D-173 and D-174 apply to message verification. An unsupported
post-quantum scheme now reports that limitation before decoding the
signature.

## Journal compatibility

There are no persisted journal format changes. The operation journal reads
schemas 1 through 4 and newer schemas with a `readable_by` value of 4 or
lower. It writes schema 3. Explicit compaction can upgrade a finished record
to schema 4. Weight work, attempt material, and scheduler checkpoints use
format 1.

rtao 0.2.14 can reopen records written by 0.2.15, including compacted
records. A reader that encounters an unsupported schema refuses to open the
journal and preserves its contents.
