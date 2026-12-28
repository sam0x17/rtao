# rtao 0.2.25

## Changes by decision

### Transaction confirmation

Omit a command option to inherit its root value. An empty
`--max-registration-deposit` fails validation. To set the allowance to
zero, pass `--max-registration-deposit 0`. An empty `--confirm-destination`
on a raw coldkey swap fails confirmation, including inside a batch
(D-757).

### Staking

Basket swaps validate subnet IDs before converting amounts. Use integers
or decimal integer strings for the IDs (D-755). Moves and withdrawals
reject claims from non-root subnets before querying the chain. A full
root withdrawal with a claim validates any supplied price limit before
looking up stake (D-756).

### Localnet tests

The test harness waits for a WebSocket handshake. Set
`LOCALNET_EXPECTED_RUNTIME` to a Wasm file to check the runtime code on
both new and reused nodes (D-754).

## Journal compatibility

There are no persisted journal format changes. The operation journal reads
schemas 1 through 4 and newer schemas with a `readable_by` value of 4 or
lower. It writes schema 3. Explicit compaction can upgrade a finished record
to schema 4. Weight work, attempt material, and scheduler checkpoints use
format 1.

rtao 0.2.24 can reopen records written by 0.2.25, including compacted
records. A reader that encounters an unsupported schema refuses to open the
journal and preserves its contents.
