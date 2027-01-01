# Changelog

## Unreleased

### Finney runtime 608 adopted automatically

- The parity pin moves from spec 607 to v608 (`f07227d6c0b25bfe630a269b71b74defd87be922`, pinned as `v608`), the runtime Finney finalized at block 9845570 with `:code` `0x7e4ef57ed4b256a5af6f2552eb9099f61a39e279bae412e00a91b04c59128f3f`.
- Live evidence: 4 public endpoints agree at the pinned block on genesis, spec, the `:code` hash (and the BLAKE2b-256 of its bytes) and the V15/V16 metadata digests; release wasm: matches.
- Metadata drift 607 -> 608: `surface-unchanged`. Code generation, extracted tables and catalogs are regenerated from the pinned sources; watched sources changed: 0, of which 0 were reconciled automatically and 0 re-derived and checked. 41 hand port(s) remain due and are listed in `parity/port_due.toml` (`pallets/subtensor/src/subnets/subnet.rs`, `pallets/subtensor/src/subnets/weights.rs`, `pallets/subtensor/src/utils/misc.rs`, `pallets/subtensor/src/utils/rate_limiting.rs`, `sdk/bittensor-core-py/pyproject.toml`, `sdk/bittensor-core/Cargo.toml`, `sdk/bittensor-core/src/client.rs`, `sdk/bittensor-core/src/codec/extrinsic.rs`, `sdk/bittensor-core/src/codec/mod.rs`, `sdk/bittensor-core/src/keyfiles/mod.rs`, `sdk/bittensor-core/src/keys/encrypted_json.rs`, `sdk/bittensor-core/src/keys/mod.rs`, `sdk/bittensor-core/src/lib.rs`, `sdk/bittensor-core/src/mlkem/mod.rs`, `sdk/bittensor-core/src/signers/mod.rs`, `sdk/bittensor-core/src/transaction.rs`, `sdk/bittensor-core/tests/Dockerfile.localnet-fast`, `sdk/bittensor-core/tests/e2e.rs`, `sdk/python/bittensor/__init__.py`, `sdk/python/bittensor/_substrate.py`, `sdk/python/bittensor/_transport/codec.py`, `sdk/python/bittensor/_transport/contract.py`, `sdk/python/bittensor/_transport/extrinsics.py`, `sdk/python/bittensor/_transport/interface.py`, `sdk/python/bittensor/_transport/rpc.py`, `sdk/python/bittensor/cli/call.py`, `sdk/python/bittensor/cli/commands/evm/__init__.py`, `sdk/python/bittensor/cli/commands/evm/precompiles_cmd.py`, `sdk/python/bittensor/cli/commands/proxy.py`, `sdk/python/bittensor/cli/commands/wallet.py`, `sdk/python/bittensor/cli/context.py`, `sdk/python/bittensor/cli/globals.py`, `sdk/python/bittensor/cli/main.py`, `sdk/python/bittensor/cli/output.py`, `sdk/python/bittensor/executor.py`, `sdk/python/bittensor/intents/__init__.py`, `sdk/python/bittensor/intents/coldkey.py`, `sdk/python/bittensor/intents/proxy.py`, `sdk/python/bittensor/result.py`, `sdk/python/bittensor/signing.py`, `sdk/python/bittensor/sp_core.py`); strict parity names them until they are ported and blessed.
- The core's inputs differ at v608; the core stays at v490 and its bump is due (`[parity] core_fingerprint`, D-127).
- Checked by the hosted runtime-adopt workflow ([run](https://github.com/sam0x17/rtao/actions/runs/53065416781)): pin source identity, live evidence, imports, extraction, regeneration, compatibility, probe pins, drift, parity, formatting, a workspace build, the runtime, reads, intents and client tests, and live reads with the built CLI. The separate attested compatibility runs establish validation for the new inputs.

### Testnet runtime 608 recorded automatically

- Testnet finalized spec 608 (`:code` `0x7e4ef57ed4b256a5af6f2552eb9099f61a39e279bae412e00a91b04c59128f3f`) at block 8784702; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `surface-unchanged`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/53057377411)). Source: upstream commit `f07227d6c0b25bfe630a269b71b74defd87be922`, whose v608 wasm is this `:code`. The parity pin is unchanged.

### Finney runtime 607 adopted automatically

- The parity pin moves from spec 604 to v607 (`f28fe2cc5b6354987f56e90626a4657fb78a03fa`, pinned as `v607`), the runtime Finney finalized at block 9836821 with `:code` `0xb6434495131bfea122ee0ce11023128fddeda0a35a18b4a143563376e0fdfbce`.
- Live evidence: 4 public endpoints agree at the pinned block on genesis, spec, the `:code` hash (and the BLAKE2b-256 of its bytes) and the V15/V16 metadata digests; release wasm: matches.
- Metadata drift 604 -> 607: `surface-unchanged`. Code generation, extracted tables and catalogs are regenerated from the pinned sources; watched sources changed: 3, of which 0 were reconciled automatically and 0 re-derived and checked. 41 hand port(s) remain due and are listed in `parity/port_due.toml` (`pallets/subtensor/src/subnets/subnet.rs`, `pallets/subtensor/src/subnets/weights.rs`, `pallets/subtensor/src/utils/misc.rs`, `pallets/subtensor/src/utils/rate_limiting.rs`, `sdk/bittensor-core-py/pyproject.toml`, `sdk/bittensor-core/Cargo.toml`, `sdk/bittensor-core/src/client.rs`, `sdk/bittensor-core/src/codec/extrinsic.rs`, `sdk/bittensor-core/src/codec/mod.rs`, `sdk/bittensor-core/src/keyfiles/mod.rs`, `sdk/bittensor-core/src/keys/encrypted_json.rs`, `sdk/bittensor-core/src/keys/mod.rs`, `sdk/bittensor-core/src/lib.rs`, `sdk/bittensor-core/src/mlkem/mod.rs`, `sdk/bittensor-core/src/signers/mod.rs`, `sdk/bittensor-core/src/transaction.rs`, `sdk/bittensor-core/tests/Dockerfile.localnet-fast`, `sdk/bittensor-core/tests/e2e.rs`, `sdk/python/bittensor/__init__.py`, `sdk/python/bittensor/_substrate.py`, `sdk/python/bittensor/_transport/codec.py`, `sdk/python/bittensor/_transport/contract.py`, `sdk/python/bittensor/_transport/extrinsics.py`, `sdk/python/bittensor/_transport/interface.py`, `sdk/python/bittensor/_transport/rpc.py`, `sdk/python/bittensor/cli/call.py`, `sdk/python/bittensor/cli/commands/evm/__init__.py`, `sdk/python/bittensor/cli/commands/evm/precompiles_cmd.py`, `sdk/python/bittensor/cli/commands/proxy.py`, `sdk/python/bittensor/cli/commands/wallet.py`, `sdk/python/bittensor/cli/context.py`, `sdk/python/bittensor/cli/globals.py`, `sdk/python/bittensor/cli/main.py`, `sdk/python/bittensor/cli/output.py`, `sdk/python/bittensor/executor.py`, `sdk/python/bittensor/intents/__init__.py`, `sdk/python/bittensor/intents/coldkey.py`, `sdk/python/bittensor/intents/proxy.py`, `sdk/python/bittensor/result.py`, `sdk/python/bittensor/signing.py`, `sdk/python/bittensor/sp_core.py`); strict parity names them until they are ported and blessed.
- The core's inputs differ at v607; the core stays at v490 and its bump is due (`[parity] core_fingerprint`, D-127).
- Checked by the hosted runtime-adopt workflow ([run](https://github.com/sam0x17/rtao/actions/runs/52826445267)): pin source identity, live evidence, imports, extraction, regeneration, compatibility, probe pins, drift, parity, formatting, a workspace build, the runtime, reads, intents and client tests, and live reads with the built CLI. The separate attested compatibility runs establish validation for the new inputs.

### Testnet runtime 607 recorded automatically

- Testnet finalized spec 607 (`:code` `0xb6434495131bfea122ee0ce11023128fddeda0a35a18b4a143563376e0fdfbce`) at block 8773901; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `surface-unchanged`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/52743185319)). No upstream source is recorded: upstream has published no v607 release. The parity pin is unchanged.

### Testnet runtime 606 recorded automatically

- Testnet finalized spec 606 (`:code` `0x42cd10f1975964debc23a6f4ab2c6fcd391667008f1666d35fbb16726bb672f1`) at block 8773600; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `surface-unchanged`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/52733618175)). No upstream source is recorded: upstream has published no v606 release. The parity pin is unchanged.

### Finney runtime 604 adopted automatically

- The parity pin moves from spec 603 to v604 (`c8bd005c7df37d4144a8d11881c51f6cfd2392d1`, pinned as `v604`), the runtime Finney finalized at block 9832286 with `:code` `0xd64f4d424435dc3fe6938f9ffaea60394fc3f2aff4640241715c7f7e143dbcaf`.
- Live evidence: 4 public endpoints agree at the pinned block on genesis, spec, the `:code` hash (and the BLAKE2b-256 of its bytes) and the V15/V16 metadata digests; release wasm: matches.
- Metadata drift 603 -> 604: `additive`. Code generation, extracted tables and catalogs are regenerated from the pinned sources; watched sources changed: 36, of which 0 were reconciled automatically and 16 re-derived and checked. 39 hand port(s) remain due and are listed in `parity/port_due.toml` (`pallets/subtensor/src/subnets/subnet.rs`, `pallets/subtensor/src/subnets/weights.rs`, `pallets/subtensor/src/utils/misc.rs`, `pallets/subtensor/src/utils/rate_limiting.rs`, `sdk/bittensor-core-py/pyproject.toml`, `sdk/bittensor-core/Cargo.toml`, `sdk/bittensor-core/src/client.rs`, `sdk/bittensor-core/src/codec/extrinsic.rs`, `sdk/bittensor-core/src/codec/mod.rs`, `sdk/bittensor-core/src/keyfiles/mod.rs`, `sdk/bittensor-core/src/keys/encrypted_json.rs`, `sdk/bittensor-core/src/keys/mod.rs`, `sdk/bittensor-core/src/lib.rs`, `sdk/bittensor-core/src/mlkem/mod.rs`, `sdk/bittensor-core/src/signers/mod.rs`, `sdk/bittensor-core/src/transaction.rs`, `sdk/bittensor-core/tests/e2e.rs`, `sdk/python/bittensor/__init__.py`, `sdk/python/bittensor/_substrate.py`, `sdk/python/bittensor/_transport/codec.py`, `sdk/python/bittensor/_transport/contract.py`, `sdk/python/bittensor/_transport/extrinsics.py`, `sdk/python/bittensor/_transport/interface.py`, `sdk/python/bittensor/cli/call.py`, `sdk/python/bittensor/cli/commands/evm/__init__.py`, `sdk/python/bittensor/cli/commands/evm/precompiles_cmd.py`, `sdk/python/bittensor/cli/commands/proxy.py`, `sdk/python/bittensor/cli/commands/wallet.py`, `sdk/python/bittensor/cli/context.py`, `sdk/python/bittensor/cli/globals.py`, `sdk/python/bittensor/cli/main.py`, `sdk/python/bittensor/cli/output.py`, `sdk/python/bittensor/executor.py`, `sdk/python/bittensor/intents/__init__.py`, `sdk/python/bittensor/intents/coldkey.py`, `sdk/python/bittensor/intents/proxy.py`, `sdk/python/bittensor/result.py`, `sdk/python/bittensor/signing.py`, `sdk/python/bittensor/sp_core.py`); strict parity names them until they are ported and blessed.
- The core's inputs differ at v604; the core stays at v490 and its bump is due (`[parity] core_fingerprint`, D-127).
- Checked by the hosted runtime-adopt workflow ([run](https://github.com/sam0x17/rtao/actions/runs/52649494244)): pin source identity, live evidence, imports, extraction, regeneration, compatibility, probe pins, drift, parity, formatting, a workspace build, the runtime, reads, intents and client tests, and live reads with the built CLI. The separate attested compatibility runs establish validation for the new inputs.

### Testnet runtime 604 recorded automatically

- Testnet finalized spec 604 (`:code` `0xd64f4d424435dc3fe6938f9ffaea60394fc3f2aff4640241715c7f7e143dbcaf`) at block 8768800; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `additive`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/52588900931)). No upstream source is recorded: upstream has published no v604 release. The parity pin is unchanged.

## 0.2.32 - 2026-12-29

### Transaction receipts

- Refuse an inclusion receipt when the block body height or a supplied
  block hash disagrees with the selected block. Keep the transaction
  unresolved instead of using events at the same index in another block (D-765).

## 0.2.31 - 2026-12-29

### Transaction recovery

- Receipt scans now check that each block body matches the requested
  height. Missing or inconsistent headers leave the transaction unresolved
  and prevent a shielded call from being re-sealed on that evidence (D-764).

## 0.2.30 - 2026-12-29

### Block lookups

- Numbered snapshots and `block-info` now report a protocol error if
  the node resolves a height to a header for another block (D-763).
  A later lookup can recover when the node returns the correct hash.

## 0.2.29 - 2026-12-29

### Multisig

- Pure proxies created by a safe multisig now default to safe derivation (D-762).
  An explicit mode still takes precedence. If an earlier approval used
  legacy derivation, review the saved call and specify legacy explicitly
  to continue that exact operation.

## 0.2.28 - 2026-12-28

### Proxy announcements

- The CLI now carries the announced operation's default MEV shielding
  through proxy execution, including staking calls inside batches and
  multisig calls. The default applies to saved and rebuilt calls.
  Explicit choices and mandatory shielding still apply (D-761).

## 0.2.27 - 2026-12-28

### Saved proxy announcements

- Execution checks that the declared operation and recipient guards
  reproduce the announced call, including its approved price limits.
  Bulk execution checks every ready item before opening a signer. If
  a saved record disagrees with the announcement, review the original
  operation before proceeding (D-760).

## 0.2.26 - 2026-12-28

### Staking

- A subnet allowlist now blocks basket deposits, including deposits in
  batches, proxy and multisig calls, and crowdloan callbacks. The validator
  can allocate the deposit across subnets at execution (D-759).
- A rejected move-then-swap of zero or one rao now leaves the approved
  move available for a retry in the same multisig rebuild (D-758).

## 0.2.25 - 2026-12-28

### Transaction confirmation

- An empty command-level `--max-registration-deposit` now fails validation.
  An empty `--confirm-destination` on a raw coldkey swap also fails the
  destination check. Omit the option to inherit the root value (D-757).

### Staking

- Moves and withdrawals now reject a root claim on a non-root subnet
  before querying stake or prices. A full root withdrawal with a claim
  also checks the supplied price limit before looking up stake (D-756).

### Basket swaps

- `swap_basket_many` now checks every route before converting amounts.
  Pass integer subnet IDs or decimal integer strings. Booleans, floats and
  loosely formatted strings are rejected before signing (D-755).

### Localnet testing

- Wait for the mapped RPC port to accept WebSocket connections before
  test setup. Set `LOCALNET_EXPECTED_RUNTIME` to a Wasm file to require
  its exact code hash on a new or reused localnet (D-754).

## 0.2.24 - 2026-12-27

### Testnet runtime 603 recorded automatically

- Testnet finalized spec 603 (`:code` `0x7cedc4921cd7e2e6c88de0fb8a9d0ea43236f0a6b6cb8d5969c8724e273d698d`) at block 8755452; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `additive`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/52179592721)). The parity pin is unchanged.

### Finney runtime 603 adopted automatically

- The parity pin moves from spec 602 to v603 (`8f13c4442fd62a29c7f850e1244cc9053104ebb1`, pinned as `v603`), the runtime Finney finalized at block 9816801 with `:code` `0x7cedc4921cd7e2e6c88de0fb8a9d0ea43236f0a6b6cb8d5969c8724e273d698d`.
- Live evidence: 4 public endpoints agree at the pinned block on genesis, spec, the `:code` hash (and the BLAKE2b-256 of its bytes) and the V15/V16 metadata digests; release wasm: matches.
- Metadata drift 602 -> 603: `additive`. Code generation, extracted tables and catalogs are regenerated from the pinned sources; watched sources changed: 13, of which 0 were reconciled automatically and 7 re-derived and checked. 37 hand port(s) remain due and are listed in `parity/port_due.toml` (`pallets/admin-utils/src/lib.rs`, `sdk/bittensor-core-py/pyproject.toml`, `sdk/bittensor-core/Cargo.toml`, `sdk/bittensor-core/src/client.rs`, `sdk/bittensor-core/src/codec/extrinsic.rs`, `sdk/bittensor-core/src/codec/mod.rs`, `sdk/bittensor-core/src/keyfiles/mod.rs`, `sdk/bittensor-core/src/keys/encrypted_json.rs`, `sdk/bittensor-core/src/keys/mod.rs`, `sdk/bittensor-core/src/lib.rs`, `sdk/bittensor-core/src/mlkem/mod.rs`, `sdk/bittensor-core/src/signers/mod.rs`, `sdk/bittensor-core/src/transaction.rs`, `sdk/bittensor-core/tests/Dockerfile.localnet-fast`, `sdk/bittensor-core/tests/e2e-manifest.json`, `sdk/bittensor-core/tests/e2e.rs`, `sdk/bittensor-core/tests/e2e_support/mod.rs`, `sdk/python/bittensor/__init__.py`, `sdk/python/bittensor/_substrate.py`, `sdk/python/bittensor/_transport/codec.py`, `sdk/python/bittensor/_transport/contract.py`, `sdk/python/bittensor/_transport/extrinsics.py`, `sdk/python/bittensor/_transport/interface.py`, `sdk/python/bittensor/cli/call.py`, `sdk/python/bittensor/cli/commands/evm/__init__.py`, `sdk/python/bittensor/cli/commands/evm/precompiles_cmd.py`, `sdk/python/bittensor/cli/commands/proxy.py`, `sdk/python/bittensor/cli/commands/wallet.py`, `sdk/python/bittensor/cli/context.py`, `sdk/python/bittensor/cli/globals.py`, `sdk/python/bittensor/cli/main.py`, `sdk/python/bittensor/cli/output.py`, `sdk/python/bittensor/executor.py`, `sdk/python/bittensor/intents/proxy.py`, `sdk/python/bittensor/intents/staking.py`, `sdk/python/bittensor/signing.py`, `sdk/python/bittensor/sp_core.py`); strict parity names them until they are ported and blessed.
- The core's inputs differ at v603; the core stays at v490 and its bump is due (`[parity] core_fingerprint`, D-127).
- Checked by the hosted runtime-adopt workflow ([run](https://github.com/sam0x17/rtao/actions/runs/52172396695)): pin source identity, live evidence, imports, extraction, regeneration, compatibility, probe pins, drift, parity, formatting, a workspace build, the runtime, reads, intents and client tests, and live reads with the built CLI. The separate attested compatibility runs establish validation for the new inputs.

- Fetch locked workspace dependencies before runtime adoption checks
  their provenance offline on fresh runners (D-753).

- Keep the low-level SCALE era bytes and birth block consistent for periods
  above 2^63. Reject unexpected call parameters and struct fields during
  dynamic encoding. The client keeps its existing period limits (D-752).
- Reject invalid block times and overflowing reveal delays in the
  republished core (D-752).

- Preserve literal UTF-8 beginning with `0x` when round-tripping SCALE byte
  vectors. Dynamic values represent these bytes in hex. Channel reveal
  history and service URLs keep the original text (D-751).

## 0.2.23 - 2026-12-27

### Shield submission and CLI output

- Keep the original submission and admission deadlines across Shield
  retries to avoid a second carrier fee after admission closes (D-748).
- Report proven inner expiry consistently in receipts and CLI
  diagnostics (D-749).
- Separate stake units from amounts and align terminal output by
  display width (D-750).

## 0.2.22 - 2026-12-27

### Transaction review and protected accounts

- Keep the reviewed maximum registration cost fixed through signing.
  Require an explicit maximum for saved multisig registrations (D-747).
- Stop root trade preparation if interrupted during a quote (D-746).
- Resolve direct EVM and native balance transfers offline with the same
  helper used by the CLI (D-745).
- Show the selected proxy grant's delay, flag duplicate commitments and
  allow funding from another wallet (D-742, D-743, D-744).

## 0.2.21 - 2026-12-27

### Multisig and delayed proxy calls

- Check pending approvals against the call hash, opening and full
  member list. Apply spend and subnet limits to hash-only approvals
  and keep mandatory shielding for full calls (D-731, D-733, D-734,
  D-736, D-741).
- Verify saved announcements before replay, pay for delayed execution
  with one member and review ready calls in order (D-732, D-735, D-737).
- Estimate controller funding and show pending transfers separately
  from available funds (D-739, D-740).
- Keep subnet currency symbols beside their amounts in terminal
  tables (D-738).

## 0.2.20 - 2026-12-26

### Stake and wallet commands

- Review bulk stake exits by wallet and see which positions remain,
  how much stake each exit moves and what to check after an interruption
  (D-723, D-724, D-725, D-727, D-728, D-729).
- Use wallet password sources to unlock encrypted hotkeys for signing
  and decryption without changing the password for new files (D-730).

## 0.2.19 - 2026-12-26

### Transactions

- Keep the default MEV Shield on when an unshielded call would
  still need free TAO. Report the shortfall before signing (D-726).

## 0.2.18 - 2026-12-26

### Transactions

- Check the MEV Shield key again after carrier signing and refuse a
  stale announcement before broadcast on Finney 602 (D-721).
- Compose direct and single-proxy encrypted carriers with
  `rtao_client::compose::shield_carrier` (D-720).
- Reduce stack use when a validator resumes a queued Shield submission
  from its operation journal (D-722).

## 0.2.17 - 2026-12-26

### Transactions

- Require a price limit and MEV Shield for raw burned registration on
  Finney 602, including calls inside batches. Refuse submission when
  Shield is unavailable (D-719).
- Share one finalized mortal era across offline post-quantum requests
  with `prepare_pq_call_at`. Verify the birth hash and expiry before
  submission (D-718).

### Tests

- Check amount flags across all 127 transaction commands (D-717).

## 0.2.16 - 2026-12-25

### Transactions

- Honor explicit nonces when preparing offline post-quantum signing
  requests. Reject consumed nonces and invalid selections for rotating
  accounts (D-716).
- Require a destination on both immediate coldkey swap commands
  before dispatch (D-713).

### Tests

- Check registration admission and stale work against the v602
  policy (D-714, D-715).

## 0.2.15 - 2026-12-25

### Transactions

- Calculate staking price limits using decimal tolerance. This fixes
  one-rao rounding errors and preserves large integer prices (D-710).
- Preview Shield carrier fees for a specific signing identity and check
  proxy sponsorship at a single block (D-708, D-709).
- Preserve the chain error when a lending quote fails during preflight
  (D-706).
- Accept empty registration guard lists in batches while preserving
  direct payment requirements (D-711).

### CLI

- Look up protected staking and root positions on the connected chain
  without granting permission to submit as the controller (D-704, D-705).
- Honor the global destination confirmation on both coldkey swap
  commands (D-707).
- Require explicit units for required amounts in different currencies.
  Keep stake digits separate from subnet symbols in wallet output (D-712).

### Wallet

- Report unsupported post-quantum message verification before decoding
  signatures (D-173, D-174).

## 0.2.14 - 2026-12-25

### Signing and transactions

- Refuse hashed HTTP signing if the prepared hotkey identity changes (D-701).
- Check the member's share of multisig costs while preserving policy limits
  on the full call amount (D-702).
- Reject oversized Shield carriers before signing (D-699).

### CLI

- Add `root redeem` for an exact beta share amount or all shares, with a
  quoted minimum TAO payout (D-703).
- Show how the close-short rate tolerance was chosen and include the subnet
  in lending recovery guidance (D-700).

## 0.2.13 - 2026-12-24

### Finney 602 parity follow-ups

- Add the pinned basket redemption preview read and its typed redemption intent
  with exact amount handling and nested policy checks (D-694, D-696).
- Reconcile generated read namespaces, scalar query defaults and null handling
  against Finney 602 metadata (D-694).
- Match Finney 602 EVM precompile byte arguments and accept uppercase `0X`
  address prefixes while retaining width and sign validation (D-695).

### Release and provenance maintenance

- Refresh imported workspace notices and read EVM test provenance from the
  authenticated imported tree. Keep the CLI license fixture out of semver
  manifest discovery. Make the doctor workspace test independent
  of the temporary directory (D-697, D-698).

## 0.2.12 - 2026-12-23

### Finney runtime 602 adopted automatically

- The parity pin moves from spec 601 to v602 (`2b776f21d01eab2c6bab28d8157d764448fa9040`, pinned as `v602`), the runtime Finney finalized at block 9781467 with `:code` `0x2100c33536a3970b725ffea30b93234c13348884b5276fba01dd61fb1942ec67`.
- Live evidence: 4 public endpoints agree at the pinned block on genesis, spec, the `:code` hash (and the BLAKE2b-256 of its bytes) and the V15/V16 metadata digests; release wasm: matches.
- Metadata drift 601 -> 602: `behavioural`. Code generation, extracted tables and catalogs are regenerated from the pinned sources; watched sources changed: 45, of which 0 were reconciled automatically and 12 re-derived and checked. 67 hand port(s) remain due and are listed in `parity/port_due.toml` (`pallets/admin-utils/src/lib.rs`, `pallets/subtensor/src/utils/misc.rs`, `sdk/bittensor-core-py/pyproject.toml`, `sdk/bittensor-core/Cargo.toml`, `sdk/bittensor-core/src/client.rs`, `sdk/bittensor-core/src/codec/decode.rs`, `sdk/bittensor-core/src/codec/encode.rs`, `sdk/bittensor-core/src/codec/extrinsic.rs`, `sdk/bittensor-core/src/codec/mod.rs`, `sdk/bittensor-core/src/keyfiles/mod.rs`, `sdk/bittensor-core/src/keys/encrypted_json.rs`, `sdk/bittensor-core/src/keys/mod.rs`, `sdk/bittensor-core/src/lib.rs`, `sdk/bittensor-core/src/mlkem/mod.rs`, `sdk/bittensor-core/src/pow/mod.rs`, `sdk/bittensor-core/src/signers/mod.rs`, `sdk/bittensor-core/src/timelock/mod.rs`, `sdk/bittensor-core/src/transaction.rs`, `sdk/bittensor-core/tests/Dockerfile.localnet-fast`, `sdk/bittensor-core/tests/e2e-manifest.json`, `sdk/bittensor-core/tests/e2e.rs`, `sdk/bittensor-core/tests/e2e_support/mod.rs`, `sdk/python/bittensor/__init__.py`, `sdk/python/bittensor/_substrate.py`, `sdk/python/bittensor/_transport/codec.py`, `sdk/python/bittensor/_transport/contract.py`, `sdk/python/bittensor/_transport/extrinsics.py`, `sdk/python/bittensor/_transport/interface.py`, `sdk/python/bittensor/cli/call.py`, `sdk/python/bittensor/cli/commands/evm/__init__.py`, `sdk/python/bittensor/cli/commands/evm/precompiles_cmd.py`, `sdk/python/bittensor/cli/commands/proxy.py`, `sdk/python/bittensor/cli/commands/root.py`, `sdk/python/bittensor/cli/commands/stake.py`, `sdk/python/bittensor/cli/commands/wallet.py`, `sdk/python/bittensor/cli/context.py`, `sdk/python/bittensor/cli/globals.py`, `sdk/python/bittensor/cli/main.py`, `sdk/python/bittensor/cli/multisig_helpers.py`, `sdk/python/bittensor/cli/output.py`, `sdk/python/bittensor/cli/query.py`, `sdk/python/bittensor/cli/root_helpers.py`, `sdk/python/bittensor/cli/stake_exit.py`, `sdk/python/bittensor/cli/stake_picker.py`, `sdk/python/bittensor/cli/tx.py`, `sdk/python/bittensor/client.py`, `sdk/python/bittensor/evm/addresses.py`, `sdk/python/bittensor/evm/precompiles.py`, `sdk/python/bittensor/executor.py`, `sdk/python/bittensor/intents/__init__.py`, `sdk/python/bittensor/intents/_money.py`, `sdk/python/bittensor/intents/base.py`, `sdk/python/bittensor/intents/batch.py`, `sdk/python/bittensor/intents/multisig.py`, `sdk/python/bittensor/intents/proxy.py`, `sdk/python/bittensor/intents/staking.py`, `sdk/python/bittensor/namespaces.pyi`, `sdk/python/bittensor/pow_registration.py`, `sdk/python/bittensor/reads/base.py`, `sdk/python/bittensor/reads/root.py`, `sdk/python/bittensor/signing.py`, `sdk/python/bittensor/sp_core.py`, `sdk/python/bittensor/sync.py`, `sdk/python/bittensor/wallets.py`, `sdk/python/tests/unit/test_cli.py`, `sdk/python/tests/unit/test_evm.py`, `sdk/python/tests/unit/test_intents_table.py`); strict parity names them until they are ported and blessed.
- The core's inputs differ at v602; the core stays at v490 and its bump is due (`[parity] core_fingerprint`, D-127).
- Checked by the hosted runtime-adopt workflow ([run](https://github.com/sam0x17/rtao/actions/runs/51197427989)): pin source identity, live evidence, imports, extraction, regeneration, compatibility, probe pins, drift, parity, formatting, a workspace build, the runtime, reads, intents and client tests, and live reads with the built CLI. The separate attested compatibility runs establish validation for the new inputs.

### Testnet runtime 602 recorded automatically

- Testnet finalized spec 602 (`:code` `0x2100c33536a3970b725ffea30b93234c13348884b5276fba01dd61fb1942ec67`) at block 8719246; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `behavioural`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/51175459244)). Source: upstream commit `2b776f21d01eab2c6bab28d8157d764448fa9040`, whose v602 prerelease wasm is this `:code`. The parity pin is unchanged.

## 0.2.11 - 2026-12-22

- Shield fee quotes reject unsupported carrier eras and return a protocol
  error when the account nonce cannot represent the next nonce.

## 0.2.10 - 2026-12-22

- Polkadot Vault verifies each scanned signature against the exact transaction
  payload. During Shield approval, the page clears the first QR, ignores a
  repeated first signature, and shows the correct scan stage (D-691).
- On Finney 601, coldkey lock listings return one target per subnet.
  Ordinary locks take precedence over buy-long collateral (D-692).

## 0.2.9 - 2026-12-22

- The Rust client and blocking facade can quote the fee for a
  proxy-wrapped Shield carrier from its encoded call (D-686).

### Finney runtime 601 adopted automatically

- The parity pin moves from spec 600 to v601 (`26b0fa5537fa93668b3292f3f00563fcc9e291f3`, pinned as `v601`), the runtime Finney finalized at block 9774745 with `:code` `0xa98bc8fce22ffcf5217bc9dffb6a459369be1e0fc29be14467c75121b2c2bf7c`.
- Live evidence: 4 public endpoints agree at the pinned block on genesis, spec, the `:code` hash (and the BLAKE2b-256 of its bytes) and the V15/V16 metadata digests; release wasm: matches.
- Metadata drift 600 -> 601: `behavioural`. Code generation, extracted tables and catalogs are regenerated from the pinned sources; watched sources changed: 29, of which 0 were reconciled automatically and 13 re-derived and checked. 61 hand port(s) remain due and are listed in `parity/port_due.toml` (`pallets/admin-utils/src/lib.rs`, `pallets/subtensor/src/subnets/subnet.rs`, `pallets/subtensor/src/utils/misc.rs`, `sdk/bittensor-core-py/pyproject.toml`, `sdk/bittensor-core/Cargo.toml`, `sdk/bittensor-core/src/client.rs`, `sdk/bittensor-core/src/codec/decode.rs`, `sdk/bittensor-core/src/codec/encode.rs`, `sdk/bittensor-core/src/codec/extrinsic.rs`, `sdk/bittensor-core/src/codec/mod.rs`, `sdk/bittensor-core/src/keyfiles/mod.rs`, `sdk/bittensor-core/src/keys/encrypted_json.rs`, `sdk/bittensor-core/src/keys/mod.rs`, `sdk/bittensor-core/src/lib.rs`, `sdk/bittensor-core/src/mlkem/mod.rs`, `sdk/bittensor-core/src/pow/mod.rs`, `sdk/bittensor-core/src/signers/mod.rs`, `sdk/bittensor-core/src/timelock/mod.rs`, `sdk/bittensor-core/src/transaction.rs`, `sdk/bittensor-core/tests/e2e-manifest.json`, `sdk/bittensor-core/tests/e2e.rs`, `sdk/python/bittensor/__init__.py`, `sdk/python/bittensor/_substrate.py`, `sdk/python/bittensor/_transport/codec.py`, `sdk/python/bittensor/_transport/contract.py`, `sdk/python/bittensor/_transport/extrinsics.py`, `sdk/python/bittensor/_transport/interface.py`, `sdk/python/bittensor/cli/call.py`, `sdk/python/bittensor/cli/commands/evm/__init__.py`, `sdk/python/bittensor/cli/commands/evm/precompiles_cmd.py`, `sdk/python/bittensor/cli/commands/proxy.py`, `sdk/python/bittensor/cli/commands/stake.py`, `sdk/python/bittensor/cli/commands/wallet.py`, `sdk/python/bittensor/cli/context.py`, `sdk/python/bittensor/cli/globals.py`, `sdk/python/bittensor/cli/main.py`, `sdk/python/bittensor/cli/multisig_helpers.py`, `sdk/python/bittensor/cli/output.py`, `sdk/python/bittensor/cli/root_helpers.py`, `sdk/python/bittensor/cli/stake_exit.py`, `sdk/python/bittensor/cli/stake_picker.py`, `sdk/python/bittensor/cli/tx.py`, `sdk/python/bittensor/client.py`, `sdk/python/bittensor/executor.py`, `sdk/python/bittensor/intents/_root_claim_fee.py`, `sdk/python/bittensor/intents/base.py`, `sdk/python/bittensor/intents/batch.py`, `sdk/python/bittensor/intents/coldkey.py`, `sdk/python/bittensor/intents/multisig.py`, `sdk/python/bittensor/intents/proxy.py`, `sdk/python/bittensor/intents/staking.py`, `sdk/python/bittensor/pow_registration.py`, `sdk/python/bittensor/reads/locks.py`, `sdk/python/bittensor/signing.py`, `sdk/python/bittensor/sp_core.py`, `sdk/python/bittensor/sync.py`, `sdk/python/bittensor/vault/signer.py`, `sdk/python/bittensor/wallets.py`, `sdk/python/tests/unit/test_cli.py`, `sdk/python/tests/unit/test_intents_table.py`, `sdk/python/tests/unit/test_root_claim_fee.py`); strict parity names them until they are ported and blessed.
- The core's inputs differ at v601; the core stays at v490 and its bump is due (`[parity] core_fingerprint`, D-127).
- Checked by the hosted runtime-adopt workflow ([run](https://github.com/sam0x17/rtao/actions/runs/50940759278)): pin source identity, live evidence, imports, extraction, regeneration, compatibility, probe pins, drift, parity, formatting, a workspace build, the runtime, reads, intents and client tests, and live reads with the built CLI. The separate attested compatibility runs establish validation for the new inputs.

### Testnet runtime 601 recorded automatically

- Testnet finalized spec 601 (`:code` `0xa98bc8fce22ffcf5217bc9dffb6a459369be1e0fc29be14467c75121b2c2bf7c`) at block 8712135; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `behavioural`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/50907611882)). No upstream source is recorded: upstream has published no v601 release. The parity pin is unchanged.

## 0.2.8 - 2026-12-21

- Raw multisig approval requires Shield when it contains a capped burned
  registration, including nested calls. Current runtimes reject uncapped
  registration during preparation.
- JSON transaction receipts flag unknown submission outcomes and direct
  callers to check the chain before resubmitting.
- Multisig commands resolve eligible EVM aliases at the same finalized block
  used for the rest of the operation. The CLI accepts `--wallet.name` and
  `--wallet-name` as wallet selectors.
- Lending error guidance uses runnable `rtao` commands.
- The weight reveal predictor starts after commit inclusion, including for
  a zero-period schedule.

## 0.2.7 - 2026-12-21

- Root-claim previews use the applied fee schedule and quote from the same
  pinned state when the runtime exposes dynamic fees (D-357).
- The root-claim spent-fee estimate uses the runtime's combined claim weight
  allowance from spec 488 onward (D-357).
- Runtime adoption skips edits to an unchanged upcoming-runtime issue and
  refreshes the title and body together when the observation changes (D-358).

## 0.2.6 - 2026-12-21

- Generated Lending and basket swap help displays the correct currency for
  alpha and TAO inputs (D-356).
- Wallet display looks up registration status on one finalized snapshot using
  saved public wallet data (D-346).
- Shield timing failures show focused recovery guidance (D-354).
- Ledger adapters accept the client's signing purpose. Vault adapters retain
  requests while a browser tab reconnects (D-355).

- EVM ABI integer arguments accept uppercase hexadecimal prefixes and a minus
  sign for signed integer types, matching the pinned Python SDK's width checks.

## 0.2.5 - 2026-12-20

- `rtao lending` reads Finney lending markets, parameters, positions, and close
  quotes at a pinned block. It also exposes reviewed open and close commands
  and preserves the lending pallet in quote errors (D-345, D-348).
- A pinned SDK snapshot reads the runtime spec at that block hash, including the
  new spec at an upgrade boundary (D-347).
- Wallet creation reports invalid mnemonic lengths before preparing hashed
  registration, including when only the hotkey uses a post-quantum scheme
  (D-353).

## 0.2.4 - 2026-12-20

- Receipts with an unknown transaction outcome direct users to check the
  chain before resubmitting. Human diagnostics distinguish uncertainty from
  a confirmed rejection for both shielded and unshielded submissions (D-350).
- The macOS release builder reports shallow Git history before building and
  checks installed Rust targets using the system grep (D-351).

## 0.2.3 - 2026-12-20

- The CLI recognizes Finney runtime 600 using this release’s attested
  compatibility evidence (D-349).

## 0.2.2 - 2026-12-19

- Immediate coldkey swaps require an independently confirmed destination
  address in both `rtao wallet` and `rtao tx`. Dry runs remain available (D-341).
- `rtao multisig add` accepts EVM addresses and contacts. It resolves them at
  one finalized block and saves their native account IDs (D-343).
- CLI output adds subnet names only to references with up to ten decimal
  digits, matching the upstream display rule (D-344).

## 0.2.1 - 2026-12-19

- Reduce peak memory when opening and updating large native operation journals.
  Field preservation, journal formats and atomic revision checks remain the
  same (D-342).

## 0.2.0 - 2026-12-19

- `rtao overview` shows wallet hotkey registrations, activity, stake and
  emission at one block. It defaults to all wallets and supports `--netuid`
  (D-339).
- `EvmAccount` is now an SDK type. Key imports, transaction signatures
  and EIP-191 association proofs keep their formats. Local account signing
  and external ECDSA recovery now use k256 0.14 (D-323).
- Full normalized fractions now encode to the exact `u64` maximum where
  that is the chain field's scale (D-324).
- Read a coldkey's direct gamma balances and compose a coldkey-signed
  hotkey release on Finney 508 (D-325).
- Submit a UTF-8 on-chain remark with `rtao tx remark --remark <text>` (D-330).
- Read lending parameters at a pinned block and plan the nine root lending
  settings through the SDK and CLI (D-331).
- Deposit, withdraw and transfer gamma with exact amounts and pinned ownership
  checks. Gamma spending and outward moves honor spend caps (D-332).
- Reject gamma inputs outside the chain's `u64` range before planning.
  Quicknet reveal times select the first pulse at or after the requested
  moment, including submillisecond offsets (D-333).
- Child shares accept percentages and round decimal fractions down to raw
  parts. Deferred crowdloan callbacks retain the creator's public key
  descriptor for call selection (D-334).
- Collateral top-ups using `all` respect both the hotkey position and
  coldkey-wide available stake. Buy limits use exact decimal arithmetic
  at the pinned block (D-335).

- Breaking: curated commitment and metagraph reads preserve raw reveals
  by default. For legacy SCALE payloads, use `RevealEncoding::Scale`
  with `commitments_with_encoding` or set `MetagraphOptions::revealed_encoding`.
  Full `MetagraphOptions` literals now include the encoding field (D-336).
- Breaking: block timestamps and timelock reveal dates now use
  `time::OffsetDateTime`. Use `time::PrimitiveDateTime` for naive moments and
  `time::Duration` for signed durations. The CLI and read JSON retain Python's
  UTC timestamp format. This removes the SDK's direct `chrono` dependency
  (RUSTSEC-2026-0543, D-321).

### Core package maintenance

- Remove the unused `serde_cbor` dependency from the timelock package
  (RUSTSEC-2021-0127, D-307). Timelock moves to `0.490.1` and the core
  package that pins it moves to `0.490.4`.
- Replace `sodiumoxide` with maintained libsodium bindings in the core
  package (RUSTSEC-2021-0137, D-320). Existing NaCl keyfiles, encrypted JSON
  imports, and Ed25519 sealed messages retain their wire formats.
- Upgrade the hashed decoder to Dalek 5 and the core Ed25519 signer to Zebra 5.
  Use the reviewed registry packages for the remaining signing dependencies
  (RUSTSEC-2026-0387, RUSTSEC-2026-0620, D-571, D-572, D-685).

### Finney runtime 509

- Pin Finney metadata and generated interfaces to the authenticated v509
  runtime. The new TaoFlow V2 reads expose credited flow, emission-gate
  inputs and flow parameters. Finney started collecting flow data at
  block 9,750,434 with flow-based emissions disabled.
- The generated `add_stake_and_lock` call uses `Option<PriceRao>` for
  `limit_price` on spec 509.
- Emission weight reads use the pinned runtime's v2 split, including gamma
  shares, with a v1 fallback for older blocks. The CLI and intent preflight
  apply the burn, recycle and miner limits of the runtime at the pinned block.

### Testnet runtime 600 recorded automatically

- Testnet finalized spec 600 (`:code` `0x334855c0480954ea8f29ec080bf073fc6df55448b8a37c581de2983472f18a27`) at block 8689907; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `surface-unchanged`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/50374659342)). Source: upstream commit `e51a5410a594c9e9db91ea3cac66c093e0c832ce`, whose v600 prerelease wasm is this `:code`. The parity pin is unchanged.

### Finney runtime 600

- Regenerate the SDK from the authenticated Finney spec 600 metadata.
  Finney activated it at block 9,751,811 with transaction version 3.
  Emission-gate rank now divides signed credited TAO by the square
  root of the subnet's TAO reserve.

### Finney runtime 509 adopted automatically

- The parity pin moves from spec 508 to v509 (`30a3d5cd5ab804e570d2e0c22b278cb426687f67`, pinned as `v509`), the runtime Finney finalized at block 9750611 with `:code` `0x88e1ca4c20acfa9b632874d0368cc03305d3de7bae5869fd68e63938287ead98`.
- Live evidence: 4 public endpoints agree at the pinned block on genesis, spec, the `:code` hash (and the BLAKE2b-256 of its bytes) and the V15/V16 metadata digests; release wasm: matches.
- Metadata drift 508 -> 509: `behavioural`. Code generation, extracted tables and catalogs are regenerated from the pinned sources; watched sources changed: 18, of which 0 were reconciled automatically and 9 re-derived and checked. 154 hand port(s) remain due and are listed in `parity/port_due.toml` (`eco-tests/Cargo.toml`, `eco-tests/src/helpers.rs`, `eco-tests/src/mock.rs`, `pallets/admin-utils/src/lib.rs`, `pallets/subtensor/src/rpc_info/mod.rs`, `pallets/subtensor/src/subnets/serving.rs`, `pallets/subtensor/src/subnets/subnet.rs`, `pallets/subtensor/src/subnets/weights.rs`, `pallets/subtensor/src/utils/rate_limiting.rs`, `sdk/bittensor-core-py/Cargo.toml`, `sdk/bittensor-core-py/README.md`, `sdk/bittensor-core-py/pyproject.toml`, `sdk/bittensor-core-py/src/keys.rs`, `sdk/bittensor-core-py/src/lib.rs`, `sdk/bittensor-core-py/src/runtime.rs`, `sdk/bittensor-core/Cargo.toml`, `sdk/bittensor-core/src/client.rs`, `sdk/bittensor-core/src/codec/decode.rs`, `sdk/bittensor-core/src/codec/encode.rs`, `sdk/bittensor-core/src/codec/extrinsic.rs`, `sdk/bittensor-core/src/codec/mod.rs`, `sdk/bittensor-core/src/keyfiles/mod.rs`, `sdk/bittensor-core/src/keys/base58.rs`, `sdk/bittensor-core/src/keys/encrypted_json.rs`, `sdk/bittensor-core/src/keys/mod.rs`, `sdk/bittensor-core/src/lib.rs`, `sdk/bittensor-core/src/mlkem/mod.rs`, `sdk/bittensor-core/src/pow/mod.rs`, `sdk/bittensor-core/src/signers/mod.rs`, `sdk/bittensor-core/src/timelock/epoch_schedule.rs`, `sdk/bittensor-core/src/timelock/epoch_schedule_vectors.rs`, `sdk/bittensor-core/src/timelock/mod.rs`, `sdk/bittensor-core/src/transaction.rs`, `sdk/bittensor-core/tests/e2e-manifest.json`, `sdk/bittensor-core/tests/e2e.rs`, `sdk/bittensor-core/tests/e2e_support/mod.rs`, `sdk/python/bittensor/__init__.py`, `sdk/python/bittensor/_pinned.py`, `sdk/python/bittensor/_substrate.py`, `sdk/python/bittensor/_transport/codec.py`, `sdk/python/bittensor/_transport/contract.py`, `sdk/python/bittensor/_transport/errors.py`, `sdk/python/bittensor/_transport/extrinsics.py`, `sdk/python/bittensor/_transport/interface.py`, `sdk/python/bittensor/_transport/rpc.py`, `sdk/python/bittensor/_transport/runtime_api.py`, `sdk/python/bittensor/_transport/utils/receipt.py`, `sdk/python/bittensor/balance.py`, `sdk/python/bittensor/basket_index.py`, `sdk/python/bittensor/cli/call.py`, `sdk/python/bittensor/cli/commands/collateral.py`, `sdk/python/bittensor/cli/commands/evm/__init__.py`, `sdk/python/bittensor/cli/commands/evm/precompiles_cmd.py`, `sdk/python/bittensor/cli/commands/evm/stake.py`, `sdk/python/bittensor/cli/commands/gamma.py`, `sdk/python/bittensor/cli/commands/misc.py`, `sdk/python/bittensor/cli/commands/multisig.py`, `sdk/python/bittensor/cli/commands/proxy.py`, `sdk/python/bittensor/cli/commands/root.py`, `sdk/python/bittensor/cli/commands/root_swap.py`, `sdk/python/bittensor/cli/commands/stake.py`, `sdk/python/bittensor/cli/commands/subnet_emission.py`, `sdk/python/bittensor/cli/commands/subnets.py`, `sdk/python/bittensor/cli/commands/upgrade.py`, `sdk/python/bittensor/cli/commands/wallet.py`, `sdk/python/bittensor/cli/commands/weights.py`, `sdk/python/bittensor/cli/context.py`, `sdk/python/bittensor/cli/globals.py`, `sdk/python/bittensor/cli/helpers.py`, `sdk/python/bittensor/cli/intent_prompts.py`, `sdk/python/bittensor/cli/logs.py`, `sdk/python/bittensor/cli/main.py`, `sdk/python/bittensor/cli/multisig_helpers.py`, `sdk/python/bittensor/cli/null_pruning.py`, `sdk/python/bittensor/cli/output.py`, `sdk/python/bittensor/cli/prompt.py`, `sdk/python/bittensor/cli/root_helpers.py`, `sdk/python/bittensor/cli/stake_exit.py`, `sdk/python/bittensor/cli/stake_picker.py`, `sdk/python/bittensor/cli/tx.py`, `sdk/python/bittensor/cli/upgrade_helpers.py`, `sdk/python/bittensor/client.py`, `sdk/python/bittensor/emission_weights.py`, `sdk/python/bittensor/evm/addresses.py`, `sdk/python/bittensor/evm/keys.py`, `sdk/python/bittensor/evm/precompiles.py`, `sdk/python/bittensor/evm/transactions.py`, `sdk/python/bittensor/executor.py`, `sdk/python/bittensor/extension/signer.py`, `sdk/python/bittensor/http_auth.py`, `sdk/python/bittensor/intents/__init__.py`, `sdk/python/bittensor/intents/_money.py`, `sdk/python/bittensor/intents/association.py`, `sdk/python/bittensor/intents/base.py`, `sdk/python/bittensor/intents/batch.py`, `sdk/python/bittensor/intents/children.py`, `sdk/python/bittensor/intents/coldkey.py`, `sdk/python/bittensor/intents/collateral.py`, `sdk/python/bittensor/intents/crowdloan.py`, `sdk/python/bittensor/intents/emission_weights.py`, `sdk/python/bittensor/intents/evm.py`, `sdk/python/bittensor/intents/gamma.py`, `sdk/python/bittensor/intents/governance.py`, `sdk/python/bittensor/intents/leasing.py`, `sdk/python/bittensor/intents/limit_orders.py`, `sdk/python/bittensor/intents/lock.py`, `sdk/python/bittensor/intents/multisig.py`, `sdk/python/bittensor/intents/plan.py`, `sdk/python/bittensor/intents/proxy.py`, `sdk/python/bittensor/intents/registration.py`, `sdk/python/bittensor/intents/root.py`, `sdk/python/bittensor/intents/serving.py`, `sdk/python/bittensor/intents/staking.py`, `sdk/python/bittensor/intents/transfer.py`, `sdk/python/bittensor/ledger.py`, `sdk/python/bittensor/limit_orders.py`, `sdk/python/bittensor/metagraph.py`, `sdk/python/bittensor/multisig.py`, `sdk/python/bittensor/namespaces.py`, `sdk/python/bittensor/namespaces.pyi`, `sdk/python/bittensor/pow_registration.py`, `sdk/python/bittensor/reads/__init__.py`, `sdk/python/bittensor/reads/accounts.py`, `sdk/python/bittensor/reads/base.py`, `sdk/python/bittensor/reads/collateral.py`, `sdk/python/bittensor/reads/epochs.py`, `sdk/python/bittensor/reads/gamma.py`, `sdk/python/bittensor/reads/identity.py`, `sdk/python/bittensor/reads/locks.py`, `sdk/python/bittensor/reads/subnets.py`, `sdk/python/bittensor/registration_sponsorship.py`, `sdk/python/bittensor/result.py`, `sdk/python/bittensor/signing.py`, `sdk/python/bittensor/snapshot.py`, `sdk/python/bittensor/sp_core.py`, `sdk/python/bittensor/sync.py`, `sdk/python/bittensor/timelock.py`, `sdk/python/bittensor/vault/server.py`, `sdk/python/bittensor/vault/signer.py`, `sdk/python/bittensor/wallet.py`, `sdk/python/bittensor/wallets.py`, `sdk/python/codegen/emit_namespaces.py`, `sdk/python/scripts/record_golden.py`, `sdk/python/tests/unit/test_cli.py`, `sdk/python/tests/unit/test_cli_commands.py`, `sdk/python/tests/unit/test_codec_properties.py`, `sdk/python/tests/unit/test_emission_weights.py`, `sdk/python/tests/unit/test_evm.py`, `sdk/python/tests/unit/test_extension_signer.py`, `sdk/python/tests/unit/test_hyperparams_units.py`, `sdk/python/tests/unit/test_intents_table.py`, `sdk/python/tests/unit/test_rpc.py`, `sdk/python/tests/unit/test_storage_exists.py`, `sdk/python/tests/unit/test_wallet_compat.py`); strict parity names them until they are ported and blessed.
- The core's inputs differ at v509; the core stays at v490 and its bump is due (`[parity] core_fingerprint`, D-127).
- Checked by the hosted runtime-adopt workflow ([run](https://github.com/sam0x17/rtao/actions/runs/50339915379)): pin source identity, live evidence, imports, extraction, regeneration, compatibility, probe pins, drift, parity, formatting, a workspace build, the runtime, reads, intents and client tests, and live reads with the built CLI. No oracle comparison, localnet e2e or image execution; the validated range is unchanged.

### Testnet runtime 509 recorded automatically

- Testnet finalized spec 509 (`:code` `0x88e1ca4c20acfa9b632874d0368cc03305d3de7bae5869fd68e63938287ead98`) at block 8688706; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `behavioural`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/50330008410)). No upstream source is recorded: upstream has published no v509 release. The parity pin is unchanged.

### Finney runtime 508

- Pin the SDK to the authenticated upstream v508 release. Finney uses
  transaction version 3 and adds `CheckPqBinding` to its signed extensions.
  The SDK still builds against core v490.
- Burned registration now uses `register_limit` with a price cap. Raw calls
  require MEV Shield for capped registration inside batches and wrappers
  too. Crowdloan callbacks cannot defer burned registration (D-327). Multisig
  approvals verify saved call bytes, hashes, runtime versions and opening
  timepoints. A reviewed raw approval can pin its call hash and runtime
  spec version and name an opening timepoint or an explicit new operation
  (D-328). Cancellation uses the original hash or resolves it from the
  opening timepoint.
- Epoch reads support a mechanism ID. Commitment reads handle raw plaintext
  and the legacy SCALE-encoded form. `wallet swap-coldkey` uses the immediate
  swap and requires confirmation of its destination address. Use
  `wallet swap-coldkey-announced` to finish a previously announced swap
  (D-326). Protected account registration uses Shield by default in raw
  wrappers and batches. A scheduled PQ Aura rotation with no announced
  Shield key requires an explicit choice to submit in the clear (D-329).
  Lending behavior remains in the parity ledger.

### Testnet runtime 508 recorded automatically

- Testnet finalized spec 508 (`:code` `0xfff89d91c8b0ad16124429cdfff864269a27cf135a4b5bd572f0890cd73ae9e9`) at block 8676406; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `breaking`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/49924137186)). Source: upstream commit `2ef149c0960e9e5495af2833b35574cb4e69ee8a`, whose v508 wasm is this `:code`. The parity pin is unchanged.

### Testnet runtime 507 recorded automatically

- Testnet finalized spec 507 (`:code` `0x86a0dc0fc83da66ed325cbce1e79577504cba3aa36d7793c83c2bd70ae69506a`) at block 8668909; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `surface-unchanged`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/49655241378)). No upstream source is recorded: upstream has published no v507 release. The parity pin is unchanged.

### Testnet runtime 506 recorded automatically

- Testnet finalized spec 506 (`:code` `0xbe2a94cfee6188af05c86378158c7d417d053f403dd137fca2f73f01404dafcb`) at block 8667710; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `surface-unchanged`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/49606469218)). Source: upstream commit `536013fa7f00bff3aa254cc818d80d64da4772c9`, whose v506 prerelease wasm is this `:code`. The parity pin is unchanged.

### Testnet runtime 505 recorded automatically

- Testnet finalized spec 505 (`:code` `0x5255a656ad97007363b61f9e4d8e1591aa5631316c7d3b03689cf01b4ea003c4`) at block 8662312; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `behavioural`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/49422488601)). No upstream source is recorded: upstream has published no v505 release. The parity pin is unchanged.

### Testnet runtime 502 recorded automatically

- Testnet finalized spec 502 (`:code` `0x08e7f46f01804598cf46fa9a0698791886a2bfb4defdc8b6b71cd56346147f89`) at block 8633355; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `behavioural`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/48665724225)). No upstream source is recorded: upstream has published no v502 release. The parity pin is unchanged.

### Testnet runtime 501 recorded automatically

- Testnet finalized spec 501 (`:code` `0x5d6b4485af2db94738d748cbd66a01667e79cc4eb8ea62925b3dddac5c836902`) at block 8631857; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `surface-unchanged`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/48608146165)). No upstream source is recorded: upstream has published no v501 release. The parity pin is unchanged.

### Testnet runtime 500 recorded automatically

- Testnet finalized spec 500 (`:code` `0x31d3fbe96013edee4ab51753224548f171fc7e2f9ceca873f7d3d43000f27288`) at block 8625857; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `breaking`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/48412821819)). Source: upstream commit `305feb21d0b8762ae62a45b790bcd77cca9e500a`, whose v500 prerelease wasm is this `:code`. The parity pin is unchanged.

### Finney runtime 499

- Finney activated spec 499 at block 9,679,903. The parity pin uses
  upstream v499 at `3efc1d78cd9f64f8e27a40cada82669295782f5f`.
  The release Wasm and four finalized RPC endpoints agree on the code hash.
- The V15 and V16 metadata changes are additive. Both runtimes use
  transaction version 2 and the same signing envelope. The SDK builds
  against core v490.
- Regenerated the catalogs and runtime descriptors. The new
  `disassociate_hotkey` intent is tracked as a pending port.

### Testnet runtime 499 recorded automatically

- Testnet finalized spec 499 (`:code` `0x394fd5613fb6a726d1c9814e71db722921d5ecffc91bc815a0e8cfbf28a5789c`) at block 8590804; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `additive`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/47457524614)). No upstream source is recorded: upstream has published no v499 release. The parity pin is unchanged.

### Finney runtime 498

- Finney activated v498 at block 9,638,795. The parity pin now follows
  upstream commit `24df82f16984c684f0380344c27c3715995cb1dd` with runtime
  code hash `0x40d46b2ecf0242659b043822302ba9a9932ef7839bf65ef349706747c911121d`.
  The transaction version is still 2 and the held core remains at v490.
- Regenerated the runtime descriptors and catalog. The new
  `SubnetEmissionWeightsInfoV2` layout includes gamma shares, and the
  existing emission weights layout is retained. The parity ledger
  records the new Gamma balance read and three Gamma intents as pending.
- Public metadata, runtime reads and storage proofs were checked against
  independent Finney headers at the activation boundary.

### Testnet runtime 498 recorded automatically

- Testnet finalized spec 498 (`:code` `0x40d46b2ecf0242659b043822302ba9a9932ef7839bf65ef349706747c911121d`) at block 8574873; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `breaking`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/46955759420)). Source: upstream commit `24df82f16984c684f0380344c27c3715995cb1dd`, whose v498 prerelease wasm is this `:code`. The parity pin is unchanged.

### Finney runtime 497 adopted automatically

- The parity pin moves from spec 495 to v497 (`24e1fc7b12ea7ce9d390925dac602ba961997824`, pinned as `v497`), the runtime Finney finalized at block 9588342 with `:code` `0x1ef826aebed0d77300b7da09d4e3b23ad507317d72c8c01d827537643dbf2c15`.
- Live evidence: 4 public endpoints agree at the pinned block on genesis, spec, the `:code` hash (and the BLAKE2b-256 of its bytes) and the V15/V16 metadata digests; release wasm: matches.
- Metadata drift 495 -> 497: `surface-unchanged`. Code generation, extracted tables and catalogs are regenerated from the pinned sources; watched sources changed: 11, of which 0 were reconciled automatically and 1 re-derived and checked. 27 hand port(s) remain due and are listed in `parity/port_due.toml` (`eco-tests/Cargo.toml`, `pallets/admin-utils/src/lib.rs`, `pallets/subtensor/src/utils/rate_limiting.rs`, `sdk/bittensor-core-py/pyproject.toml`, `sdk/python/bittensor/_substrate.py`, `sdk/python/bittensor/_transport/interface.py`, `sdk/python/bittensor/cli/call.py`, `sdk/python/bittensor/cli/commands/misc.py`, `sdk/python/bittensor/cli/commands/proxy.py`, `sdk/python/bittensor/cli/commands/subnets.py`, `sdk/python/bittensor/cli/commands/wallet.py`, `sdk/python/bittensor/cli/commands/weights.py`, `sdk/python/bittensor/cli/context.py`, `sdk/python/bittensor/cli/globals.py`, `sdk/python/bittensor/cli/main.py`, `sdk/python/bittensor/cli/multisig_helpers.py`, `sdk/python/bittensor/cli/root_helpers.py`, `sdk/python/bittensor/cli/stake_exit.py`, `sdk/python/bittensor/cli/stake_picker.py`, `sdk/python/bittensor/intents/proxy.py`, `sdk/python/bittensor/multisig.py`, `sdk/python/bittensor/namespaces.pyi`, `sdk/python/bittensor/snapshot.py`, `sdk/python/bittensor/sync.py`, `sdk/python/tests/unit/test_cli.py`, `sdk/python/tests/unit/test_cli_commands.py`, `sdk/python/tests/unit/test_facades.py`); strict parity names them until they are ported and blessed.
- Core and its patch are unchanged.
- Checked by the hosted runtime-adopt workflow ([run](https://github.com/sam0x17/rtao/actions/runs/45750029125)): pin source identity, live evidence, imports, extraction, regeneration, compatibility, probe pins, drift, parity, formatting, a workspace build, the runtime, reads, intents and client tests, and live reads with the built CLI. No oracle comparison, localnet e2e or image execution; the validated range is unchanged.

### Testnet runtime 497 recorded automatically

- Testnet finalized spec 497 (`:code` `0x1ef826aebed0d77300b7da09d4e3b23ad507317d72c8c01d827537643dbf2c15`) at block 8526335; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `surface-unchanged`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/45737950253)). Source: upstream commit `24e1fc7b12ea7ce9d390925dac602ba961997824`, whose v497 wasm is this `:code`. The parity pin is unchanged.

### Testnet runtime 496 recorded automatically

- Testnet finalized spec 496 (`:code` `0x4f1a385d22c3e4aa8d04dc717c1330964e24505e2c60aca257591532aecdeb08`) at block 8524767; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `surface-unchanged`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/45697970672)). Source: upstream commit `a8db66106167f12de261dbad7efccd4556c097e1`, whose v496 prerelease wasm is this `:code`. The parity pin is unchanged.

### Finney runtime 495

- Pin the Finney SDK surface to upstream v495 at `e536e6bf4`. Verify the
  finalized code hash and V15 and V16 metadata on four endpoints and match
  the code hash to the released WASM. The metadata drift is additive.
- Select the single-hotkey root-claim admission limit from the pinned
  runtime. From spec 495, count queued dividend credits that open basket
  rows. For Null weight rows, apply the mechanism-specific cap after
  normalization, before building a plaintext or timelocked submission.
- Regenerate the runtime descriptors, catalogs, and authenticated root-claim
  fixtures. Remaining upstream hand ports are tracked in
  `parity/port_due.toml`.

### Testnet runtime 495 recorded automatically

- Testnet finalized spec 495 (`:code` `0x7f4f60f27f1cbdb92a8413d8280217789229f54189e48a501ada2d25f4c7edf7`) at block 8516370; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `additive`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/45440871330)). No upstream source is recorded: upstream has published no v495 release. The parity pin is unchanged.

- Require `url` 2.5.9 or later to address [RUSTSEC-2026-0592](https://rustsec.org/advisories/RUSTSEC-2026-0592.html).

### Finney runtime 494

- The parity pin advances to v494 at upstream commit `a68c6e8c65411a842fbf69269dc385aa13041391`. Four public RPCs agreed on the finalized runtime and V15/V16 metadata at block 9,570,771. The release wasm matched the on-chain code.
- The runtime increments the transaction version from 1 to 2. The client rejects a prepared 493 signature after the upgrade before making a submission RPC. Prepare and sign new payloads on the current runtime. Use the original transaction hash to reconcile unresolved submissions.
- The SDK weight intents accept a delegated validator hotkey after checking the current delegate for the subnet and mechanism. Timelocked commits use the validator's hotkey. The mechanism-zero reveal keeps its existing call for self-submission.
- The porting report lists 33 remaining source entries in `parity/port_due.toml`. The SDK uses core v490 and reports an empty validation range.

### Testnet runtime 494 recorded automatically

- Testnet finalized spec 494 (`:code` `0x1735bc231789bead3ab3edfa583f3c9a95aaf7643adcc906ea224a7761a303ca`) at block 8508571; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `breaking`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/45197716366)). No upstream source is recorded: upstream has published no v494 release. The parity pin is unchanged.

### Finney runtime 493

- Finney finalized spec 493. The parity pin advances from v492 to v493 at upstream commit `8b407e40988ea7a251abb6dbc07a9ab7d602b740`. Three public endpoints agreed on the candidate block, runtime code and V15/V16 metadata at height 9,549,692. The release wasm matched the on-chain code.
- A Gamma deposit's hotkey now signs a fee-free spend to one registered service. Use `rtao gamma spend --netuid N --service-hotkey ADDRESS --amount AMOUNT`. Mint and service registration no longer accept a spender. The old set-spender operation has been removed. Partial spends and moves use the chain's 0.1 Gamma minimum. The `GammaSpend` proxy variant retains its codec index and denies all calls.
- The `gamma_spent` read returns a hotkey’s cumulative payments to one service on a subnet as an exact decimal string. At a finalized block, an unused combination returns `"0"`.
- The metadata comparison found five breaking call changes. The transaction version remains 1. The signing envelope and core sources are unchanged. The compatibility report records the pin separately from validation and oracle coverage.

### Testnet runtime 493 recorded automatically

- Testnet finalized spec 493 (`:code` `0x51adea39b16a2b9d60b58d430246d49312f1111b74607edc1166e47a73de4591`) at block 8487872; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `breaking`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/44786356910)). Source: upstream commit `8b407e40988ea7a251abb6dbc07a9ab7d602b740`, whose v493 wasm is this `:code`. The parity pin is unchanged.

### Finney runtime 492 adopted automatically

- The parity pin moves from spec 491 to v492 (`541a50d38764acdce23578bd8ba54f80156ffb2a`, pinned as `v492`), the runtime Finney finalized at block 9542901 with `:code` `0x22786f72f280dc968f38a10627c085eaf3ea530dd3a1621a4776882851ac3d8e`.
- Live evidence: 4 public endpoints agree at the pinned block on genesis, spec, the `:code` hash (and the BLAKE2b-256 of its bytes) and the V15/V16 metadata digests; release wasm: matches.
- Metadata drift 491 -> 492: `surface-unchanged`. Code generation, extracted tables and catalogs are regenerated from the pinned sources; watched sources changed: 2, of which 0 were reconciled automatically and 2 re-derived and checked. 11 hand port(s) remain due and are listed in `parity/port_due.toml` (`sdk/python/bittensor/cli/commands/proxy.py`, `sdk/python/bittensor/cli/commands/subnets.py`, `sdk/python/bittensor/cli/commands/wallet.py`, `sdk/python/bittensor/cli/context.py`, `sdk/python/bittensor/cli/globals.py`, `sdk/python/bittensor/cli/main.py`, `sdk/python/bittensor/cli/multisig_helpers.py`, `sdk/python/bittensor/cli/root_helpers.py`, `sdk/python/bittensor/cli/stake_exit.py`, `sdk/python/bittensor/cli/stake_picker.py`, `sdk/python/bittensor/intents/proxy.py`); strict parity names them until they are ported and blessed.
- Core and its patch are unchanged.
- Checked by the hosted runtime-adopt workflow ([run](https://github.com/sam0x17/rtao/actions/runs/44604652300)): pin source identity, live evidence, imports, extraction, regeneration, compatibility, probe pins, drift, parity, formatting, a workspace build, the runtime, reads, intents and client tests, and live reads with the built CLI. No oracle comparison, localnet e2e or image execution; the validated range is unchanged.

### Testnet runtime 492 recorded automatically

- Testnet finalized spec 492 (`:code` `0x22786f72f280dc968f38a10627c085eaf3ea530dd3a1621a4776882851ac3d8e`) at block 8475271; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `surface-unchanged`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/44423431350)). No upstream source is recorded: upstream has published no v492 release. The parity pin is unchanged.

### Finney runtime 491 adopted automatically

- The parity pin moves from spec 490 to v491 (`be3a11b1a5300bb58d6fbad3c629e4a926bb2f44`, pinned as `v491`), the runtime Finney finalized at block 9524430 with `:code` `0x4201278656a17aff924ca24123c8e5866d569a84a7150bb0372bc7078fc6173c`.
- Live evidence: 4 public endpoints agree at the pinned block on genesis, spec, the `:code` hash (and the BLAKE2b-256 of its bytes) and the V15/V16 metadata digests; release wasm: matches.
- Metadata drift 490 -> 491: `breaking`. Breaking shapes, regenerated: `storage/SubtensorModule/DecayingOwnerLock`, `storage/SubtensorModule/OwnerLock`. Code generation, extracted tables and catalogs are regenerated from the pinned sources; watched sources changed: 65, of which 0 were reconciled automatically and 9 re-derived and checked. 28 hand port(s) remain due and are listed in `parity/port_due.toml` (`pallets/subtensor/src/utils/misc.rs`, `sdk/bittensor-core-py/pyproject.toml`, `sdk/python/bittensor/cli/commands/proxy.py`, `sdk/python/bittensor/cli/commands/subnet_emission.py`, `sdk/python/bittensor/cli/commands/subnets.py`, `sdk/python/bittensor/cli/commands/wallet.py`, `sdk/python/bittensor/cli/context.py`, `sdk/python/bittensor/cli/globals.py`, `sdk/python/bittensor/cli/main.py`, `sdk/python/bittensor/cli/multisig_helpers.py`, `sdk/python/bittensor/cli/output.py`, `sdk/python/bittensor/cli/root_helpers.py`, `sdk/python/bittensor/cli/stake_exit.py`, `sdk/python/bittensor/cli/stake_picker.py`, `sdk/python/bittensor/cli/tx.py`, `sdk/python/bittensor/emission_weights.py`, `sdk/python/bittensor/intents/__init__.py`, `sdk/python/bittensor/intents/batch.py`, `sdk/python/bittensor/intents/coldkey.py`, `sdk/python/bittensor/intents/emission_weights.py`, `sdk/python/bittensor/intents/proxy.py`, `sdk/python/bittensor/intents/root.py`, `sdk/python/bittensor/namespaces.pyi`, `sdk/python/bittensor/reads/accounts.py`, `sdk/python/bittensor/reads/hyperparameters.py`, `sdk/python/bittensor/reads/locks.py`, `sdk/python/bittensor/reads/subnets.py`, `sdk/python/tests/unit/test_emission_weights.py`); strict parity names them until they are ported and blessed.
- Core and its patch are unchanged.
- Checked by the hosted runtime-adopt workflow ([run](https://github.com/sam0x17/rtao/actions/runs/44031502234)): pin source identity, live evidence, imports, extraction, regeneration, compatibility, probe pins, drift, parity, formatting, a workspace build, the runtime, reads, intents and client tests, and live reads with the built CLI. No oracle comparison, localnet e2e or image execution; the validated range is unchanged.

### Coldkey swap policy snapshot on runtime 491 (D-204)

- Fixed: `coldkey_swap_announcement` reads the V2 policy snapshot when the catalog and queried runtime provide it. All three storage reads use one pinned block. The result distinguishes an older catalog without the field, a legacy announcement without a snapshot, and an explicit `false` or `true` policy.

### Remaining test inventory follows the catalog (D-202)

- Fixed: the transaction tool manifest and read coverage tests follow the generated catalog counts.

### Keep mapped test identities during adoption (D-203)

- Fixed: the parity export, divergence and e2e mappings keep their existing test identities while catalog coverage assertions follow generated inventory.

### Sample fixtures follow the pinned upstream tree (D-201)

- Fixed: read and CLI sample tests check their generated table's source blob against the authenticated upstream tree instead of a 490-only SHA. The tests still require exact registry coverage and run implemented samples through native dispatch.

### Intent fixtures follow catalog names (D-200)

- Fixed: test fixtures bind intent specs by name in constant expressions. Adding intents during runtime adoption no longer changes the identities used by transaction, neuron and CLI tests.

### Canceled runtime adoption runs (D-199)

- Fixed: canceling an adoption candidate no longer reports a missing evidence artifact as a new runtime failure or overwrites the existing failure issue.

### Adoption tests and fixture locks (D-198)

- Fixed: intent tests account for generated `from_hotkey` and JSON gamma defaults, distinguish a tool's `op` tag from typed announcement arguments, and cover the generated catalog and sample plans without freezing 490's intent and read counts. The registry and typed checks still reject supplied saved-announcement pins.
- Fixed: fuzz, TLS and validator probe fixture lockfiles use the workspace's 0.1.2 crate versions for locked checks.

### Proxy defaults and announcement pins during adoption (D-197)

- Fixed: proxy test constructors use generated defaults across the 491 field additions. `add_proxy` honors the new explicit hotkey/coldkey selection, including `false`, and its warning follows the selected signer. Saved-announcement bytes, hashes, runtime versions and semantics are explicitly refused until their hand port is complete, including empty or zero-valued pins. They cannot be silently discarded while rebuilding a call. Adoption now runs every intent feature's tests.

### Emission slot edits across runtime adoption (D-196)

- Fixed: the CLI uses generated defaults when constructing emission-weight intents. When the catalog selects runtime 491's full-split call, slot edits include all five weights and preserve every existing gamma target/share from one pinned snapshot. Encoding still uses strict live-metadata checks. New gamma-edit inputs are rejected explicitly until their hand port is complete; they are never silently ignored. The 490 catalog retains its existing sparse-call behavior.

### JSON intent defaults during runtime adoption (D-195)

- Fixed: generated `serde_json::Value` defaults convert the extractor's dictionary and tuple representations to JSON values before emitting Rust. Runtime 491's empty `gamma` dictionary now becomes an empty JSON object. The independent parity checker accepts the literal JSON parser expression and compares its decoded value against the source container representation, including dictionary keys/order and nested values. The authenticated catalog representation is retained; unsupported containers, non-string dictionary keys and duplicate keys require review.

## 0.1.2 - 2026-11-16

### New environment names during runtime adoption (D-194)

- Fixed: runtime adoption records newly extracted upstream environment names as explicit pending parity work, including their authenticated source spans and read semantics. New names no longer stop adoption at extraction. Existing decisions remain validated, vanished names still fail, and strict parity still refuses pending behavior. Normal `extract` and `extract --check` retain exact inventory coverage.

### Subnet convictions on runtime 491 (D-193)

- Fixed ahead of Finney's upgrade: `subnet_convictions` reads `OwnerLock` and `DecayingOwnerLock` only where the queried block's runtime has them. Runtime 491, active on testnet, removes both maps and keeps the subnet owner's locks in the owner hotkey's own `HotkeyLock` and `DecayingHotkeyLock` rows, which the read now rolls forward as owner locks, as upstream's Python does. Before this, rtao-reads failed to compile against 491 metadata. Results on 490 blocks are unchanged.

### Testnet runtime 491 recorded automatically

- Testnet finalized spec 491 (`:code` `0x4201278656a17aff924ca24123c8e5866d569a84a7150bb0372bc7078fc6173c`) at block 8459072; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `breaking`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/43921725109)). Source: upstream commit `be3a11b1a5300bb58d6fbad3c629e4a926bb2f44`, whose v491 prerelease wasm is this `:code`. The parity pin is unchanged.

### Rust 1.100 toolchain; dependencies only the features that use them pull in (D-191)

- The development toolchain is Rust 1.100.0. The MSRV stays 1.90 and the subnet template keeps 1.90.0. The macOS release lane needs Rust 1.100.0 installed; the checksum-pinned Intel standard library follows it.
- Changed: `rtao-neuron` depends on `rtao-intents`, `rtao-tx` and `rtao-signer` only with `validator`, `miner` or `owner`, and on `rtao-btauth` only with `validator` or `miner`. Built without a role, it no longer compiles them. No public item changes.
- Changed: `rtao-intents` depends on `rtao-reads` only with `emission_weights` or `gamma`, the two features that use it.
- Changed: `rtao-transport-quic` depends on `tokio-util` only with `server`.
- Changed: the `rtao` facade depends on `rtao-jsonrpc` only with `prometheus`, which turns on its metrics. A build with neither `prometheus` nor a client feature no longer compiles the transport.
- Changed: `rtao-cli` depends on `rpassword` only off Unix. Unix builds read hidden input with their own terminal code and never called it.
- Removed: `rtao-signer`'s optional `tokio-util` (feature `vault`), which nothing used, and the unused test dependencies `http-body-util` and `tower` (`rtao-signer`) and `rcgen` and `tokio-rustls` (`rtao-evm`).

### Single-feature builds and Cargo's unused-dependency lint (D-192)

- Fixed: `rtao-intents` built with only `gamma` or only `limit_orders` failed to compile (their generated intents call a helper whose feature list left them out). Each feature of `rtao` and `rtao-intents` now builds on its own, as the CI features job checks.
- The `rtao` features `ledger`, `vault`, `extension`, `keychain`, `redis` and `subxt` only turn on a feature of a dependency; built without the feature that re-exports it, Cargo 1.100 reported that dependency unused. The facade now marks it as intended. Dependencies and resolved features are unchanged.

## 0.1.1 - 2026-11-12

### `cargo install rtao` installs the CLI (D-190)

- Changed: the `rtao` crate ships the `rtao` binary. `cargo install --locked rtao` installs it with no flags, because the new `cli` feature, which builds the binary, is a default. `cargo install --locked rtao --features ledger,vault,extension,evm` adds those backends: the facade's `ledger`, `vault`, `extension`, `evm`, `pow-gpu` and `remote-signer` features also enable the CLI's.
- Changed: `rtao-cli` is the library behind the binary and has no binary of its own; the process entry point is `rtao_cli::entry::main`. It depends on the workspace crates directly instead of on the facade, so the facade can depend on it; its public API is unchanged. `rtao-cli` 0.1.0 is the last version that installs a binary: run `cargo uninstall rtao-cli` before `cargo install rtao` if you installed it.
- Library users: depend on `rtao` with `default-features = false` and name the features you use (the README, the book and the subnet template already do). With the default features a build also compiles the CLI and its dependencies (vendored OpenSSL, libsodium and secp256k1 C builds), although the library never links it. `full` does not include `cli`, and docs.rs builds without it.
- The release lanes build `-p rtao --bin rtao` and test `rtao-cli` and `rtao`; the archives still contain `rtao`. The subnet template installs the doctor from `rtao` (from `rtao-cli` when the resolved SDK is 0.1.0). The ten test files that run the binary moved from `rtao-cli` to `rtao`.

### Republished package checksums (D-183, D-184)

- `rtao-core` and `rtao-testkit` record the crates.io SHA256 of each `rtao-upstream-*` 0.490.0 package, so `rtao doctor` compares a workspace's `Cargo.lock` with them. 0.1.0 checked the versions only.

### Republished packages publish on every hourly run; tighter core-bump guard (D-189, repository maintenance)

- runtime-adopt's publication jobs no longer skip on runs that adopted nothing, so a failed or partial publication is retried on the next hourly run, and a skipped publication on main is reported as a failure.
- A version an earlier run published from an older commit (after a superseded record or a partial publication) is recorded on a later run once packaging that commit reproduces crates.io's archive, instead of stopping every run.
- A core bump's commit guard admits only the republished packages' manifests, without build scripts, git sources or paths outside the packages.

### Republished packages published automatically; template on crates.io (D-188, repository maintenance)

- The hourly runtime-adopt workflow publishes new `rtao-upstream-*` versions (after a core bump or a new core adaptation revision) in dependency order, records their checksums in `upstream.toml` `[publish]` after `cargo xtask forks verify-published`, and opens an issue proposing the next rtao release. Verification builds run without the crates.io token; the publishing job builds nothing and uploads only archives with the verified SHA256. It never publishes rtao crates. A failure commits nothing, opens an issue and alerts.
- A core bump now moves every republished package to the new core release, including one whose source did not change, and its commit guard admits the regenerated packages and the new exact versions.
- The subnet template depends on `rtao`, `rtao-testkit` and `rtao-runtime` `0.1` from crates.io; `ci/patch-source.sh` builds against an rtao checkout through `[patch.crates-io]`. Generated projects use Rust 1.90, which the published crates require.

## 0.1.0 - 2026-11-12

### Pair-budget test independent of wall time (D-187, repository maintenance)

- The rtao-neuron test that exhausts a shielded weight submission's pair budget no longer depends on host speed. It sets neither execution deadline, as rtao-tx's durable shield tests do. Before, it kept the default 30 s admission window, which covers all fourteen reseals, and failed on slower hosts (x86_64 under Rosetta). The SDK is unchanged.

### macOS release lane (D-186, repository maintenance)

- `cargo test -p rtao-cli` passes with default features: the four null-pruning tests that sign through the extension backend need the `extension` feature and run under `--all-features`. The hosted-only core-patch Git fixture in the `ci` nextest profile runs only on hosted Linux and elsewhere checks that its gate refuses. Two CLI tests write their scratch under `RTAO_TEMP_ROOT` or Cargo's target temporary directory rather than beside the checkout. The macOS and Linux release lanes run `cargo fetch --locked` before their checks, since `rtao doctor` reads offline Cargo metadata, and the macOS lane sets `RTAO_TEST_TMPDIR` under the task root and refuses an `RTAO_TEMP_ROOT` over 40 bytes (macOS Unix socket paths). The lock moves from the yanked `async-executor` 1.14.0 to 1.14.1. `docs/releases/crates-io.md` says that `rtao doctor` checks the republished packages' versions only in 0.1.0, which records no checksums.

### Republished package notices (D-185, repository maintenance)

- `rtao-upstream-core`'s `MODIFICATIONS` lists the five files rtao's reviewed core patch changes from the monorepo commit; generated manifests keep the original manifest's leading comment (the vendored `w3f-bls` notice) and `MODIFICATIONS` notes dropped comments and metadata and the upstream directories left out. The README and D-183 now say which crates.io polkadot-sdk releases differ from the monorepo's revision (`sp-externalities`, `sp-storage`, `sp-tracing`: `no_std` gating and derives only).

### Release notes for crates.io (D-184, repository maintenance)

- `cargo xtask release-notes` names the published crates and the republished core, includes only the released version's CHANGELOG section and refuses a body over GitHub's 125,000-character limit. `docs/releases/crates-io.md` is the publish checklist; the curated 0.1.0 notes cover every decision to D-185.

### The core graph republished on crates.io (D-183)

- Changed: rtao depends on `rtao-upstream-core`, `-hashed`, `-macros`, `-fips204`, `-w3f-bls` and `-tle` 0.490.0, republishes of the reviewed `bittensor-core` revision (rtao's core patch on v490) and the packages it took from Git, every source file byte for byte from those revisions, generated under `upstream/` by `cargo xtask forks`. Consumers need no `[patch]`: delete the `w3f-bls`, core-fork and `ruint` patches an earlier revision asked for.
- Changed: the minimum supported Rust is 1.90; `rtao-evm` requires crates.io `ruint` 1.20.1 or newer (RUSTSEC-2026-0220) and `patches/ruint` is gone.
- Changed: `rtao doctor` checks that a workspace locks the republished core and BLS fork at the versions (and crates.io checksums) its rtao-core records, and builds no other BLS implementation; `rtao_core::dependency_policy` checks `rtao-upstream-w3f-bls` and gains `BLS_PACKAGE`, `CORE_PACKAGE` and `CRATES_IO`; `rtao_core::UPSTREAM_CORE_VERSION` and `UPSTREAM_BLS_VERSION` name the versions.
- Added: `cargo xtask forks check|write|refresh|verify-packaged|verify-published|order` and `cargo xtask crate-inputs [--check]`. Crates that read workspace files at build time carry copies, so every crate packages and verifies on its own.

### Transport crate renamed `rtao-jsonrpc` (D-182)

- Breaking: the JSON-RPC transport crate is `rtao-jsonrpc` (`use rtao_jsonrpc::...`); `rtao-rpc` is not published. Its metric names (`rtao_rpc_*`) are unchanged.

### crates.io packaging prep (D-181, repository maintenance)

- Workspace path dependencies carry their versions, and dev-dependencies on workspace crates are path-only, so `cargo publish` writes registry requirements and strips the dev-dependency cycles.
- Every crate ships copies of the root `LICENSE-MIT`, `LICENSE-APACHE` and `NOTICE` (an xtask test keeps them equal), and sets `documentation`, `readme` and its docs.rs target.
- READMEs carry crates.io, docs.rs and licence badges. The root README and the book lead with the crates.io dependency and `cargo install --locked rtao-cli`, keeping Git for unreleased commits, and name the current `v490` pin.
- `docs/releases/crates-io.md` lists the publish order, the commands and the blockers left before the first publish: the Git dependencies, the `ruint` patch and files read from outside a crate.

### v490 hand ports: external ECDSA signatures (D-180)

- External signers with ECDSA (secp256k1) accounts can sign rtao-prepared transactions, as in Python v490. The account is `blake2_256` of the compressed public key (`rtao_core::keys::account_id_from_ecdsa_public`). Prepare with `Client::prepare_public_as(call, account, SignatureScheme::Ecdsa, &opts)` (or `Executor::prepare_call_as`); the 17-field unsigned JSON carries `crypto_type` 2 and imports. Read the signer's reply with `ExternalSignature::normalize`/`normalize_hex` (65 bytes raw, or 66 with the variant byte), then attach or submit it with `Client::attach_external_signature`/`submit_external_signature` (or `Executor::submit_external_signature`, `SyncClient::submit_external_signature`).
- Additive types: `rtao_primitives::SignatureScheme`, `rtao_signer::{EcdsaSignature, ExternalSignature}`, `UnsignedExtrinsic::signature_scheme`. `MultiSignature`, `CryptoType` and the existing methods are unchanged. `UnsignedExtrinsic::crypto_type()` reports `Sr25519` for an ECDSA transaction, which no classical signature satisfies.
- ECDSA signatures are verified before they are attached, as the runtime verifies them (secp256k1 public-key recovery over the BLAKE2b-256 of the payload). A signature for another account, payload or scheme is refused without broadcasting. rtao-signer now depends on `k256`.
- `_transport/extrinsics.py`, the last of issue #17's 20 sources, is blessed, and the new `test_normalize_signature.py` is classified.

### v490 hand ports: the core's strict verifier, password codec and ECDSA key helpers (D-179)

- `rtao_core::keys::verify_strict` and `rtao_core::keyfile_env` are now the core's own (v490 shipped rtao's PR-U10). rtao's staged copies in `rtao-core-ext` are removed (`rtao_core_ext::verify_strict` and `rtao_core_ext::keyfile_env` no longer exist; use the `rtao_core` paths). One behavior difference: `verify_strict` with a hashed crypto code (4 or 6) now verifies the core's hashed message envelope instead of returning an error, as Python's `sp_core.verify_strict` does. Ed25519 and Sr25519 behavior is unchanged, and so is btauth's strict policy, which refuses hashed senders.
- `rtao_core::keys` re-exports `CRYPTO_ECDSA`, `ECDSA_PUBLIC_KEY_LEN`, `ED25519_SIGNATURE_LEN`, `SR25519_SIGNATURE_LEN`, `ECDSA_SIGNATURE_LEN`, `account_id_from_ecdsa_public` and `ss58_from_ecdsa_public`.
- The nine core-derived sources of issue #17 are blessed (the core's `Cargo.toml`, `keyfiles/mod.rs`, `keys/mod.rs` and `lib.rs`, the binding's `pyproject.toml` and `keys.rs`, `sp_core.py`, `test_sp_core_keypair.py` and `test_sp_core_parity.py`), and the four new upstream rows are classified.

### v490 hand ports: gamma emission shares (D-178)

- Subnet emission weights count the subnet's gamma shares (runtime 490 `SubtensorModule.SubnetGammaEmission`): `rtao_primitives::emission_weights::Rules` has a public `gamma_share` field (source-breaking for struct literals without `..Default::default()`), with `and_gamma` and `renormalize_with_gamma`; `rtao_reads::reads::subnets::gamma_emission_share` and `SubnetEmissionWeights::gamma_share` read them; `SetSubnetEmissionWeights` and `rtao subnets emission show/set/set-value/increase/decrease` include them in the sum and the preview. Help text says the other slots fill the rest.
- A new gamma deposit is blocked only when its hotkey belongs to another coldkey; an unassociated hotkey is allowed (runtime 490). `ViewExt::storage_exists` tells a stored default from a missing key.
- `AdminUtils.sudo_set_subnet_emission_weights_v2` and `sudo_set_subnet_gamma_emission_whitelisted` are available as generated calls (raw-only, as in Python).
- Tests: `rtao_testkit::FakeState::default()` serves the pinned Finney metadata (now v490) and `rtao_testkit::fixtures::pinned_finney_metadata`/`pinned_finney_runtime` expose it. The three test failures on `main` after the 490 adoption (rtao-tx and rtao-catalog error counts, rtao-neuron validator surface) follow the pin.
- 10 of issue #17's 20 sources are blessed: the emission weights and gamma sources, `_substrate.py`, `_transport/interface.py`, `pallets/admin-utils/src/lib.rs` and `eco-tests/src/mock.rs`; the new upstream `test_storage_exists.py` is classified and blessed.

### Post-quantum and hashed accounts first class, with btcli's defaults (D-170 to D-177)

- **Behaviour change:** `Executor::new` routes account registration through MEV Shield by default when the network offers it (Python's `shielded=None`, D-170), superseding the opt-in `with_auto_shield(true)` of D-140. This covers `HashedAccounts.register`, `register_derived` and `register_derived_sponsored`, `Proxy.create_protected_pure` and `Utility.as_protected_derivative`, also inside wrappers and batches. Without an active Shield key the registration is planned unshielded with Python's warning. `with_auto_shield(false)` opts out (Python's `shielded=False`) and is now also on the facade's `rtao::Executor`. The blocking facade and `Multisig::approve` follow; the blocking facade opts out with `SyncClient::set_auto_shield(false)` (read back with `auto_shield()`). The CLI still decides the route at review.
- New keys keep btcli's defaults: sr25519, standard mode (D-170).
- Weights and null-pruning wrappers now forward a hashed or post-quantum signer's authority and descriptors (D-171). Before, they made such hotkeys and owners unable to sign, and fee probes priced a 64-byte signature. The null-pruning review binding also guards the authorization path: same call, spec version, transaction version and genesis.
- `SignedClient` signs with a hashed SR/ED hotkey once `prepare_hashed(generation)` binds it to a finalized generation of at least one (D-171). New: `prepare_hashed`, `unprepare_hashed`, `hashed_generation`, `ready`, `signer`. Validators and miners read that generation at startup and on every finalized block. While generation zero is unretired, requests are refused with an explicit message and `rtao_http_signer_ready` is 0; nothing is submitted for it. Post-quantum HTTP signing stays refused, as upstream.
- **Behaviour change:** `MinerRuntime` trusts sender schemes from finalized chain state by default, through `rtao_neuron::FinalizedRegistrySchemes` (D-172, superseding D-153 (2)'s `DeclaredClassical`).
  - A metagraph hotkey with a `HashedAccounts` record must sign with its hashed scheme.
  - An unhashed hotkey is taken to be Sr25519.
  - A post-quantum hotkey, or any sender outside the metagraph, is refused.
  - Migration for Ed25519 classical validators: admit them with `with_trusted_senders(TrustedSchemes::new([(ss58, 0)])?)`, or restore the old policy with `with_sender_schemes(Arc::new(DeclaredClassical))`.
- **Behaviour change:** `rtao_wallet::verify_message` is deprecated and no longer assumes Sr25519 for a bare SS58 address. Such an address now returns false; Python v488 and later raise. A receiving address verifies under its descriptor's scheme. Use `verify_message_as` with the sender's trusted crypto type (D-173).
- `Wallet::sign_message_at(message, role, hashed_generation)` signs with a hashed SR/ED key at a finalized generation of at least one (Python `sign_message(..., hashed_generation=)`). `sign_message` refuses a hashed key with Python's message (D-173).
- Post-quantum HTTP authentication, post-quantum message signing and external signers for hashed or post-quantum keys stay refused with Python's text. Upstream defines none of them (D-174).
- **Behaviour change (CLI):** `wallet new-hotkey` for a key that registers defaults its registration payer to the wallet's own coldkey. `wallet create` and `new-coldkey` prompt for the payer instead of requiring `--registration-payer` (D-175).
- `rtao evm pubkey` accepts a complete receiving address (D-175).
- Epistula signing, the Synapse `Dendrite` and the QUIC handshake refuse a hashed or post-quantum hotkey up front, with a message saying these classical-only protocols do not support it. Before, the refusal came at the first raw signature (D-176).
- Multisig funding checks price a hashed or post-quantum approver's proof instead of a 64-byte signature (`FundsRequest::descriptor`; `Multisig::approve` passes it). Source-breaking: `FundsRequest` literals need `descriptor` (D-177).

### Core bumped from v488 to v490 (D-127, D-136)

- `bittensor-core` and its companions move from v488 to v490, the parity pin's core (`b3:c272a5b95e518b396708eecd865a660470682638280e85f7823c496fb5f3be3b`); `[parity] core_fingerprint` is gone. The reviewed core patch is carried onto v490 (fork revision `d7fd8762625a93b9837cde28d496b0819a976f0e`), and every downstream `[patch]` line names v490: applications that copy rtao's patch set must update theirs.
- The parity pin (v490) and the runtime are unchanged. 20 hand port(s) remain listed in `parity/port_due.toml`.
- Checked by the hosted runtime-adopt workflow ([run](https://github.com/sam0x17/rtao/actions/runs/42930134628)): pin provenance and live evidence for the pinned runtime, the core patch's review identity, Ed25519 erasure check and patched/unpatched API probes, the lock, imports, the core surface, extraction, regeneration, compatibility, parity, formatting, a workspace build, the core, runtime, reads, intents, client, signer and wallet tests, and live reads with the built CLI. No oracle comparison, localnet e2e or image execution.

### Finney runtime 490 adopted automatically

- The parity pin moves from spec 488 to v490 (`d967d13588834f4f5aaa8ef4c8fc1a865d581462`, pinned as `v490`), the runtime Finney finalized at block 9478866 with `:code` `0x32a16fe6163e49ae26ade2413e80b14d641c56ab4d3246d4d39013b688369d54`.
- Live evidence: 4 public endpoints agree at the pinned block on genesis, spec, the `:code` hash (and the BLAKE2b-256 of its bytes) and the V15/V16 metadata digests; release wasm: matches.
- Metadata drift 488 -> 490: `additive`. Code generation, extracted tables and catalogs are regenerated from the pinned sources; watched sources changed: 41, of which 0 were reconciled automatically and 13 re-derived and checked. 20 hand port(s) remain due and are listed in `parity/port_due.toml` (`eco-tests/src/mock.rs`, `pallets/admin-utils/src/lib.rs`, `sdk/bittensor-core-py/pyproject.toml`, `sdk/bittensor-core-py/src/keys.rs`, `sdk/bittensor-core/Cargo.toml`, `sdk/bittensor-core/src/keyfiles/mod.rs`, `sdk/bittensor-core/src/keys/mod.rs`, `sdk/bittensor-core/src/lib.rs`, `sdk/python/bittensor/_substrate.py`, `sdk/python/bittensor/_transport/extrinsics.py`, `sdk/python/bittensor/_transport/interface.py`, `sdk/python/bittensor/cli/commands/subnet_emission.py`, `sdk/python/bittensor/emission_weights.py`, `sdk/python/bittensor/intents/emission_weights.py`, `sdk/python/bittensor/intents/gamma.py`, `sdk/python/bittensor/reads/subnets.py`, `sdk/python/bittensor/sp_core.py`, `sdk/python/tests/unit/test_emission_weights.py`, `sdk/python/tests/unit/test_sp_core_keypair.py`, `sdk/python/tests/unit/test_sp_core_parity.py`); strict parity names them until they are ported and blessed.
- The core's inputs differ at v490; the core stays at v488 and its bump is due (`[parity] core_fingerprint`, D-127).
- Checked by the hosted runtime-adopt workflow ([run](https://github.com/sam0x17/rtao/actions/runs/42916062960)): pin source identity, live evidence, imports, extraction, regeneration, compatibility, probe pins, drift, parity, formatting, a workspace build, the runtime, reads, intents and client tests, and live reads with the built CLI. No oracle comparison, localnet e2e or image execution; the validated range is unchanged.

### Testnet runtime 490 recorded automatically

- Testnet finalized spec 490 (`:code` `0x32a16fe6163e49ae26ade2413e80b14d641c56ab4d3246d4d39013b688369d54`) at block 8416678; its V15/V16 metadata is indexed under `vendor/metadata/testnet/` (drift against the previous testnet row: `additive`) and the probe pins are regenerated ([run](https://github.com/sam0x17/rtao/actions/runs/42895343113)). Source: upstream commit `d967d13588834f4f5aaa8ef4c8fc1a865d581462`, whose v490 prerelease wasm is this `:code`. The parity pin is unchanged.

### Core patch prepared for v490 (D-169, repository maintenance)

- Upstream v490 already ships the hashed-account Ed25519 wipe that rtao's v488 adaptation added (RaoFoundation/subtensor#3317), so the core patch for v490 carries only the combined Ledger/erasure patch and the mnemonic-seed wipe. Fork branch `rtao-core-patch/v490` (`d7fd8762625a93b9837cde28d496b0819a976f0e`) is published and recorded as the v490 adaptation in `upstream.toml`; the core moves when the core bump runs. No check changes.
- `fuzz/`, `ci/tls-two-providers/` and `ci/validator/probe/` lock the v490 core (`cargo update -p bittensor-core -p subtensor-macros -p w3f-bls -p fips204 -p subtensor-hashed`; only the source revisions move), matching the manifests the core bump rewrote.

### Runtime adoption fix (D-168, repository maintenance)

- A scheduled runtime-adopt run that queued behind the dispatched Finney 490 adoption started after that adoption landed, re-ran it on its older checkout, failed, opened a failure issue and alert for the adopted runtime and closed the hand-port issue from that checkout's empty list. A run whose ref has since moved now decides again against the ref's present pins: when they no longer call for its action it is skipped (or its failure goes unreported) as superseded, and it leaves the hand-port issue alone. An unrelated commit changes nothing.

### Runtime adoption fix (D-167, repository maintenance)

- A scheduled runtime-adopt run could never pass stage parity: `parity check` took the shrink-only baseline from the event's `before` SHA, which a `schedule` event does not carry, so the hourly run failed with "CI event lacks a string parity baseline" (run 42917551022) where a dispatched run passed. A scheduled run now checks its selected commit against that commit's first parent, as a dispatch does, with the same checks.

### Runtime adoption fix (D-166, repository maintenance)

- The second Finney 490 adoption passed every check and then refused its own commit: the commit guard treated the vendored copy of upstream's `sdk/bittensor-core/Cargo.toml` as a workspace manifest. Vendored upstream sources (pinned artifacts verified byte for byte) are now outside the guard; every other manifest and tooling path stays refused.

### Runtime adoption fix (D-165, repository maintenance)

- The dispatched Finney 490 adoption failed at stage tests: `rtao-runtime`'s surface tests compared the regenerated surface with the 488 metadata by literal path. Tests that compare the generated surface with metadata now read the pinned Finney codegen input from `upstream.toml`, so an adoption moves them with the pin.

### Runtime adoption fix (D-164, repository maintenance)

- The Finney 490 adoption failed at stage provenance because upstream had not yet published the `subtensor-localnet:v490` image (it is built only after upstream's mainnet mirror moves). `pin --parity vN` now pins the image of the release's own commit (`:sha-<commit>`, by digest) until `:vN` exists, and `pin --check` accepts either tag for a released pin. Release provenance and the finalized `:code` check are unchanged.

### Runtime adoption fix (D-162, repository maintenance)

- Testnet recording failed at stage probe for a testnet runtime ahead of Finney (spec 489): the probe pins required a source commit that `drift --apply` records only for the parity runtime. Such a runtime now carries upstream's commit (and the tag of a final release) only when release `vN`'s wasm is exactly its finalized `:code` and the tag, srtool digest, release record and runtime source agree; otherwise it is recorded without one, and the probe pins require a commit only on the parity pin's network.

### Core bumped from v478 to v488 (D-127, D-136)

- `bittensor-core` and its companions move from v478 to v488, the parity pin's core (`b3:3936452e140b597df13a0ab4cc6a7d08b5ac605fe8ccfaf858ee017db97dd730`); `[parity] core_fingerprint` is gone. The reviewed core patch is carried onto v488 (fork revision `cd1a2e6ae41bf558eef8e21d00348c5a65e77d33`), and every downstream `[patch]` line names v488: applications that copy rtao's patch set must update theirs.
- The parity pin (v488) and the runtime are unchanged. 81 hand port(s) remain listed in `parity/port_due.toml`.
- Checked by the hosted runtime-adopt workflow ([run](https://github.com/sam0x17/rtao/actions/runs/42502998044)): pin provenance and live evidence for the pinned runtime, the core patch's review identity, Ed25519 erasure check and patched/unpatched API probes, the lock, imports, the core surface, extraction, regeneration, compatibility, parity, formatting, a workspace build, the core, runtime, reads, intents, client, signer and wallet tests, and live reads with the built CLI. No oracle comparison, localnet e2e or image execution.

### Since `snapshot-2026-11-09.1`

Not a versioned release. Each item links to its section below.

- CLI account flags accept receiving addresses: payment destinations keep them so execution guards the recipient, identity flags use the account, and local hashed or post-quantum keys resolve to their receiving address (D-157). **Migration:** `root claim` and `root move` refuse a coldkey no local signer holds.
- EVM commands resolve receiving addresses to native accounts only after a finalized registration check on the selected network, and report the runtime's native mapping instead of the legacy mirror (D-158).
- Account registrations are submitted MEV-shielded by default and reviews of shielded submissions quote both fees; Polkadot Vault signs Ed25519 wallets with their scheme and refuses hashed keys; wallet show/list label the receiving address and its registration status (D-159).
- Shield receipts total the carrier and inner fees; Falcon keys recover from a private key; stateless post-quantum creators make safe pure proxies; the remaining v488 test rows are classified, and no hand port is due (D-160, D-161). **Migration:** `ShieldReport` has a new `fees` field, and a failed receipt without a fee event reports no fee instead of zero.

### CLI submission context and output (D-159)

#### rtao-cli

- An operation that registers an account is submitted MEV-shielded unless `--no-mev-shield` or the `mev_shield` config opts out, the shield is inactive, or free TAO cannot cover the carrier; a shielded review is planned and quoted as a Shield submission (inner and carrier fees).
- A local hashed or rotating post-quantum signer waits for finality.
- External signers refuse receiving addresses; Polkadot Vault refuses hashed and post-quantum wallets and signs an Ed25519 wallet as Ed25519 (`AppContext::external_signer_account`).
- `wallet show` and `wallet list` show a key's receiving address first, its Account ID (SS58) and what its registration status means for sharing, with one Type row per key; review cards and receipts render record lists (gamma spends) one row per record.
- Account option help names receiving addresses; gamma amounts take `--amount`; `--crypto-type`/`--type` without a value list the choices.

### Remaining v488 behaviors and tests (D-160, D-161)

#### rtao-client and rtao-tx

- A resolved Shield receipt's `fee` is the carrier's plus the inner's, with `shield_carrier_fee_rao` and `shield_inner_fee_rao` in the receipt data (`ShieldReport::fees`, `ShieldFees`); an inner that expired unincluded reports the carrier's fee and `ShieldInnerExpired`. An included failure without a fee event reports no fee (it reported zero).

#### rtao-intents

- A stateless post-quantum creator (fixed ML-DSA or Falcon) creates a safe pure proxy unless `account_mode` is given.

#### rtao-cli

- `wallet regen-coldkey/regen-hotkey --private-key` accepts the 32-byte private key of hashed and post-quantum keys (Falcon included) and 32 or 64 bytes for Ed25519.
- `wallet new-hotkey --type hashed` may be paid by its own wallet's coldkey.

#### Parity

- The 24 remaining v488 hand ports are blessed; `parity/port_due.toml` is gone (nothing is due). The 26 new v488 test rows name their covering Rust tests and the cases not ported.

### CLI account-identity flags and local receiving addresses (D-157)

#### rtao-cli

- `AppContext::resolve_account` and `resolve_target` reduce a receiving address to its account (`resolve_address` is kept as an alias and no longer refuses one); `resolve_target_text` keeps it. `books::account_of` and `AccountLookup::{coldkey_address, hotkey_address}` are new; `FsAccountLookup` returns a receiving address for a local key that needs registration, and refuses a companion without its descriptor.
- `root move --from/--to`, `root allocate --hotkey`, `stake set-auto --hotkey`, `gamma spend` and `wallet associate-hotkey` keep receiving addresses in their intents; the stake pickers offer and keep them. Identity flags (proxies, multisig members, reads, `root claim --hotkey`) use the account.
- **Migration:** `root claim` and `root move` select the position owner's signer as Python v488 does: the dispatch proxy, a saved multisig, the external signer's account (pass `--signer-address`) or a local wallet holding the owner's key, and otherwise refuse with `no local signing wallet matches the selected coldkey`.
- `multisig add` and `multisig show` report the group's quantum-resistant protection; `wallet list` derives a saved multisig only from its complete member set in its saved account mode and reports `account_mode`; multisig follow-up records carry `account_mode`.

### EVM commands with native receiving identities (D-158)

#### rtao-cli

- `evm send-to-ss58`, `evm stake add/remove` and state-changing `evm call` arguments resolve a receiving address only after its finalized registration on the selected network, and refuse one with `--rpc-url`; reads use its account.
- `evm balance` reports a registered alias's native receiving address (or the legacy mirror while hashed accounts are disabled) and omits the native route with `--rpc-url`; `evm stake show` refuses `--rpc-url` and reads the EVM key's runtime mapping (`coldkey_address` or `coldkey_mirror`).
- The precompile caller preview, the `registerNetwork` warning and `evm doctor`'s hint name the runtime-mapped native account instead of the legacy mirror.

### Since `snapshot-2026-11-08.6`

Not a versioned release. Each item links to its section below.

- `rtao wallet` creates, restores, shows and registers hashed and post-quantum keys; contacts accept receiving addresses; `rtao wallet verify` needs `--crypto-type` for a bare ss58 address (D-152).
- btauth verification takes each sender's signature scheme from trusted configuration, refusing unconfigured senders; hashed SR/ED hotkeys sign and verify (D-153). **Migration:** see below.
- `rtao wallet transfer` and other intent commands accept complete receiving addresses (the recipient is registered or checked in the same batch); `wallet show`/`list` report finalized registration (`--offline` skips it); `wallet sign` signs with hashed SR/ED keys; `evm mirror` and `evm deposit-address` follow registered aliases (D-156).
- `FundEvmKey` uses native EVM deposits on v488 runtimes; registered hashed EVM aliases resolve to their native account; multisig groups can register and check a permanent quantum-resistant authority; shielded multisig approvals check the complete fee (D-154).

### CLI receiving addresses, wallet registration status and message signing (D-156)

#### rtao-cli

- Intent account fields accept receiving addresses and keep them, so execution guards the recipient; raw call account arguments refuse them; other account-identity flags refuse them with a pointer to the SS58 account. `AppContext::resolve_address_text` is the text-preserving resolver.
- `wallet show` and `wallet list` take `--offline` and show each key's account type, signing scheme and, for keys that need registration, the receiving address and its finalized registration (`registered`, `unregistered`, `mismatch`, `unavailable`, `not_checked`).
- `wallet sign` signs with a hashed SR/ED key at its finalized generation (generation zero must be retired) and refuses post-quantum keys.
- `wallet transfer` and `wallet announce-coldkey-swap` take `--hashed-descriptor`.
- `wallet verify` takes `--type` with `--crypto-type` (standard or hashed).
- `evm mirror` reports a registered alias's native receiving address and refuses an unprotected one while hashed aliases are enabled; `evm deposit-address` reports direct credit or the claim route; `evm key list/show` label the legacy mirror; EVM routes refuse receiving addresses.
- `proxy book add --account-mode`; created pure proxies save their account mode and the restore hint names every field.

### EVM funding, multisig protection and approval obligations (D-154)

#### rtao-intents

- `FundEvmKey` builds `EVM.deposit` (the chain resolves the active alias) when the runtime supports it; its summary no longer names the legacy mirror, and on older runtimes with hashed accounts enabled it refuses instead of funding a mirror that a concurrent registration could redirect. New `evm::{resolve_evm_recipient, resolve_evm_deposit, resolve_evm_funding_recipient}`.
- `EvmWithdraw` checks that the coldkey's alias is its own and reports `nothing to claim: the legacy EVM mirror is empty`.
- Raw multisig execute/approve intents check only the opening deposit at build and carry `multisig_approvals`, so the executor checks fees against the actual outer signer.

#### rtao-tx

- `Multisig::{protection_status, protection_call, funding_call}`; `hashed::{compose_derivative, multisig_protection_status, multisig_protection_call, MultisigProtection}`.
- `FundsRequest` gains `shielded` (source-breaking for struct literals): shielded approvals quote the carrier fee, keep the existential deposit or freeze free and refuse when they cannot quote.
- `Multisig::approve` takes the registration Shield default behind the executor's auto-shield setting.

### HTTP authentication: trusted sender schemes and hashed hotkeys (D-141, D-153)

**Migration (behavior change).** A `rtao_btauth::Verifier` built with `Verifier::new` now refuses every request until it knows the sender's scheme: configure it with `configure_verifier` (sender SS58 to crypto code, from trusted configuration or a registry), pass `authenticate_expecting(.., Some(code))`, or opt into `with_sender_schemes(Arc::new(DeclaredClassical))`, which trusts a declared Sr25519/Ed25519 scheme (the previous behavior) and refuses hashed senders. Unconfigured senders that verified before are refused (`no trusted signature scheme configured for sender`). Miners (`MinerRuntime`) and the remote-signer server default to `DeclaredClassical`; `MinerRuntime::with_sender_schemes` admits hashed validator hotkeys.

#### rtao-btauth

- New: `SenderSchemes`, `TrustedSchemes`, `DeclaredClassical`, `Verifier::{with_sender_schemes, configure_verifier, clear_verifier, authenticate_expecting}`, `validate_trusted_crypto_type`, `CRYPTO_TYPE_NAMES`, `HashedHttpSigner` and `sign_hashed`. `Caller` gains `scheme` (source-breaking for struct literals). The crypto header accepts the v488 scheme names; post-quantum schemes are never trusted.
- `sign` refuses hashed and post-quantum signers.

#### rtao-signer

- `AuthoritySigner::sign_message` (default unsupported) and `KeypairAuthoritySigner::sign_message_at`: hashed SR/ED message signing at a finalized generation of at least one.

#### rtao

- New feature `http-auth`: `http_auth::{prepare_signer, PreparedHttpSigner}`.

#### rtao-neuron

- `MinerRuntime::with_sender_schemes`.


### CLI wallet and address surface for hashed and post-quantum keys (D-152)

#### rtao-cli

- `--crypto-type` accepts the v488 scheme names (`hashed`, `hashed-ed25519`, `mldsa65`, `ms`, `falcon512`, `hashed-falcon512`, `falcon1024`, `hashed-falcon1024`) and aliases; `--type`/`--hotkey-type` select `standard` or `hashed`; post-quantum phrases are 24 words.
- Creating a hashed key states the permanent registration reserve, asks for an explicit y/n answer (`--yes` does not approve; JSON, quiet, piped and `--dry-run` sessions refuse), unlocks the `--registration-payer` wallet and registers through MEV Shield after writing the keys. New: `rtao wallet register`.
- `regen-coldkeypub`/`regen-hotkeypub` take `--address` (alias `--ss58`): a receiving address restores a hashed companion; `--public-key` is needed only for a legacy ss58 address.
- `rtao wallet show` shows a registering key's receiving address as its primary address.
- Behavior change: `rtao wallet verify` refuses a bare ss58 address without `--crypto-type`, as Python v488; a receiving address carries its scheme.
- `rtao addr` contacts accept receiving addresses.

#### rtao-wallet

- New: `verify_message_as` (a trusted scheme, or a receiving address's own).

### Since `snapshot-2026-11-08.5`

Not a versioned release. Each item links to its section below.

- Payments and ownership changes to hashed and post-quantum receiving addresses register or check the recipient in the same atomic batch, and the executor refuses to sign a first registration without explicit sponsorship consent (`max_registration_deposit`, `on_registration_sponsorship`, `rtao --max-registration-deposit`) (D-148).
- Hashed and post-quantum signers pass through the ordinary `Signer` seam: `Client::submit` (journal included), Shield pairs and fee quotes sign and price them from chain-read authority, and the executor submits for them like any key (D-149).
- Wallets create, store and unlock hashed and post-quantum keys (`KeyScheme`, `Wallet::create_new_coldkey_as` and friends), and expose their public descriptors to registration guards and fee quotes (D-150).
- `Executor::register_wallet` registers a wallet's rotating keys through a required MEV Shield submission after explicit approval, and `Client::prepare_pq_call`, `sign_prepared_pq` and `Client::submit_pq_proof` sign post-quantum transactions offline (D-151).

### Wallet registration and offline post-quantum requests (D-151)

#### rtao-tx

- New `wallet_registration` module: `Executor::register_wallet`, `WalletRegistrationOptions`, `WalletRegistrationQuote`, `WalletRegistrationResult`, `WalletRegistrationError`, `registration_targets` and `registration_deposit_for`. New `TxError::WalletRegistration`.

#### rtao-client

- New: `PreparedPqExtrinsic` (Python's versioned request JSON), `Client::prepare_pq_call`, `sign_prepared_pq`, `Client::submit_pq_proof`, `MLDSA_REQUEST_FORMAT` and `PQ_REQUEST_FORMAT`.

#### rtao

- New: `SyncClient::{register_wallet, prepare_pq_call}`.


### Hashed and post-quantum wallets (D-150)

#### rtao-wallet

- New: `KeyScheme` and `Wallet::{create_new_coldkey_as, create_new_hotkey_as, regenerate_coldkey_as, regenerate_hotkey_as}`; post-quantum phrases are 24 words. New: `Wallet::{regenerate_coldkeypub_receiving, regenerate_hotkeypub_receiving}` (watch-only from a complete receiving address), `public_descriptor` and `local_descriptor`.
- An authority key's public companion keeps its descriptor; `PublicKeyInfo::authority` names its scheme (source-breaking for struct literals, as is `GeneratedKey::scheme`). Unlocking it yields a `KeypairAuthoritySigner` checked against the companion's account and descriptor.
- `HotkeyFile`, `ColdkeyFile`, `WalletRef` and `Wallet` implement `KeyView::{hotkey_descriptor, authority_descriptor, local_descriptor}`.

#### rtao-cli

- The CLI's wallet keys forward those hooks, so payments to the user's own hashed wallets register them and fee quotes price a hashed or post-quantum signer.


### Authority signers through the ordinary signing seam (D-149)

#### rtao-signer

- `Signer::authority()` (default `None`) exposes a hashed or post-quantum `AuthoritySigner`; `KeypairAuthoritySigner` now implements `Signer` (64-byte signing refuses) and so is a key source like any key. `KeyView::authority_descriptor` (default `None`) names a role's hashed or post-quantum public descriptor without unlocking.

#### rtao-primitives

- New: `AuthorityType::from_descriptor`.

#### rtao-client

- `Client::submit`, `submit_leased` (standard post-quantum only) and `submit_shielded` sign authority signers from chain-read authority: rotating accounts at their confirmed nonce with no pending transaction, Shield pairs from one finalized snapshot at `(n, g)` and `(n + 1, g + 1)`; every proof is verified before encoding. The submission journal records these submissions like any other.
- New: `ProbeSigner`, `Client::estimate_weight_as` and `Client::estimate_shielded_carrier_fee_as`, which price a placeholder proof of the signer's scheme.

#### rtao-tx

- The executor prices fee probes and the Shield carrier with the signing role's own scheme (`KeyView::authority_descriptor`), and submits authority signers through the client.


### Registration guards and sponsorship consent (D-148)

#### rtao-primitives

- `Ss58Address` accepts a `tao_`/`bth` receiving address, keeping its spelling and the descriptor it carries (`descriptor`, `is_receiving`); its `account` is the hashed or post-quantum account. New: `receiving::descriptor_account`.

#### rtao-signer

- `KeyView` gains `hotkey_descriptor` and `local_descriptor` (default `None`): public descriptors a wallet can supply so that an operation defaulting to its hotkey, or a payment to one of its own hashed keys, registers it. No wallet implements them yet.

#### rtao-tx

- New `hashed` module (Python `hashed.py`, write side): `with_recipient_registration` and its batch form `recipient_registration_calls`, `receiving_recipients`, `has_receiving_setup_inputs`, `atomic_calls`, `hashed_accounts_enabled`, `descriptor_registration_enabled`, `require_receiving_support`, the protected-account reads (`protected_account_kind`, `is_pq_required`, `quote_registration_deposit`, moved from rtao-intents) and `guarded_build`/`check_build_recipients`.
- The executor resolves receiving addresses at the call boundary under that guard. A first payment to a registered target (`transfer`, `transfer_all`, coldkey announcement and swap, `swap_hotkey`, the registrations) is `batch_all[check_registration_deposit, register, call]`; a registered recipient adds `check_registered`; an announced coldkey swap, PoW registration or announced proxy execution requires the finalized registration and stays direct; a stateless post-quantum recipient needs only the runtime's support. Wrapping a first registration in proxy, multisig or Sudo is refused, as is a first registration in a batch (batches carry check-only guards). An intent build that names a receiving address or a `hashed_descriptor` outside such a guard refuses. A later multisig round with recipient inputs rebuilds and must reproduce the approved bytes.
- New `sponsorship` module: `RegistrationSponsorship`, `SponsorshipConsent`, `SponsorshipRequired`, `registration_sponsorship_quote`, `authorize_registration_sponsorship`; `ExecuteOptions::{max_registration_deposit, on_registration_sponsorship}` and `TxError::RegistrationSponsorship`. Execution authorizes the composed call's reserve before any signer is resolved, on the plain and Shield routes.
- `IntentPreflight` gains `registration_sponsorship` and `account_registration`, and previews the setup reserve (the maximum, a first payment's deposit, the repriced batch and, for a transfer, the sender's remaining balance). Source-breaking for `IntentPreflight` and `ExecuteOptions` struct literals without `..Default::default()`.

#### rtao-intents

- `Transfer`, `TransferAll` and `AnnounceColdkeySwap` accept `hashed_descriptor` (decoded strictly at validation) instead of refusing it. `Batch` guards each child in place and, as Python v488 (`atomic_calls`; the runtime rejects nested batches), flattens a child's own `Utility.batch_all` into the one batch, which changes the call bytes of batches with such children.

#### rtao-cli

- `--max-registration-deposit` authorizes up to that much TAO for automatic recipient registration; `--yes` never does. Without it an interactive session asks, and JSON or piped sessions refuse with the flag to pass.

### Since `snapshot-2026-11-08.4`

Not a versioned release. Each item links to its section below.

- `rtao multisig add` saves new groups as safe by default (`--account-mode`), and `--multisig-account-mode` selects or checks a group's derivation (D-145).
- The subnet template, `fuzz/` and the CI probe workspaces build the reviewed core patch, kept equal to the root's by the pin and template checks (D-146).
- Hashed and post-quantum accounts can sign and submit through the new `AuthoritySigner` and `Client::submit_authorized`, from authority read on chain and verified before sending (D-147); the existing 64-byte signing paths are unchanged.

### Hashed and post-quantum signing (D-147)

#### rtao-primitives

- New: `AuthorityType` (non-exhaustive): the core's hashed and post-quantum crypto codes (hashed Sr25519/Ed25519, rotating and standard ML-DSA-65, Falcon-512 and Falcon-1024), with Python's `pq_lengths`, `hashed_proof_length` (`proof_length`), `is_stateless_pq` (`is_stateless`), `requires_registration`, the descriptor profile and a fee-quote `placeholder_proof`; `HASHED_PROOF_LENGTH` (136) and `MLDSA_PROOF_LENGTH` (5367). `CryptoType` stays Ed25519/Sr25519.
- New: `receiving::raw_bytes` (Python `hashed.raw_bytes`).

#### rtao-signer

- New: `AuthoritySigner`, an object-safe signer for hashed and post-quantum accounts that returns a variable-length `AuthorizationProof` over the complete unshortened payload (`AuthorizationRequest`) at a generation read from chain state; `KeypairAuthoritySigner` wraps an unlocked core keypair, refuses a classical key and checks that its account derives from its public descriptor (`expect_identity` checks it against a public wallet). `Signer` and `MultiSignature` are unchanged.

#### rtao-core

- New re-exports in `keys`: `verify_hashed_authorization`, `verify_mldsa_authorization`, `account_crypto_type` and the Falcon crypto codes.

#### rtao-client

- New: `HashedSigningSnapshot`, `AuthorizedExtrinsic` and `Client::{hashed_snapshot, prepare_hashed_snapshot, sign_authorized, submit_authorized}`. A rotating account signs at the generation and confirmed nonce of its `HashedAccounts` record (the best block for classical hashed accounts, the finalized block for post-quantum ones); the runtime must support the scheme, `AdminUtils.HashedAccountsEnabled` must be true, the record must name the signer's descriptor and the signer's key must match its commitment; a pending transaction, another nonce and a third Shield offset are refused. A standard post-quantum account needs no registration and takes ordinary nonce leases. Every proof is verified against the chain-read authority before the core encodes the extrinsic. The journal is refused for these submissions for now.

### CLI account modes; the template's core patch (D-145, D-146)

#### rtao-cli

- Changed: `rtao multisig add` saves `account_mode`. **A new group without `--account-mode` is now saved as `safe`**, as in Python v488: its account differs from the legacy account of the same members, and it needs at least two distinct members. Pass `--account-mode legacy` to save a group for an existing standard multisig account. Replacing a saved group with `--overwrite` keeps its saved mode; existing saved groups are unchanged.
- New: `--multisig-account-mode legacy|safe` on `multisig pending`, `call` and `upgrade sign`: the derivation of an inline signer set (legacy when omitted); with a saved group it must match the saved mode, and with a release manifest's sudo group it overrides the manifest's `account_mode`. Co-signer replay commands for a safe group include `--multisig-account-mode safe`.
- Changed: `rtao doctor` accepts a workspace that carries rtao's core patch without an `upstream.toml` of its own, checking the replacement against the record beside the `rtao-core` it resolves.

#### Template and workspaces

- Changed: `templates/subnet/Cargo.toml` carries the root's core patch tables (`bittensor-core` at the reviewed fork revision, the fork's path packages at the core tag), so a generated project builds the core that wipes Ed25519 and hashed-account signing keys. Projects generated earlier can copy the two tables from the same rtao revision's `Cargo.toml`.
- `fuzz/` and `ci/validator/probe/` carry the same tables and lock the core from the fork. `cargo xtask pin --check` and the template source check refuse a secondary manifest whose tables differ from the root's; a core-patch adoption rewrites them together.

### Since `snapshot-2026-11-08.3`

Not a versioned release. Each item links to its section below.

- Safe multisig derivation: the multisig intents, `Executor::multisig_with_mode` and the blocking `SyncClient::multisig` take `account_mode` and compose the `*_safe` calls (D-143); saved safe groups resolve and approve as their safe account.
- Limit orders accept receiving addresses; a receiving fee recipient is resolved only after its finalized registration, through the new `PreparedOrder::prepare_checked` (D-144).
- The secondary lockfiles follow the v488 core, and `rtao-intents` builds on Rust 1.89 again.

### Safe multisig derivation; receiving identities in limit orders (D-143, D-144)

#### rtao-primitives

- New: `AccountMode` (`Legacy`, `Safe`) and `multisig_account_id(signatories, threshold, mode)`, Python's `account_mode` and `multisig_account`; safe derivation is the core's `safe_multisig_account_id`.
- New: `receiving::{descriptor_value, descriptor_bytes, descriptor_storage, registration_descriptor_value, is_stateless_pq_descriptor}` (Python `hashed`).

#### rtao-core

- New: `extrinsic::safe_multisig_account_id`.

#### rtao-client

- New: `compose::{as_multi_threshold_1_with_mode, as_multi_with_mode, as_multi_existing_with_mode, approve_as_multi_with_mode}`, which compose the `*_safe` calls for a safe group; the existing functions are unchanged (legacy).

#### rtao-tx

- New: `Multisig::with_mode`, `Executor::multisig_with_mode` (Python's `Client.multisig(..., account_mode=)`).
- Changed (source-breaking): `Multisig` has a public `account_mode` field; struct literals must set it.
- New: `receiving::{finalized_descriptor, account_for_registered_write}`: a receiving address on a write that cannot carry a registration guard resolves only to a finalized, matching registration.

#### rtao-intents

- Changed: `multisig_execute`, `multisig_approve`, `multisig_threshold_1` and `multisig_cancel` accept `account_mode = "safe"` (they refused it) and compose the safe calls from the safe account; other signatories may be receiving addresses and are deduplicated by account.
- Changed: limit orders accept receiving addresses (they refused them). `signer`, `hotkey` and `relayer` resolve to their accounts; a receiving `fee_recipient` is resolved only after its registration is finalized. `PreparedOrder::prepare` and `encoded_order` stay synchronous and refuse a receiving fee recipient, naming the new `PreparedOrder::prepare_checked(client, nonce, order)`; new `limit_orders::{order_for_chain, registered_fee_recipient}`.

#### rtao (blocking)

- Changed (source-breaking): `SyncClient::multisig(signatories, threshold, account_mode)`.

#### rtao-cli

- Fixed: a saved multisig with `account_mode: "safe"` resolves to its safe account, and a saved or manifest sudo group used with `--multisig` composes its own mode's calls; before, a saved safe group used as a preset would have been approved as the legacy account.

### Secondary lockfiles at the v488 core; Rust 1.89 build restored

#### Repository maintenance

- Changed: `fuzz/`, `ci/tls-two-providers/` and `ci/validator/probe/` lock the v488 core (`cargo update -p bittensor-core -p subtensor-macros -p w3f-bls`, which adds `fips204`, `subtensor-hashed`, the `fn-dsa` crates and `hkdf` at the root lock's versions); the two-provider fixture's `[patch]` tables equal the root's again (the core patch at `cd1a2e6a` with `fips204` and `subtensor-hashed`), as `verify-graph.mjs` requires. Each builds with `--locked`; a generated `templates/subnet` project builds its validator, miner, owner tool and e2e harness against this checkout.
- Fixed: `rtao-intents` compiles on the minimum supported Rust (1.89) again: `add_collateral` used an `if let` match guard, which 1.89 does not accept.
- Docs: the README and getting-started name the v488 core pin, and the downstream patch table lists the fork's `fips204` and `subtensor-hashed` lines and the hashed-account Ed25519 wipe (D-139).

### Since `snapshot-2026-11-07.3`

Not a versioned release. Each item links to its section below.

- The core is bumped from v478 to v488 (D-127, D-136, D-142); reads accept receiving addresses for their address parameters (D-142).
- Account registration can take MEV Shield automatically when enabled with `Executor::with_auto_shield` (D-140); HTTP authentication keeps its verifier until hashed identities verify (D-141).
- The core patch extends its Ed25519 wipe fix to v488's hashed-account keys through a reviewed adaptation, which unblocks the core bump (D-139, issue #13); the same `hashed.rs` fix is proposed upstream as RaoFoundation/subtensor#3317.
- The core bump can run on GitHub's hosted runners: `runtime-adopt` takes a `core_bump` dispatch input (D-136, issue #12). Its first run is blocked by v488's hashed Ed25519 keys, which the core patch's erasure guard refuses; the core stays at v478 (D-138, needs a decision).
- v488 hand ports, fifth batch (D-137, issue #12): plans select the Shield route and period as execution does and report it (`Plan::shielded`), `rtao gamma`, and the four limit-order intents with classical identities.

### Receiving addresses in reads; core bump completion (D-142)

#### rtao-primitives

- New: `receiving` (`is_receiving_address`, `parse_recipient`, `account_for_read`, `Recipient`), Python's `bittensor.receiving` for reads: a `tao_` receiving address resolves to its hashed or ML-DSA account through the core's strict decoder.

#### rtao-reads

- New: every catalog read's address parameters (`*_ss58`, `*_ss58s`) accept receiving addresses through `dispatch`, as Python's read coercion (`reads/base.py`); `receiving::coerce_read_params`.

#### rtao-core

- Changed: `keyfile_json` follows the v488 core's keyfile format: written keyfiles carry `accountType` and `signingScheme`, hashed and post-quantum keyfiles their public descriptor (`hashedDescriptor`, or `mldsaDescriptor` with `walletVersion` 2), parsed with the core's checks; a standard `cryptoType` with a descriptor field is refused.
- New: `keys::{decode_hashed_receiving_address, encode_hashed_receiving_address, CRYPTO_HASHED, CRYPTO_HASHED_ED25519, CRYPTO_MLDSA65, CRYPTO_MLDSA65_FIXED}`.

#### Automation

- Fixed: runtime-adopt's push job died of SIGPIPE computing the snapshot message for a core bump (`toml_get` stopped reading a pipe); the third core bump's validated bundle was pushed by hand with the same checks.
- Changed: an open core-bump issue closes on a quiet run once the pins no longer hold a core, with that reason; while a core is held it stays open.

### Opt-in registration Shield default (D-140)

#### rtao-tx

- New: `Executor::with_auto_shield(bool)` (default off): account registration (`HashedAccounts.register*`, `Proxy.create_protected_pure`, `Utility.as_protected_derivative`, also inside wrappers and batches) is planned and executed through MEV Shield when the network has a shield key, as Python's default `shielded=None`; without a key it is planned unshielded with Python's warning. `ExecuteOptions::shielded` and `PlanOptions::shielded` are unchanged.
- New: `contains_account_registration(runtime, call)`, Python's `contains_account_registration`.

### Core patch adaptation for v488 (D-139)

#### Automation (xtask)

- New: `[[core.patch.adaptation]]` in `upstream.toml`, a reviewed diff of fork commits applied after the combined PR-U17/#3251 patch to the core it was recorded for (and later ones until replaced); one for a later tag is staged and only verified. The exact-tree check applies the combined diff and then the adaptation, and a core-patch rebase cherry-picks both. The v488 adaptation is recorded (`rtao-core-patch/v488`).
- New: `keys/hashed.rs` joins the core patch's modify-only path allowlist; the Ed25519 erasure guard also requires, when the core has that file, that its Ed25519 derivation returns `Zeroizing<SigningKey>` and that its regression test and vectors remain. No existing rule changed.
- New: `[core.patch] shared`, the core's in-repository path packages (v488 adds `subtensor-hashed` and `fips204`), kept at the core tag in the fork's patch table and checked against the core's manifests, so the lock still holds one package from the fork.
- New: `cargo xtask core-patch verify-security <commit> [<repository>]`, a local, read-only run of the erasure guard.
- Fixed: runtime-adopt's live-evidence verdict did not compile under the runner's jq 1.7 (a subtraction as an object value needs parentheses), so every adoption or core bump stopped at its evidence stage.
- Fixed: `pin --prepare-candidate` with a moved core patch checked the lock before the candidate re-resolves it, so every such core bump failed at provenance; the lock is now checked by the full `pin --check` after the lock stage.

#### rtao-runtime

- Fixed: `CallBytes::decode` refused calls containing a newtype over a sequence (for example `Vec<Vec<u8>>` wrappers) under v488's core, whose encoder tries a bare list before removing a legacy nesting level. The import bridge's private encoder now names such a field and encodes it as a one-field record, the same bytes under every core.

#### rtao-reads

- Fixed: `subnet_states` and `subnet_state` on a runtime without `SubtensorModule.SubnetState` (482 and earlier) returned the core's "not found in this runtime" error instead of the legacy lifecycle.

### v488 hand ports, fifth batch: planning route, gamma CLI, limit orders (D-137)

#### rtao-tx

- New: `PlanOptions::shielded` and `PlanOptions::period`, so `plan`/`preflight` quote the route execution takes (Python's `plan(shielded=, period=)` and `preflight(shielded=, period=)`); `Plan::shielded` reports the selected route and `Plan::to_json` carries `"shielded"`.
- Changed (source-breaking): `PlanOptions` no longer derives `Default`; its `Default` sets `period: Some(128)`, and struct literals need the two new fields (or `..PlanOptions::default()`).
- Fixed: the Shield submission path quoted its carrier at 8 blocks even for a 4-block shield era.

#### rtao-intents

- New (feature `limit_orders`): `AuthorizeOrder`, `CancelOrder`, `ExecuteOrders` and `ExecuteBatchedOrders` replace `NotYetPorted`, with Python's checks, the owner check, pinned `order_data` and subnet scope; `limit_orders::PreparedOrder` (prepare, `order_id`, check, account approval) and `encoded_order`. A receiving address (`tao_`/`bth`) in an order is refused until the core bump (D-138).

#### rtao-cli

- New: `rtao gamma` (`show`, `list`, `mint`, `mint-with-stake`, `move`, `close`, `set-spender`, `set-cap`, `spend --spend HOTKEY=AMOUNT[:REFERENCE]`).
- Changed: the hotkey of `mint_gamma`, `mint_gamma_with_stake`, `close_gamma_deposit`, `set_gamma_deposit_spender` and `set_gamma_deposit_daily_spend_cap` never falls back to the wallet's hotkey: it is typed on a terminal and refused when missing; its help, and `claim_root_with_hotkey`'s, no longer offers the wallet default. `mint_gamma_with_stake` picks its stake source and `move_gamma` asks for both hotkeys before the amount.

#### Automation

- Changed: a failed core bump keeps its issue open through runs that find nothing to adopt (D-138).

### Core bump through runtime-adopt (D-136)

#### Automation

- New: `runtime-adopt` dispatch input `core_bump` (default false; scheduled runs never bump the core). While the core is held behind the parity pin (`[parity] core_fingerprint`, D-127) and Finney runs the parity runtime, the decision is the new action `core-bump`: the adopt job re-pins the parity source with `RTAO_PIN_CORE_BUMP=1` (core-patch rebase onto the parity tag, downstream core references), checks that only `[core]` moved and the runtime pins did not, gathers live evidence for the pinned runtime, re-resolves the lock, regenerates the core surface and runs the adoption's checks plus full `pin --check` (patch review identity, Ed25519 erasure check, patched and unpatched API probes) and the core, signer and wallet tests; the push job pushes it with a snapshot tag. Backoff, issue and alert handling are an adoption's. When no fork branch carries the rebased patch yet, the run retains the publication candidate in its evidence and stops.
- Changed: the commit guard allows a core bump to change manifests and locks, and in a manifest only the core's `git`/`tag`/`rev` references and their `[patch]` headers; every other tooling path stays refused for every action.
- Fixed: the candidate pipeline's core lock update used `cargo update -p w3f-bls`, which is ambiguous (the git companion and the crates.io package share the name); it is `cargo update --workspace` now.
- Changed: `core-patch` rebase refuses to offer for publication a carried tree that fails the Ed25519 erasure check, and refuses an existing fork branch that fails it, instead of failing later at `pin --check`.

### Since `snapshot-2026-11-07.2`

Not a versioned release. Each item links to its section below.

- v488 hand ports, fourth batch (D-134, D-135, issue #12): the shield carrier is quoted from the actual inner call (the earlier maximum-size quote overstated it about fourfold after the v488 bound change), Shield routes report and check both fees, protected pure-proxy reserves count as spend, and gamma receipts carry `spent`/`skipped`/`minted`. The core bump and the hashed/ML-DSA surface wait on a hosted pipeline run (D-135).
- v488 hand ports, third batch (D-133, issue #12): a later multisig round that must rebuild its call keeps round 1's dynamic inputs and must reproduce its bytes; pure proxies take `account_mode` and quantum-resistant payers create protected pure proxies; nested multisig, announced-proxy and crowdloan calls compose against their real origin with their sudo wrapper. 6 more sources are blessed (84 due).
- Unchanged: core v478 and its patch, runtime stamps, V15, signing status and extensions, the metadata hash, the commit-reveal path, journal formats.

### v488 hand ports, fourth batch: shield quotes, reserves and gamma receipts (D-134)

#### rtao-client

- Changed (source-breaking): `Client::estimate_shielded_carrier_fee(payer, call, period)` quotes the carrier for the actual inner call at a mortal era of `period` blocks, and refuses a call whose ciphertext would exceed the runtime bound. New: `SHIELD_ENCRYPTION_OVERHEAD`, `shielded_ciphertext_size`.

#### rtao-tx

- Changed: a Shield route (a required-Shield intent, or `submit_shielded`) quotes the inner and carrier fees; `IntentPreflight::estimated_fee` and `Plan::fee` are their sum, the preview lists both and the total, and `required_free` includes the carrier. A `max_fee` policy refuses an unavailable total ("max_fee_tao … is configured but the fee could not be estimated") instead of the former shield-specific message.
- New: `Policy::check_with_setup_reserve`; a protected pure proxy's permanent registration reserve counts toward `max_spend` and `Plan::spend`, and its reserves, deposit and every payer's balance are previewed (also for `multisig_approvals` extras).
- New: receipts of `spend_gamma` carry `spent` and `skipped` (with the skip reason), and of `mint_gamma`/`mint_gamma_with_stake` carry `minted`, as Python's executor attaches them; the shield path adds the same operation data and pure-proxy creation coordinates as a clear execution (D-132 resolved).

#### rtao

- Changed (source-breaking): `SyncClient::estimate_shielded_carrier_fee(fee_payer, call, period)`.

#### rtao-cli

- Changed: the shield carrier warning and preflight quote the planned call.

### v488 hand ports, third batch: pinned rebuilds and pure-proxy modes (D-133)

#### rtao-tx

- New: `pinned` (`PinnedInputs`, `scope`, `compose_pinned`, `compose_staking_call`, `derived_u64`, `approved_amount`, `approved_staking_amount`, `approved_function`, `current`, `advance`, `is_active`), Python's `_pinned` module.
- New: `Intent::requires_build_for_policy` and `DynIntent::requires_build_for_policy_dyn` (default false).
- Changed: a later multisig round whose semantic intent requires its build for policy is rebuilt under the pinned inputs and refused unless the rebuilt call equals the pinned bytes ("imported multisig call bytes do not match ..."); other later rounds reuse the pinned bytes as before. Their extras now merge through `multisig::merge_approval_metadata`.
- New: `compose_nested_intent_call`, composing a nested intent as a direct submission from its real origin would be (sudo wrapper for root operations, inner adapter, extras).
- New: `multisig::merge_approval_metadata`.

#### rtao-intents

- Changed: staking, lock, collateral, take, stake-burn and crowdloan-contribution builds take their `ALL` amounts, derived limit prices and the take branch from the approval while rebuilding; `increase_take`, `decrease_take`, `lock_stake`, `contribute_crowdloan`, `create_pure_proxy` and `kill_pure_proxy` are hand builds (no longer generated pass-throughs).
- Changed: `CreatePureProxy` accepts `account_mode` `safe` (`Proxy.create_safe_pure`, extras `pure_proxy_account_mode`); a payer registered as an ML-DSA account or derived authority composes `create_protected_pure` behind `HashedAccounts.check_registration_deposit` and reports its reserves. `KillPureProxy` composes `kill_safe_pure` for `safe`. Unknown modes refuse when building ("account_mode must be 'legacy' or 'safe'") instead of at validation.
- Changed (behavior): `MultisigExecute`, `MultisigApprove`, `MultisigCancel`, `MultisigThreshold1`, `ExecuteProxyAnnounced` and `CreateCrowdloan` compose their inner call against the dispatching account with its sudo wrapper; an announced inner call no longer defaults its hotkey from the caller's wallet. Executing dispatches carry the inner extras.
- Changed: `Batch` sums its children's `protected_pure_registration_deposit_rao`, `pure_proxy_deposit_rao` and `pure_proxy_reserves` and collects `multisig_approvals`.

#### rtao-cli

- Changed: saving a multisig refuses an `account_mode` other than `legacy` or `safe`; a saved group with `account_mode` `safe` refuses to resolve until its derivation is supported, rather than resolving to the legacy account.

### Since `snapshot-2026-11-07`

Tagged as `snapshot-2026-11-07.2`; not a versioned release. Each item links
to its section below.

- v488 hand ports, first batch (D-129 to D-131, issue #12): subnet emission weights allow burn and recycle up to 33% combined; wallet keyfile pairs publish recoverably and an unlock refuses a secret that is not the public companion's key; Polkadot Vault refuses a scan of another scheme; the `services`, `tao_usd_price` and four gamma reads and the `set_service` intent are ported. 22 sources are blessed; 90 remain due.
- v488 hand ports, second batch (D-132): the seven gamma intents (`mint_gamma`, `mint_gamma_with_stake`, `move_gamma`, `close_gamma_deposit`, `set_gamma_deposit_spender`, `set_gamma_deposit_daily_spend_cap`, `spend_gamma`) replace `NotYetPorted`; the pending register keeps the four limit-order intents.
- Unchanged: core v478 and its patch, runtime stamps, V15, signing status and extensions, the metadata hash, the commit-reveal path, journal formats. Rollback to `snapshot-2026-11-07` needs no state migration; a wallet written by this revision is the same pair of files.

### v488 hand ports, second batch: gamma intents (D-132)

#### rtao-intents

- New (feature `gamma`): `MintGamma`, `MintGammaWithStake`, `MoveGamma`, `CloseGammaDeposit`, `SetGammaDepositSpender`, `SetGammaDepositDailySpendCap` and `SpendGamma`, with Python's constructor checks (one spender or service, one cap choice, a rate tolerance in [0, 1) that cannot be disabled, 1 to 512 spend entries with 32-byte references, gamma amounts with at most 9 decimals), mint quotes from `sim_mint_gamma(_with_stake)` (a refused quote is the chain error), the minimum out as the quote less the tolerance, stake mints quoted at the stake held, mint previews (`Quote` facts and the `preview` record), deposit blocks and warnings, and spend contracts (TAO for `mint_gamma`, unbounded otherwise). `SpendGamma` stores its entries normalized, as Python does.
- The receipt's `data["minted"]`, `data["spent"]` and `data["skipped"]` landed with the fourth batch (D-134).

#### rtao-reads

- New: `reads::gamma::sim_mint`, the shared mint simulation; `MintQuote` carries `gamma_units` (not serialized).

#### rtao-wallet

- Fixed (first batch): an unlock no longer requires a public companion that does not exist; a standalone keyfile such as a remote-signer client key unlocks as before, and an existing companion is still compared (D-129).

#### Tests

- All-features builds of the `rtao` and `rtao-testkit` tests name `Transfer::hashed_descriptor`; the blocking client's namespace test takes its read and tool counts from the pinned catalog.

#### rtao-testkit

- Catalog intent states for gamma operations seed deposits owned and spent by the sample coldkey, as Python's `seed_gamma` does; `move_gamma` samples move to a second hotkey.

### v488 hand ports, first batch (D-129 to D-131)

#### rtao-primitives

- Changed: emission weight rules follow runtime 487. Burn and recycle are adjustable slots (`ADJUSTABLE_SLOTS` lists all five) under the combined cap `MAX_BURN_RECYCLE` (33%), reported as `BurnRecycleEmissionAboveMaximum`; `merge` keeps omitted burn and recycle; `renormalize` rescales every unpinned slot and no longer refuses a nonzero burn or recycle; `Rules::table` adds a `burn+recycle` row.
- New: `gamma` (exact decimal gamma amounts and 10^9 chain units: `gamma_amount`, `gamma_units`, `gamma_from_units`) and `pyfmt::is_printable`.

#### rtao-intents

- Changed: `SetSubnetEmissionWeights` accepts nonzero burn and recycle; its vector text lists slots in order.
- New: `SetService` (feature `serving`) composes `SubtensorModule.set_service` with Python's checks: at most 256 UTF-8 bytes, an http(s) url with a host, or empty to remove; the hotkey defaults to the wallet's and the spender to the coldkey.
- `gamma_enabled` plans as an owner hyperparameter (`sudo_set_subnet_gamma_enabled`).

#### rtao-reads

- New: `gamma_deposit`, `gamma_deposits`, `quote_mint_gamma`, `quote_mint_gamma_with_stake`, `tao_usd_price` (the accepted price stepped toward the feed as the chain does) and `services` (unprintable urls as 0x-hex, owner marked only while the owner coldkey owns its hotkey), typed as `reads::gamma::{GammaDeposit, MintQuote, TaoUsdPrice, Service}` with Python's JSON (D-130). They no longer return `NotYetPorted`.
- New: `ReadError::Chain { name, message }` for a runtime API that answers with a dispatch error (source-breaking for exhaustive matches).

#### rtao-wallet

- Changed: creating or regenerating a key publishes the public companion, then the secret, under an advisory lock on the wallet directory, with backups and rollback of only its own files; a failed write leaves the previous pair instead of a new secret beside an old companion. Public companion regeneration takes the same lock (D-129).
- Changed: an unlock reads the public companion first and refuses a secret whose account or scheme differs (`WalletError::IdentityMismatch`, "unlocked signing identity does not match the public wallet"); a companion that exists but cannot be read refuses the unlock. A key with no companion (a legacy hotkey without `hotkeypub.txt`, a standalone or remote-signer client key) still unlocks (D-129).

#### rtao-signer

- Changed: `VaultSigner::validate_signature` refuses a versioned scan whose scheme byte is not the signer's ("the scanned signature uses a different crypto type than this signer").

#### rtao-cli

- Changed: `subnets emission set` takes `--burn` and `--recycle` (default 0) and checks that all five shares sum to 100%; `set-value`, `increase` and `decrease` accept every slot; `show` lists burn and recycle with their range and the `burn+recycle` cap; the read-back lists every slot.

#### Parity

- Blessed (22): the admin-utils, serving, subnet, rate-limiting, rpc_info and eco-tests mock pallet sources; `emission_weights.py`, `intents/emission_weights.py`, `cli/commands/subnet_emission.py`, `test_emission_weights.py`, `intents/hyperparameters.py`, `result.py`, `keyfiles.py`, `vault/signer.py`, `intents/serving.py`, `reads/subnets.py`, `reads/__init__.py`, `namespaces.py`, `namespaces.pyi`, `snapshot.py`, `intents/_money.py` and the new `reads/gamma.py`. The pending register keeps 11 intents and no reads.
- Kept due: `signing.py` and `wallet.py` (their hashed and post-quantum parts), `http_auth.py` and `test_http_auth.py` (the trusted-scheme requirement waits for hashed identities, D-131).

### Since `snapshot-2026-11-05.2`

Tagged as `snapshot-2026-11-07`; not a versioned release. Each item links to
its section below.

- Runtime 488: the parity pin moves from v486 to v488, the runtime Finney finalized at block 9,442,816 (`:code` `0x3147daab…`); testnet runs the same code and is recorded. Generated descriptors, extracted tables and catalogs follow; new upstream reads and intents are generated as pending entry points.
- D-125: `ProxyType::Lock` (21) and `ProxyType::GammaSpend` (22).
- D-126 to D-128 (repository maintenance): the runtime-adopt failures behind issues #10 and #11 are fixed, the core is held at v478 when a parity pin moves the core inputs (core bump recorded as due), and new upstream operations, files, exports and e2e keys become pending ports instead of failing adoption.
- Unchanged: core v478 and its patch, runtime stamps, V15, signing status and extensions, the metadata hash, the commit-reveal path, journal formats. Rollback to `snapshot-2026-11-05.2` needs no state migration.

### Runtime 488 (parity v488)

- Parity moves from v486 (`72323e13`) to v488 (`b6a81d14`). Finney finalized spec 488 at block 9,442,816; four public endpoints agree at the pinned block on genesis, spec, the `:code` hash and the V15/V16 metadata digests, and the release `subtensor.wasm` hashes to the same `:code`. Testnet runs the same code; its 488 row is recorded under `vendor/metadata/testnet/`.
- Runtime 488 contains 487 ("Gamma and quantum-resistant wallets"): new pallet `HashedAccounts` (now in the codegen scope, as upstream covers it), gamma deposits in `SubtensorModule` (`mint_gamma`, `mint_gamma_with_stake`, `move_gamma`, `spend_gamma`, deposit spender and daily-cap calls, `GammaRuntimeApi`), the TAO/USD price feed, service URLs (`set_service`), `LimitOrders` order authorization, safe/protected `Utility`, `Multisig` and `Proxy` calls. Typed descriptors for all of these are regenerated from the pinned metadata; see `docs/compat/v488-upgrade.md` for the metadata drift.
- The upstream catalog grows from 86 to 98 intents and from 105 to 111 reads. The new ones (`mint_gamma`, `mint_gamma_with_stake`, `move_gamma`, `close_gamma_deposit`, `set_gamma_deposit_spender`, `set_gamma_deposit_daily_spend_cap`, `spend_gamma`, `set_service`, `authorize_order`, `cancel_order`, `execute_orders`, `execute_batched_orders`; reads `gamma_deposit`, `gamma_deposits`, `quote_mint_gamma`, `quote_mint_gamma_with_stake`, `tao_usd_price`, `services`) have generated typed inputs and return `NotYetPorted` until ported; `rtao_runtime::compose_by_name` and `rtao call` compose their calls today. Gamma amounts are `rtao_primitives::Amount` (exact decimal or `"all"`) until a gamma unit is ported.
- `rtao-intents` gains features `gamma` and `limit_orders` (both in `all`).
- `rtao-client`: the shielded carrier bound follows the pinned Python, now 32768 bytes (runtime 488's `MevShield` `MaxEncryptedCarrier`; it was 8192), so larger inner extrinsics shield instead of refusing locally.
- `rtao-cli`: a hand-written command that does not offer an intent field (such as `wallet transfer` and the new `hashed_descriptor`) passes the field's catalog default instead of panicking.
- Changed (source-breaking for struct literals): the generated `Transfer`, `TransferAll` and `AnnounceColdkeySwap` gain `hashed_descriptor: Option<String>` (default `None`), `MultisigApprove`, `MultisigCancel`, `MultisigExecute`, `MultisigThreshold1` and `KillPureProxy` gain `account_mode: String` (default `"legacy"`) and `CreatePureProxy` gains `account_mode: Option<String>`, as upstream's intents do. JSON and defaults are unchanged for existing callers. A hashed destination or a non-legacy account mode is refused with `IntentError::InvalidArgument` until its behavior is ported, so no intent silently derives a different account.
- Not ported yet (listed as due): Python `Client.register_wallet`, `prepare_mldsa_call`, `prepare_pq_call`, the call-dependent `estimate_shielded_carrier_fee`, `preflight(shielded=…, period=…)` and `multisig(account_mode=…)`.
- Parity: 111 changed hand-ported sources are listed in `parity/port_due.toml`, 84 new upstream files have pending map rows, new public exports and e2e keys have pending rows; strict parity names them.

### Runtime 487 `ProxyType` variants (D-125)

#### rtao-runtime

- New: `ProxyType::Lock` and `ProxyType::GammaSpend` (runtime 487, part of 488). Composing either under an earlier runtime refuses that call, since the live enum has no such variant.

#### rtao-intents

- `PROXY_TYPES` lists `Lock` and `GammaSpend`.

### Runtime adoption fixes (D-126 to D-128, repository maintenance)

- Finney adoption failed at stage provenance: the core-input fingerprint refused upstream's vendored `vendor/fips204`, which declares its own empty `[workspace]`. A self-rooted path package that inherits nothing is now accepted (inheriting from its own workspace still refuses), and the source-free Cargo projection drops feature entries naming a stripped dev-dependency (`subtensor-hashed`'s `hex/std`) (D-126).
- Testnet recording failed at stage drift: the drift self-test created its scratch directory under `$RTAO_TEMP_ROOT/tmp`, which a fresh runner does not have; and a testnet row recorded for the parity runtime now carries the parity tag and commit that the probe pins need (D-126).
- `pin --parity` holds the core when the parity commit's core inputs differ, records `[parity] core_fingerprint` (verified exactly by `pin --check`) and leaves the core bump to `pin --parity vN --core-bump`; before, the pin tried to rebase and publish the core patch and the adoption's core stage refused (D-127).
- Catalog counts and read categories derive from the pinned catalog; `parity pending --base` (run before regen in runtime-adopt) adds new operations to the pending register; `parity report --adopt` adds pending rows for new watched files, public exports and e2e keys and drops vanished unbound e2e keys. Several extraction adapters accept the v488 source shapes (new test imports, a moved shielded-carrier bound, `dict.update` and `**` in test samples, backend constant tables guarded by `try`/`raise`, an optional future import in description leaves, the paired wallet write's `BT_PW_*` read, an owner setter Python lists only in `HYPERPARAMS`, and the payment wrapper's new declarations) (D-128).
- The adopt step stops on metadata drift only when the signing envelope or runtime identity breaks; breaking call, storage, event and model shapes are regenerated and listed in the adoption's changelog entry. `ci/runtime-adopt-test.sh` no longer counts the checkout's own due ports as an issue of the simulated loop (D-128).

### Since `snapshot-2026-11-05`

Tagged as `snapshot-2026-11-05.2`; not a versioned release. Each item links to
its section below.

- D-122: the commit-reveal tag is followed under any runtime code; a missed reveal limits commits to one per subnet epoch and is reported (`rtao_weights_cr_version_refuted{mech}`) instead of pausing; the reviewed-runtime list is an observation (`rtao_weights_cr_version_reviewed{mech}`). `Unreviewed::Pause` stays opt-in.
- D-123: typed calls whose compiled shape differs compose from live metadata by name with strict per-field checks and a strict import (`compose_by_name` for calls the build lacks); typed reads and owner-monitor events decode by name; intent review warns instead of refusing.
- D-124: `ShieldProtocolGuard::qualify_unlisted` defaults to true.
- Unchanged: runtime stamps, V15, signing status, the metadata hash, unknown signed extensions and shield evidence. No journal format change.

### Since `snapshot-2026-11-03.2`

Tagged as `snapshot-2026-11-05`; not a versioned release. Each item links to
its section below.

- D-098: the self/owner weight-row guard reads the owner's UID at the dispatch block; held queued work reports `OwnerRowHeld`; `WeightScheduler::retire_pending`; `IncorrectWeightVersionKey` names the observed key and block.
- D-110: the commit-reveal tag decision and the reviewed-runtime list live in `rtao_core::commit_reveal` (builds for `wasm32-unknown-unknown`). Changed default: a changed tag under unreviewed code is followed and reported, not paused.
- D-111: `Timestamp.Now` falls back to a by-name read (scheduler anchor and runtime clock worker).
- D-112: the reveal watcher sees a reveal period that changes and returns inside a skipped span. Checkpoint caveat: `period_changed`.
- D-113: bounded `on_finalized` (`with_bounded_dispatch`, `with_recovery_budget`).
- D-114: typed `SetCommitment` intent (feature `commitments`).
- D-115: the downstream `[patch]` set is documented.
- D-120: journal format compatibility range (`readable_by`, `JournalError::Newer`) and explicit compaction of finished operations.
- D-121: versioned release process (`rtao-vX.Y.Z`, curated notes in `docs/releases/`); the first version tag waits for the macOS lane.
- Repository maintenance: the hourly `runtime-adopt` workflow, which approves an adoption on evidence from independent public endpoints (D-116). Testnet runtime 486 is recorded. The build-weight measurement is refreshed for the `commitments` feature's manifest change, and a doc link in `rtao-cli` is qualified so the workspace docs build with `-D warnings`.
- Rollback to `snapshot-2026-11-03.2`: ordinary journals stay schema 3 and open there. A compacted journal (schema 4) and a checkpoint carrying `period_changed` do not; see the sections below.

### Automatic runtime adoption (repository maintenance)

- New hourly `runtime-adopt` workflow (`ci/runtime-adopt.sh`, decision checks in `ci/runtime-adopt-test.sh`). When Finney finalizes a newer spec it pins it (the final `vN` release, else upstream main's release-N merge), imports, extracts, regenerates, reconciles and checks it in a disposable candidate, and if every stage passes pushes the commit to `main` with a changelog entry, an upstream-log entry and a `snapshot-<date>` tag. A testnet runtime missing from its index is recorded with `drift --network testnet --apply`.
- A red stage or a case only a maintainer can decide leaves `main` unchanged, opens or refreshes one issue and, when the `RUNTIME_ALERT_URL` and `RUNTIME_ALERT_TOKEN` repository secrets are set, posts an alert. Upstream branches that declare a spec newer than any network runs keep one informational issue.
- The job that compiles and runs code has a read-only token; the validated commit leaves it as a git bundle, and a separate job that builds nothing pushes main and the tag atomically. A prerelease of the new spec is reported as blocked (pin accepts neither the prerelease nor an unreleased merge while it exists). A run that cannot observe a network does not close an open adoption issue.
- Adoption approves itself on evidence (D-116). A new runtime is acted on only when a second public endpoint reports the same runtime at the same finalized block. After the pin, at least two endpoints (the default list spans two operators; operator diversity is not required, so one operator's outage does not stop adoption) must serve the pinned block with the pinned spec, `:code` hash, BLAKE2b-256 of the `:code` bytes (computed by the workflow) and V15/V16 metadata digests, and a published release wasm must hash to the same `:code`. The built CLI then reads a constant, `Timestamp.Now` and subnet hyperparameters from Finney.
- `cargo xtask parity report --adopt`: unchanged sources carry their reconciliation to the new tag, cosmetic changes auto-bless (the absent Q30 oracle is reported unverified, and extraction is compared without source tags, commits and blobs), generated, extracted and vendored sources are re-derived and checked in the same run, and other changed hand ports are listed in the new `parity/port_due.toml` instead of failing. Ordinary parity accepts exactly those listed changes; strict parity names them as due; `parity bless` removes an entry. One informational issue lists them, without an alert.
- A failed adoption backs off (1 h doubling per failed attempt, measured from when the attempt failed, at most 24 h; the open issue records the state, which another network's report, an unreachable network or a failed decide step does not reset) instead of rerunning hourly, retries at once when main changes the adoption inputs, and alerts once per failure. `workflow_dispatch` gains `force`.
- Witnesses and evidence endpoints must hold the block on their own finalized chain, testnet records are witnessed by testnet's second public name, and an adoption commit that changes the tooling that validated it (scripts, xtask, workflows, manifests, the lock, the toolchain) is refused before it is bundled and again before it is pushed.
- Fixed: GitHub refused to parse the workflow, so neither the hourly schedule nor a dispatch ever ran it. The adopt job's job-level `env` read the `runner` context, which is not available there; those paths are now set by the job's first step.
- No library change: the SDK's run-time compatibility checks and pin provenance are unchanged.

### No runtime lock-in (D-122 to D-124)

A newer runtime never stops the SDK by itself. Checks compare against live
metadata and refuse only what live metadata cannot encode or decode; runtime
code authentication, metadata-hash and signing checks are unchanged.

#### rtao-core

- Changed: `commit_reveal::select_tag` follows the stored `CommitRevealWeightsVersion` under any code by default (`Unreviewed::Follow`). The review list and reveal evidence are reported, never required. New `TagBasis::Refuted` (the latest commitment with this tag under this code missed its reveal with no other explanation) and `TagBasis::CodeUnknown` (no `:code` hash was read) replace the pauses those cases caused. New `TagDecision::basis` and `TagDecision::once_per_epoch` (true under `Refuted`: commit at most once per subnet epoch until a reveal proves the tag again).
- `Unreviewed::Pause` is unchanged and still opt-in. It now also covers the refuted and unidentified cases, and its documentation says it ties commits to the build's list.

#### rtao-neuron

- Changed: the weight scheduler commits with the chain's tag after an unexplained missed reveal instead of pausing. While the refutation lasts it commits at most once per subnet epoch, even under a `RateLimited` cadence, and it warns. A reveal under that code and tag clears it.
- Changed: a failed `:code` read in `WeightPreflight::fetch` warns and the tag is followed (`CodeUnknown`). Before, the preflight failed.
- Changed: `WeightPreflight::check` no longer refuses a stored tag other than 4. New `WeightPreflight::commit_reveal_tag`.
- New gauges: `rtao_weights_cr_version_reviewed{mech}` (the listed spec version of the live code, 0 when unlisted) and `rtao_weights_cr_version_refuted{mech}`. `rtao_weights_cr_version_unreviewed{mech}` is also 1 when the code identity was not read.
- The pause refusal (only under `Unreviewed::Pause`) no longer tells operators to upgrade rtao.
- A new pin no longer has to be added to `REVIEWED_CR_RUNTIME_CODE` for the tests to pass; the test still checks that the pinned reveal path decodes the version 4 payload without reading the tag.
- Owner monitor: changed events are read by field name, so a `Proxy.ProxyAdded` or `ProxyRemoved` with a new `ProxyType` no longer ends the event stream. Positional fields are refused only when the live field lost its compiled type identity. A changed `AlphaAssets.AlphaBurned` contract decodes by name; only an absent entry refuses.
- Miner readiness accepts `serve_axon` and `serve_axon_tls` that resolve by name in live metadata.
- Reads outside `VALIDATOR_READS` decode by name against live metadata when their shape changed, instead of failing.

#### rtao-intents

- Changed: `SetWeights` and `CommitWeights` on a commit-reveal subnet read `CommitRevealWeightsVersion` in their snapshot and tag the commit with it. A `CommitWeights.commit_reveal_version` other than the default 4 is kept as an explicit override.
- The crowdloan callback inspection no longer refuses a decoded callback because the compiled shape of one of its calls changed. Its fields are read by name from the live decode.

#### rtao-runtime

- Changed: `Call::compose` composes a call whose compiled argument shape differs from live metadata by name instead of refusing it. Every live field must be supplied and no other; each value must fit its live type without lenient coercion; the bytes must import through the strict `CallBytes::decode`. It refuses with `ComposeError::SurfaceChanged` only when that fails (a removed variant the value uses, an added or renamed field, a field type the value does not fit). Each such composition warns once per call and runtime.
- New: `compose_by_name` (a call without a compiled descriptor, same checks), `live_compositions` (process-wide count), `call_resolves_by_name`, `event_field_matches`.
- Unchanged: the surface report still classifies a call shape difference as breaking; it is a report, not a refusal.

#### rtao-client

- Changed: typed storage reads (`ViewExt::fetch`, `ViewExt::storage`, unpinned head reads) no longer fail on a changed shape. Keys use the live types, hashers and prefix; values decode strictly against the live type by name, so only a value the typed model cannot represent fails. The difference warns once per runtime and entry.
- Changed: `ShieldProtocolGuard::qualify_unlisted` defaults to true, so an allowlist adapter qualifies a newer runtime from its signing metadata. An adapter that must refuse unlisted code returns false explicitly.

#### rtao-tx

- Changed: intent review reports a wrapped call's breaking surface difference as a plan warning instead of refusing. Composition decides.

#### rtao-cli

- Changed: a raw call (`rtao call Pallet.function`) that this build has no descriptor for is composed from live metadata by name when the runtime has it.

#### Not changed

- V16-only metadata is still rejected; the core parser needs V16 support first. Every current runtime serves V15.

### Owner-row guard and weight refusals at the dispatch block (D-098)

#### rtao-neuron

- Fixed: the self/owner weight-row guard took the owner hotkey's UID from the last-good metagraph. If the owner re-registered at another UID after that graph was taken (for example, by an application that keeps one snapshot and stops the refresh worker), a queued row for the miner now at the old UID was held on every head, and its operation stayed pending with no reason. Under `Hold`, a row for the owner's new UID was signed as an ordinary row. The guard now reads the owner's `Uids` entry at the block the attempt is prepared at, alongside this validator's UID and `SubnetOwnerHotkey`. The read happens only when exactly one other UID carries positive weight, so ordinary rows cost no extra request.
- Queued (journaled) work that the guard holds now reports `WeightAttemptOutcome::Refused` named `OwnerRowHeld` (`policy_violation`) instead of `HoldPrevious`. The refusal names the operation, the block and the held destinations. The work stays pending and is decided again at every head. A held callback row still reports `HoldPrevious`.
- New: `WeightScheduler::retire_pending(mechanism, id)` retires a pending operation that never reached the chain: it has no attempts, or every attempt is `ExpiredUnexecuted`. It is marked `scheduler_retired` (and handed off, so earlier releases skip it too). Its ID stays idempotent, so a replacement needs a new ID.
- `IncorrectWeightVersionKey` (`invalid_argument`, unchanged) now reports the observed `WeightsVersionKey`, its block and the version the attempt carries. For queued work it also says the version is part of the immutable effects and points to `retire_pending`. The check still runs before signing on every path.
- No journal or checkpoint schema change.

### Journal format compatibility and compaction (D-120)

#### rtao-client

- The journal envelope may declare `readable_by`, the oldest schema whose readers can read and update it. This release reads schemas 1 and 2 (migrated to 3), 3 and 4, and a newer schema whose `readable_by` is 4 or lower; it keeps a newer image's schema and unknown fields when it writes. New: `JOURNAL_SCHEMA_MAX`, `JOURNAL_READABLE_BY`, `JournalImage::readable_by`, `JournalImage::check_schema`.
- An incompatible newer journal or record is refused with the new `JournalError::Newer { record, version, readable_by, supported }` and left unchanged.
- `journal::RecordFormat` applies the same rule to SDK-owned records inside a journal: strict at or below the reader's format, a newer record only when it declares `readable_by` within range.
- `OperationJournal::compact(&CompactionPolicy, select)` compacts finished operations: a unique uncontradicted finalized effect, every attempt terminal, effect finalized below `CompactionPolicy::finalized_before`, optionally one scope, and selected by the predicate. The intent and the exact effect attempt stay in `JournalImage::compacted` (`CompactedOperation`); the other attempts keep only ID, hash, role and outcome (`DroppedAttempt`). Unresolved work is never compacted. Returns `CompactionReport`.
- `begin`, `bind` and `record` return the new `JournalError::Compacted` for a compacted ID with the same intent, so it is never dispatched again; a different intent is still `Identity`.

#### rtao-neuron

- Weight work and attempt material (`format`, omitted at 1) and the scheduler checkpoint (`schema`) decode through `RecordFormat`. Format 1 records still refuse unknown fields; a newer record that declares `readable_by` 1 is read, and a newer checkpoint is rewritten as format 1.
- `WeightScheduler::compactable`: a predicate for `compact` that keeps weight work not yet handed to the reveal watcher.
- `WeightScheduler::enqueue` of a compacted ID with the same work succeeds without queuing anything, as redelivery of finished work did before.

#### Journal

- Ordinary writes keep schema 3 and add no field, so revisions before this release still open the journal after a rollback.
- The first compaction raises the image to schema 4 with `readable_by` 4. Revisions before this release refuse it with `unsupported journal schema 4` and leave it unchanged. Compact only when that rollback is no longer needed.

### Versioned releases (D-121)

- Releases are immutable `rtao-vX.Y.Z` tags with curated notes in `docs/releases/`, mapped to D-numbers and stating the journal compatibility range; see `docs/releases/README.md`. The first version is 0.1.0.
- `cargo xtask release-notes` includes the curated notes and refuses a tag without them.

### rtao-neuron

#### Added

- `weights::OwnerRowPolicy` (`Hold`, the default, and `Submit`; `#[non_exhaustive]`) with the public predicate `OwnerRowPolicy::holds` (D-093).
- `WeightScheduler::on_finalized_with`: the callback returns a proposal and its owner-row policy.
- `WeightScheduler::enqueue_with_owner_rows`: queues durable work with a policy.
- `Validator::owner_row_policy`: a provided method that returns `Hold` unless overridden.
- Under `Submit`, an owner burn row goes through the normal path: a direct `set_weights` row, or a timelocked commit with its automatic reveal. In an owner burn row, every positive entry goes to the subnet owner hotkey's UID.
- These rows still hold under `Submit`:
  - a row with positive weight on the validator's own UID when that UID is not the owner's;
  - a row with no positive entry.

#### Journal

- Work queued under `Submit` records `"owner_rows":"submit"` in its effects. Default work keeps its exact bytes, and effects without the key load as `Hold`.
- Restart, recovery and the re-preparation after a rejected commitment use the recorded policy. Changing the policy for an existing operation ID is refused, the same as changed input.
- An earlier release cannot read effects that carry the key, and it refuses every mechanism of that scope. Let `Submit` work finish before rolling back.

#### Fixed

- A durable callback proposal that the self/owner guard holds is no longer journaled. Before, it was proposed again from the journal without the callback, and the mechanism never signed again.

#### Metrics

- New: `rtao_weights_owner_row_total`.
- The re-preparation after a rejected commitment now counts `rtao_weights_hold_total` when it holds.

#### Unchanged

- With the default policy, every existing caller holds exactly as before.

### Validators on a paced endpoint (D-094 to D-097)

An application that drives `WeightScheduler::on_finalized` from its own loop,
without `NeuronRuntime`, against an endpoint paced to a few requests a minute.

#### rtao-neuron

- The scheduler anchors its own timelock clock (D-094). Before each timelocked commit it reads `Timestamp.Now` at the block the commit's preflight is pinned to and observes it on its clock and `ClockGuard`. A `ChainClock::unanchored()` clock no longer needs the runtime's clock worker, and a `SystemClock` gets its skew sample. The clock only moves forward. A failed read warns and counts `rtao_clock_sync_errors_total`; an unanchored clock still refuses the commit. Cost: one request per timelocked commit, none on other heads.
- New: `Clock::observe_timestamp_at` (provided; defaults to `observe_timestamp`), `ChainClock::observe_at`, `ChainClock::is_anchored`.
- A weight dispatch that provably signed nothing, such as an admission timeout, gives its cadence slot back (D-095). The same epoch may commit again after 1 block, then 2, doubling to 32 while such failures repeat. A failure after the hotkey was asked to sign, or with a new signed journal attempt, keeps the slot. Such an attempt reports `WeightAttemptOutcome::Failed`, not `Unresolved`. A journaled release stays uncertain until recovery reports the work rebuildable.
- The checkpoint's per-mechanism slot may carry `unsigned_retry`. Earlier releases ignore it.
- `WeightScheduler::with_submit_deadline` and the provided `Validator::weight_submit_deadline` configure each weight transaction's admission window; the default is `DEFAULT_WEIGHT_SUBMIT_DEADLINE` (30 s) (D-097). The overall bound is the window plus a 128-block era. New metric: `rtao_weights_commit_epoch_slip_total`, for a commit that landed in the epoch after the one it was prepared for.
- `RevealWatcher` reads in full only the blocks that can change a pending reveal outcome (epoch-due blocks, a window's first block, and the first changed block found by bisection) and skips spans whose end state matches its prediction (D-096).
- The runtime's scheduler and coalescing loops follow the newest finalized head (`Backfill::Latest`); the reveal watcher and recovery follow history from their own cursors.

#### rtao-client and rtao

- `Backfill` (`Complete`, the default; `Bounded(n)`; `Latest`; `#[non_exhaustive]`) and `HeadTracker::blocks_with`, `Client::blocks_with` and the blocking facade's `blocks_with` (D-096). `blocks` is unchanged and equals `Complete`. `Latest` never makes a request for a skipped height.
- The shared tracker recovers finalized gaps up to `SHARED_FINALIZED_BACKFILL` (16) once for every follower. After a longer gap it publishes the newest head promptly, and each `Complete` follower recovers the gap itself.
- Preparation and attachment read each value once: the runtime handle and the signing stamp come from one `state_getRuntimeVersion` read (D-097). From the nonce lease to the author call an ordinary submission makes 10 requests instead of 15 or 16.

#### rtao-metagraph

- `MetagraphSync` decides from the finalized height and its cached epoch schedule before making any request, so heads between refreshes cost nothing (D-096). An unpredicted epoch is refreshed at the predicted block or the fallback, whichever comes first.

#### rtao-jsonrpc

- An HTTP 403/429 refusal of a reconnect handshake, after the session has connected, no longer ends the session (D-097). The session stays `Reconnecting`, waits the longer of the refusal's `Retry-After` (at most 10 minutes) and a backoff of 1 s doubling to 60 s per consecutive refusal, and dials again. Without `retry_forever` it becomes terminal after `max_retries` further refusals. A refused initial connect, a JSON-RPC policy error and a policy close (1008) stay terminal. New metric: `rtao_rpc_reconnect_refusals_total`.

### Portable commit-reveal tags, bounded `on_finalized` and commitments (D-110 to D-115)

#### rtao-core

- New module `commit_reveal` (D-110): `NATIVE_PAYLOAD_VERSION`, the reviewed-runtime list (`REVIEWED_RUNTIME_CODE`, `REVIEWED_RUNTIMES`, `reviewed_runtime`), the tag decision `select_tag` (`TagDecision`, `TagBasis`, `TagPause`, `RevealEvidence`, `Unreviewed`) and `TagEvidence<N>`, a fixed-array evidence store. No I/O and no allocation; it builds for `wasm32-unknown-unknown`.

#### rtao-neuron

- The scheduler's commit-reveal tag comes from `rtao_core::commit_reveal::select_tag` (D-110). `NATIVE_CR_PAYLOAD_VERSION`, `REVIEWED_CR_RUNTIME_CODE` and `reviewed_cr_runtime` are now the core's values.
- Changed: a changed `CommitRevealWeightsVersion` under runtime code that is neither reviewed nor proven by a reveal is now followed, not paused. The scheduler warns once and sets `rtao_weights_cr_version_unreviewed{mech}` to 1. An unexplained miss of a commitment that carried the tag under that code still pauses timelocked commits. `WeightScheduler::with_unreviewed_cr_tags(Unreviewed::Pause)` restores the earlier pause. New: `WeightScheduler::commit_reveal_decision`, `RevealWatcher::reveal_evidence`.
- The chain-clock reads of `Timestamp.Now`, the scheduler's anchor read and `NeuronRuntime`'s clock worker, fall back to a by-name read when the compiled shape no longer matches (D-111).
- `RevealWatcher` verifies each pending commitment's queue across skipped spans before its window opens too, and reads its inclusion block in full (D-112). A reveal period that drops (to 0, say) and returns between two read blocks, and reveals or expires a commitment early, is now seen at the block where it happened. A period change while a commitment is pending counts `rtao_weights_reveal_period_changed_total`, and that commitment's miss never refutes a followed tag. The queue read shares the schedule's storage request; on the request-budget fixture the live path makes 31 requests instead of 30 and a restart replay 16 instead of 12.
- Bounded `on_finalized` (D-113): `WeightScheduler::with_bounded_dispatch(wait_blocks)` makes a journaled dispatch wait at most the admission window plus `wait_blocks` blocks; an attempt still unresolved stays journaled and uncertain, and the recovery at the start of later calls resolves it, instead of one call scanning inline until the era ends. `WeightScheduler::with_recovery_budget(transaction_blocks, reveal_blocks)` sets the per-call bounds of that recovery (defaults `DEFAULT_RECOVERY_BLOCKS` = 128 and `REVEAL_BLOCK_READS` = 256); both scans resume from their cursors. New: `RevealWatcher::set_read_budget`, `RevealWatcher::read_budget`.

#### Checkpoints

- A pending commitment whose reveal period changed records `"period_changed":true`. An earlier release cannot read a checkpoint that carries it; let such commitments settle before rolling back. Other checkpoints keep their bytes.

#### rtao-client

- `Fetch` is implemented for `Vec<F>`: a homogeneous list of typed queries coalesced with the rest of a plan.

#### rtao-intents and rtao

- New feature `commitments` with `commitments::SetCommitment`, a typed `Commitments.set_commitment` signed by the hotkey (D-114). It checks raw field lengths, refuses a failed-reveal field and blocks more fields than `Commitments.MaxFields`. It is an rtao addition, outside the generated Python catalog and `AnyIntent`. `all` and the facade's `validator` and `miner` features enable it.

#### Documentation

- The README and the book list rtao's workspace `[patch]` tables and when an application copies each: `w3f-bls` is required to build, and the `bittensor-core` fork patch with its companion table is recommended because it carries the Ed25519 erasure repair (D-115).

### Also in this release, since the last widely pinned revision

- Validator storage reads fall back to name resolution against live metadata after a runtime change (D-089). Ratio and fixed-point types are refused rather than guessed.
- Weight calls can be composed by name or through an application encoder.
- A fresh nonce waits for a pending shielded carrier from the same account instead of taking its inner nonce (D-084), and the shield era anchor stays fresh across that wait.
- Journaled MEV-shield dispatch is supported from per-runtime evidence.
- Commit-reveal follows a changed version under known runtime code, and the evidence is bound to the stored tag.
- `stake add` stakes to a named wallet hotkey without the target picker.
- `rtao-arena` 0.2.0: a fixed-capacity allocator whose heaps take their region lazily on any target (D-090 to D-092).

### Migrating from `hold_previous`

- Nothing changes unless you opt in.
- To commit an owner burn row, pick one:
  - pass `OwnerRowPolicy::Submit` with the proposal through `on_finalized_with`;
  - queue durable work with `enqueue_with_owner_rows(.., OwnerRowPolicy::Submit)` and keep driving `on_finalized`;
  - override `Validator::owner_row_policy`.
- A burn row from a validator that is not the owner needs an effective `MinAllowedWeights` of 1.
- Under a stored `MaxWeightsLimit` below 65535, list only the owner UID. Zero entries would otherwise be spread over by the clipping.
- An application that mirrors the old guard can call `OwnerRowPolicy::holds` with the same policy, so its check agrees with the scheduler's.
