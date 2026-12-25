# rtao 0.2.14

## Changes by decision

D-701 binds a hashed HTTP signer to its prepared account, authority type,
descriptor and finalized generation. A change of identity requires fresh
preparation even when both keys have the same generation. Cloned clients
share the binding.

D-702 corrects multisig affordability checks. An approving member needs
funds for applicable fees and deposits. The composite account pays for
the wrapped call. Policy limits still cover the full spend in a batch.

D-699 checks whether a signed transaction will fit inside a Shield carrier
before asking the signer to sign it.

D-703 adds `root redeem`. Specify beta shares with `--shares` or redeem
all shares with `--all`. The default slippage limit is 1% below the TAO
quote. A value of 100 for `--max-slippage` disables the payout floor.

D-700 shows whether close-short tolerance came from the default or an
explicit option and gives lending recovery guidance for the selected
subnet.

## Journal compatibility

There are no persisted journal format changes. The operation journal reads
schemas 1 through 4 and newer schemas with a `readable_by` value of 4 or
lower. It writes schema 3. Explicit compaction can upgrade a finished record
to schema 4. Weight work, attempt material, and scheduler checkpoints use
format 1.

rtao 0.2.13 can reopen records written by 0.2.14, including compacted
records. A reader that encounters an unsupported schema refuses to open the
journal and preserves its contents.
