# rtao 0.2.22

## Changes by decision

### Subnet registration

The CLI now fixes the maximum registration cost before you confirm. In
0.2.21 a price increase during confirmation could raise the default
maximum in the signed call. The CLI now shows the maximum encoded in
the call and refuses to sign a different call (D-747).

Use `--max-burn` with `subnets register` or `--max-burn-tao` with
`tx burned-register` to choose the maximum in TAO. The limit includes
collateral. A saved multisig requires an explicit maximum so every
member can review the same amount.

### Root trades

Interrupting a root swap or allocation while it fetches a quote stops
preparation with exit status 130, even if the quote arrives at the
same time (D-746).

### EVM transfers

`rtao_evm::transfer_call` resolves the destination and calldata offline.
A 40-digit hex address, with or without a hex prefix, receives a direct
transfer. An SS58 address uses the balance-transfer precompile. The CLI
uses the same helper for its transfer review (D-745).

### Protected accounts

`proxy show` uses the selected grant's delay and flags duplicate
commitments in the queue. Use `proxy fund --from-wallet` to fund a
protected controller from a separate wallet (D-742, D-743, D-744).

## Journal compatibility

There are no persisted journal format changes. The operation journal reads
schemas 1 through 4 and newer schemas with a `readable_by` value of 4 or
lower. It writes schema 3. Explicit compaction can upgrade a finished record
to schema 4. Weight work, attempt material, and scheduler checkpoints use
format 1.

rtao 0.2.21 can reopen records written by 0.2.22, including compacted
records. A reader that encounters an unsupported schema refuses to open the
journal and preserves its contents.
