## About this release

This SDK release uses the authenticated Finney runtime 600 descriptors and
signing metadata, with the republished v490 core. All shared-version SDK
crates move to 0.2.0. `rtao-arena` stays at its existing 0.2.0 version, and
the minimum supported Rust version remains 1.90.

Finney 509 begins collecting on-chain data for TaoFlow V2. The accounting
tracks TAO retained by subnets, countervotes from short positions, conviction
from staking and locking, and gamma revenue. Gamma purchases receive
immediate flow credit. Ordinary stake earns credit over time. At activation,
flow-based emissions stayed disabled and subnet emissions were unchanged.

Applications that used the old Gamma spending types must migrate to the
Gamma service payment APIs. Check generated descriptors and typed intent
arguments when moving code from 0.1.2. The Finney runtime pin and the Python
SDK coverage are tracked independently. Outstanding Python ports are listed
in `parity/port_due.toml` and `parity/map.toml`. The native SDK continues to
quote direct Shield carriers. The newer Python proxy-carrier quote options and
`BT_PQ_ROLLING_SCAN_LIMIT` are pending.

## Changes by decision

- Lending errors have stable explainer codes such as `LEND-E012`. The
  CLI keeps the semantic code and distinguishes same-name errors by pallet.
- Finney 509 adds generated runtime API descriptors for credited flow,
  emission-gate information, and flow parameters. The generated
  `add_stake_and_lock` call takes `Option<PriceRao>` for `limit_price`.
- Finney 600 updates the signing metadata digest and the hashed-account
  signing fixtures. The runtime keeps transaction version 3.
- `rtao proxy cancel` can cancel all live, locally saved ordinary
  announcements for a protected account. It checks the full queue before
  prompting and records each cancellation after verifying finalized removal.
- Stake burn derives omitted price limits with exact decimal tolerance and
  rounds down to whole rao.
- Runtime upgrade approval can discover a connected external signer's public
  account before review. Submission checks that the signing source still
  matches the reviewed sudo signatory.
- `rtao overview` lists the neurons registered to wallet hotkeys and shows
  their activity, stake, emission and last update at the same block. Use
  `--wallet` or `--netuid` to narrow the view (D-339).
- Emission-weight displays use the v600 SDK rounding for percentages.
  Integer text such as `+1` represents a raw part count.
- D-121 and D-322 release the changes since 0.1.2 as a minor version, with
  the adopted Finney 600 pin. Finney 508 introduced the `CheckPqBinding`
  signed extension and kept transaction version 3.
  Burned registration uses `register_limit` with a price cap. D-327 applies
  that policy to composed raw calls and requires MEV Shield for nested
  capped registrations. Multisig
  approvals check the saved call bytes, hash, runtime version and opening
  timepoint. D-328 lets a reviewed raw approval pin the hash, runtime spec
  version and intended opening. Cancellation uses the original hash or
  resolves it from the opening timepoint.
- D-295 and D-322 update Gamma calls and reads for the service payment
  surface. Epoch reads accept a mechanism ID.
- D-326 adds immediate coldkey swaps. Wallet, generated and raw commands
  require the full destination address before signing, including in nested
  calls. Use `wallet swap-coldkey-announced` to finish an existing announcement.
- D-329 applies the protected registration Shield default to raw wrappers
  and batches. During a scheduled PQ Aura rotation, a missing Shield key
  requires an explicit choice for an otherwise optional clear submission.
- D-297 and D-306 distinguish the runtime that executed an upgrade block
  from the state runtime read at that block. The snapshot accessors use the
  pinned block hash for the state runtime and spec version.
- D-298 and D-299 consume the republished v490 macro and core adaptations.
  They pin the hash dependency used for frozen layouts and keep package
  verification on the published dependency checksums.
- D-307 and D-320 update `rtao-upstream-tle` to 0.490.1 and
  `rtao-upstream-core` to 0.490.4. They remove the unused CBOR dependency
  and move to maintained libsodium bindings. Existing NaCl keyfiles,
  encrypted JSON and sealed messages keep their formats.
- D-571, D-572 and D-685 update the pinned signing dependencies, including
  `rtao-upstream-hashed` 0.490.1 and the reviewed registry packages used by
  Substrate, Alloy and Subxt.
- D-321 moves the public block and reveal timestamp APIs to
  `time::OffsetDateTime`. Update code that used Chrono timestamp, naive
  date-time or duration types. CLI and JSON timestamps keep the existing
  Python serialization.
- D-323 updates the arithmetic dependency for local EVM signing and external
  ECDSA recovery. Use `rtao_evm::EvmAccount` and its inherent signing methods
  where code previously used Alloy's local signer traits. Keystore, signing
  and association proof formats are compatible with 0.1.2.
- D-324 scales normalized fractions using exact decimal arithmetic. A full
  fraction now encodes to the exact on-chain maximum for `u64` fields.
- D-325 adds direct gamma balance reads with exact decimal amounts, and
  supports `disassociate_hotkey` with the wallet hotkey or an explicit
  hotkey address.
- D-330 adds the `Remark` intent and `rtao tx remark`. The call records the
  UTF-8 text on chain and emits a `System.Remarked` event.
- D-331 adds `rtao query lending-params` and the root lending setters under
  `rtao tx`. Partial updates retain the other values at the reviewed block.
  Plans show the complete parameter change and warn about short-rate increases.
  Saved approvals must still match the complete group shown in the review.
- D-332 adds `deposit-gamma`, `withdraw-gamma` and `transfer-gamma` under
  `rtao tx`. Direct gamma sends and service spending are treated as
  unbounded under TAO spend caps. A move requires an equal or tighter
  cap on an existing destination deposit.
- D-333 validates exact gamma amounts against the chain's `u64` range.
  Quicknet time-based requests choose the first pulse at or after the
  requested moment. Round zero returns an error when read as a reveal date.
- D-334 normalizes child shares with exact flooring. Two 50% shares now
  fit within the parent's raw share total. A crowdloan callback that creates
  a pure proxy keeps the creator's public scheme when choosing the call.
- D-335 caps collateral `all` at the lesser of free hotkey stake and
  coldkey-wide available stake. The amount and decimal buy limit use a
  single pinned block, and an approved rebuild keeps the amount and limit
  from the original call.
- D-336 preserves raw reveals by default in the commitment and metagraph
  APIs. For known legacy SCALE bytes, select `RevealEncoding::Scale`.
  Full `MetagraphOptions` literals now include `revealed_encoding`.
- D-337 requires exactly 20 decoded bytes when deriving an EVM address's
  native mirror. This rejects inputs whose whitespace leaves a short address.

## Journal compatibility

The operation journal reads schemas 1 through 4 and newer schemas that
advertise `readable_by` of 4 or lower. It writes schema 3 until explicit
compaction of a finished operation raises that journal to schema 4. Weight
work, attempt material and scheduler checkpoints still use format 1.

Version 0.1.2 can open the journal formats written by this release. An
unsupported `readable_by` value produces a version error and leaves the file
intact. On rollback, reconcile unresolved transactions against finalized
chain evidence before resubmitting. Use software with the target runtime's
signing support for new submissions.

## Release artifacts

Install the CLI with `cargo install --locked rtao --version 0.2.0`. The
operator-run macOS lane checks the release tag before it is pushed. Refer to
`COMPAT.md` for recorded validation and its scope.
