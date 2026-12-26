# rtao 0.2.17

## Changes by decision

D-719 fixes the raw executor path for burned neuron registration on
Finney 602. Use `SubtensorModule.register_limit` and set the maximum
price in RAO. The executor checks nested calls, rejects uncapped
registration and requires MEV Shield. When the Shield key is unavailable,
the executor refuses submission. An explicit public route also fails.
Use `pow_register` for proof-of-work registration.

D-718 adds `prepare_pq_call_at` to the async and blocking clients.
To prepare a fixed-key carrier and inner call together, pass the same
finalized start and mortal period with consecutive explicit nonces.
An optional hash must identify the encoded era's birth block. For
periods above 4,096 blocks, that block can precede the requested
start. The client rechecks the anchor and expiry before submission.
The original `prepare_pq_call` still selects the current finalized height.

D-717 adds regression tests for the amount flags on all 127 transaction
commands. They check exact RAO amounts above the safe integer range
for double-precision numbers.

## Journal compatibility

There are no persisted journal format changes. The operation journal reads
schemas 1 through 4 and newer schemas with a `readable_by` value of 4 or
lower. It writes schema 3. Explicit compaction can upgrade a finished record
to schema 4. Weight work, attempt material, and scheduler checkpoints use
format 1.

rtao 0.2.16 can reopen records written by 0.2.17, including compacted
records. A reader that encounters an unsupported schema refuses to open the
journal and preserves its contents.
